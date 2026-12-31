use std::future::Future;
use std::sync::Arc;
use std::thread;

use core_domain::{
    DomainError, FileDisposition, GitRepository, HistoryRoots, Hunk, LineEnds, MissingWorktree, NewWorktree, Patch, ResetMode, ViewEvent,
    Worktree, WorktreeChoices, WorktreeFault,
};
use iced::futures::channel::oneshot;

/// A repository adapter that can be shared with background work.
pub(crate) type SharedRepository = Arc<dyn GitRepository + Send + Sync>;

/// A diff the patch pane asked to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PatchQuery {
    Commit(String),
    File {
        path: String,
        place: FileDisposition,
    },
}

/// A stage, unstage, commit or amend requested by the ribbon.
#[derive(Debug, Clone)]
pub(crate) enum WorktreeEdit {
    Stage(Vec<String>),
    Unstage(Vec<String>),
    /// Stop tracking these paths (files stay on disk), then append `ignore` to `.gitignore`
    /// when it is not empty, so they stay out of the next `git add .`.
    Untrack { paths: Vec<String>, ignore: Vec<String> },
    Commit(String),
    /// Replace the HEAD commit, refused if HEAD is no longer `expected_head` (the one the
    /// view saw). An empty `expected_head` means HEAD was unknown, and nothing runs.
    Amend { message: String, expected_head: String },
}

/// Commits read at first: enough to fill the window at once.
pub(crate) const COMMIT_PAGE_SIZE: usize = 100;
/// Commits added per background chunk while history streams in.
pub(crate) const STREAM_CHUNK: usize = 300;
/// Chunk size while the user is waiting at the end of what has arrived.
pub(crate) const STREAM_CHUNK_URGENT: usize = 1_200;
/// Streaming stops on its own here; scrolling to the end still reads further.
pub(crate) const STREAM_CAP: usize = 5_000;

/// Read the repository through the port and translate each result into a [`ViewEvent`].
///
/// Synchronous by design: the caller chooses where it runs.
/// Each call is reported independently, so one failure never hides another result.
#[cfg(test)]
pub(crate) fn load_repository(repo: &dyn GitRepository) -> Vec<ViewEvent> {
    load_repository_up_to(repo, COMMIT_PAGE_SIZE, "")
}

/// Run one port call, timed in the perf log under `label` and the repository `at`.
fn timed<T>(label: &'static str, at: &str, read: impl FnOnce() -> T) -> T {
    let _span = crate::perf::span(label, at);
    read()
}

/// [`load_repository`] with the newest `limit` commits, every part in one go, in the order
/// status, log, branches, stashes, tags, unpushed, line counts, remotes. Opening a repository
/// reads this way, because it fails when status cannot be read. A tab's refresh reads the
/// parts separately instead ([`LoadPart`]). `at` names the repository in the perf log.
pub(crate) fn load_repository_up_to(repo: &dyn GitRepository, limit: usize, at: &str) -> Vec<ViewEvent> {
    let _whole = crate::perf::span("load", at);
    let (status, line_counts) = read_changes(repo, at);
    let mut events = vec![status];
    events.extend(read_history(repo, limit, None, at));
    events.extend([
        read_branches(repo, at),
        read_stashes(repo, at),
        read_tags(repo, at),
        read_unpushed(repo, at),
        line_counts,
        read_remotes(repo, at),
        read_incoming(repo, at),
        read_fetched(repo, at),
    ]);
    events
}

/// The parts a tab's load reads, each on its own job, so the window does not wait for all of
/// them. [`LoadPart::Graph`] lifts the loading cover; the others arrive after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadPart {
    /// History, branches and tags: what the graph draws.
    Graph,
    /// Status, then line counts, which reuse status's untracked list.
    Changes,
    /// Stashes, unpushed commits and remotes.
    Extras,
}

impl LoadPart {
    fn label(self) -> &'static str {
        match self {
            Self::Graph => "load-graph",
            Self::Changes => "load-changes",
            Self::Extras => "load-extras",
        }
    }
}

/// Read one part of a load. Like [`load_repository_up_to`], each call is reported on its own.
/// `known` is what the history on screen was read from: while it still holds, no log is read.
pub(crate) fn load_part(
    repo: &dyn GitRepository,
    part: LoadPart,
    limit: usize,
    known: Option<&HistoryRoots>,
    at: &str,
) -> Vec<ViewEvent> {
    let _whole = crate::perf::span(part.label(), at);
    match part {
        LoadPart::Graph => {
            let mut events = read_history(repo, limit, known, at);
            events.extend([read_branches(repo, at), read_tags(repo, at)]);
            events
        }
        LoadPart::Changes => {
            let (status, line_counts) = read_changes(repo, at);
            vec![status, line_counts]
        }
        LoadPart::Extras => vec![read_stashes(repo, at), read_unpushed(repo, at), read_remotes(repo, at), read_incoming(repo, at), read_fetched(repo, at)],
    }
}

/// One port call's result as an event: the update, or the error in its place.
fn event<T>(result: Result<T, DomainError>, update: impl FnOnce(T) -> ViewEvent) -> ViewEvent {
    result.map_or_else(ViewEvent::ErrorOccurred, update)
}

/// Status, then line counts: the status already read names the untracked files, which line
/// counts reuse instead of walking the worktree again.
fn read_changes(repo: &dyn GitRepository, at: &str) -> (ViewEvent, ViewEvent) {
    let status = timed("status", at, || repo.status());
    let untracked = status.as_ref().map(|status| status.untracked_files.clone()).unwrap_or_default();
    let line_counts = event(timed("line_counts", at, || repo.line_counts(&untracked)), ViewEvent::LineCountsUpdated);
    (event(status, ViewEvent::StatusUpdated), line_counts)
}

/// The log and what it was read from; nothing when that is still `known`. A branch that moved
/// while the log was read leaves it unsaid, so the next refresh reads the log again.
fn read_history(repo: &dyn GitRepository, limit: usize, known: Option<&HistoryRoots>, at: &str) -> Vec<ViewEvent> {
    let roots = || timed("history_roots", at, || repo.history_roots()).ok().flatten();
    let before = roots();
    if before.is_some() && before.as_ref() == known {
        return Vec::new();
    }
    let log = read_log(repo, limit, at);
    let settled = matches!(log, ViewEvent::LogUpdated(_)) && before.is_some() && roots() == before;
    let from = before.filter(|_| settled).map(ViewEvent::HistoryRootsRead);
    std::iter::once(log).chain(from).collect()
}

fn read_log(repo: &dyn GitRepository, limit: usize, at: &str) -> ViewEvent {
    event(timed("log", at, || repo.log(Some(limit))), ViewEvent::LogUpdated)
}

fn read_branches(repo: &dyn GitRepository, at: &str) -> ViewEvent {
    event(timed("branches", at, || repo.branches()), ViewEvent::BranchesUpdated)
}

fn read_stashes(repo: &dyn GitRepository, at: &str) -> ViewEvent {
    event(timed("stashes", at, || repo.stashes()), ViewEvent::StashesUpdated)
}

fn read_tags(repo: &dyn GitRepository, at: &str) -> ViewEvent {
    event(timed("tags", at, || repo.tags()), ViewEvent::TagsUpdated)
}

fn read_unpushed(repo: &dyn GitRepository, at: &str) -> ViewEvent {
    event(timed("unpushed", at, || repo.unpushed_commits()), ViewEvent::UnpushedUpdated)
}

fn read_incoming(repo: &dyn GitRepository, at: &str) -> ViewEvent {
    // Marks on rows that are there without them: a failure marks none, and the reads beside it
    // say what is wrong with the repository.
    ViewEvent::IncomingUpdated(timed("incoming", at, || repo.incoming_commits()).unwrap_or_default())
}

fn read_fetched(repo: &dyn GitRepository, at: &str) -> ViewEvent {
    // A hint, not a part of the load: a failure reads as "not known", and the reads beside it
    // say what is wrong with the repository.
    ViewEvent::FetchedAt(timed("last_fetch", at, || repo.last_fetch()).ok().flatten())
}

fn read_remotes(repo: &dyn GitRepository, at: &str) -> ViewEvent {
    event(timed("remotes", at, || repo.remotes()), ViewEvent::RemotesUpdated)
}

/// Run blocking Git work on a dedicated thread so it never stalls the UI or iced's
/// executor. If the thread dies before finishing, `interrupted` supplies the result.
pub(crate) fn in_background<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
    interrupted: impl FnOnce() -> T,
) -> impl Future<Output = T> {
    let (sender, receiver) = oneshot::channel();
    thread::spawn(move || {
        let _ = sender.send(job());
    });
    async move { receiver.await.unwrap_or_else(|_| interrupted()) }
}

/// Repository reads allowed to run at once.
///
/// Chosen when gix mapped pack files copy-on-write, which Windows reserves whole against the page
/// file: a repository with 47 worktrees was probed 46 at a time, asked for some 87 GB, and reads
/// failed with "The paging file is too small" (os error 1455). `vendor/gix-pack` maps them
/// read-only now, so this only holds back the disk and the processor. Time it before raising it.
pub(crate) const READ_SLOTS: usize = 2;

/// Of the [`READ_SLOTS`], how many background reads may hold at once. The rest are kept for
/// foreground reads, so a tab load never queues behind a storm of worktree probes.
pub(crate) const BACKGROUND_SLOTS: usize = READ_SLOTS - 1;

const _: () = assert!(BACKGROUND_SLOTS >= 1 && BACKGROUND_SLOTS < READ_SLOTS);

/// Who a read is for, which decides who goes first at the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadKind {
    /// Someone is waiting on it: a tab's load or refresh, or a search the user asked for.
    Foreground,
    /// Nobody is waiting on it: the status of a worktree that has no tab.
    Background,
}

#[derive(Debug, Default)]
struct GateCount {
    foreground: usize,
    background: usize,
    /// Foreground reads queued at the gate. While any wait, no background read starts.
    foreground_waiting: usize,
}

impl GateCount {
    fn admits(&self, kind: ReadKind) -> bool {
        let running = self.foreground + self.background;
        match kind {
            ReadKind::Foreground => running < READ_SLOTS,
            ReadKind::Background => {
                running < READ_SLOTS && self.background < BACKGROUND_SLOTS && self.foreground_waiting == 0
            }
        }
    }

    fn of(&mut self, kind: ReadKind) -> &mut usize {
        match kind {
            ReadKind::Foreground => &mut self.foreground,
            ReadKind::Background => &mut self.background,
        }
    }
}

/// Counts the reads in flight by kind; [`read_slot`] waits here until its kind is admitted.
struct ReadGate {
    count: std::sync::Mutex<GateCount>,
    freed: std::sync::Condvar,
}

impl ReadGate {
    const fn new() -> Self {
        Self {
            count: std::sync::Mutex::new(GateCount { foreground: 0, background: 0, foreground_waiting: 0 }),
            freed: std::sync::Condvar::new(),
        }
    }

    // A poisoned count is still a count: a read that panicked must not block the rest.
    fn lock(&self) -> std::sync::MutexGuard<'_, GateCount> {
        self.count.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Wait until `kind` is admitted. Blocking: call it on the job's own thread, never the UI's.
    fn enter(&'static self, kind: ReadKind) -> ReadSlot {
        let arrived = crate::perf::enabled().then(std::time::Instant::now);
        let mut count = self.lock();
        let busy = count.foreground + count.background;
        if kind == ReadKind::Foreground {
            count.foreground_waiting += 1;
        }
        while !count.admits(kind) {
            count = self.freed.wait(count).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        if kind == ReadKind::Foreground {
            count.foreground_waiting -= 1;
        }
        *count.of(kind) += 1;
        drop(count);
        if let Some(arrived) = arrived {
            crate::perf::mark(
                "read-slot-wait",
                format_args!(
                    "kind={kind:?} ms={:.3} busy_on_arrival={busy}/{READ_SLOTS}",
                    arrived.elapsed().as_secs_f64() * 1_000.0
                ),
            );
        }
        ReadSlot { gate: self, kind }
    }
}

static READ_GATE: ReadGate = ReadGate::new();

/// Held for the length of one repository read; dropping it lets the next one start.
pub(crate) struct ReadSlot {
    gate: &'static ReadGate,
    kind: ReadKind,
}

impl Drop for ReadSlot {
    fn drop(&mut self) {
        let mut count = self.gate.lock();
        let held = count.of(self.kind);
        *held = held.saturating_sub(1);
        drop(count);
        // Waiters wait on different conditions: waking one could wake a probe that may not
        // start while a foreground read sleeps on. Wake them all; each re-checks its own.
        self.gate.freed.notify_all();
    }
}

/// Wait for a slot `kind` may take. Blocking: call it on the job's own thread, never the UI's.
pub(crate) fn read_slot(kind: ReadKind) -> ReadSlot {
    READ_GATE.enter(kind)
}

/// What a running shell command reports, in order: `Started` once, `Line` for each line as it
/// is printed, then `Finished` once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShellEvent {
    /// The process id, so Stop / Ctrl+C can end it.
    Started(u32),
    Line { error: bool, text: String },
    /// `cwd` is the folder the command left the shell in (after `cd`), when it got that far.
    Finished { cwd: Option<String>, code: Option<i32> },
}

/// Printed by the wrapper after the command so the next command starts where this one ended.
const CWD_MARK: &str = "\u{1e}GITCTHULHU_CWD\u{1e}";

/// Run `command` in `cwd` through the platform shell, streaming its output line by line.
/// Each command is its own process; only the folder carries over, like `cd` in a real shell.
pub(crate) fn shell_stream(
    cwd: String,
    command: String,
) -> impl iced::futures::Stream<Item = ShellEvent> {
    let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
    thread::spawn(move || run_shell(&cwd, &command, sender));
    receiver
}

/// [`shell_stream`] with `environment` set on the shell's process, added to what it inherits.
/// A custom action's values go in this way, so that they are never part of the script.
pub(crate) fn shell_stream_with_environment(
    cwd: String,
    command: String,
    environment: Vec<(String, String)>,
) -> impl iced::futures::Stream<Item = ShellEvent> {
    let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
    thread::spawn(move || run_shell_with_environment(&cwd, &command, &environment, sender));
    receiver
}

fn run_shell(
    cwd: &str,
    command: &str,
    sender: iced::futures::channel::mpsc::UnboundedSender<ShellEvent>,
) {
    run_shell_with_environment(cwd, command, &[], sender);
}

fn run_shell_with_environment(
    cwd: &str,
    command: &str,
    environment: &[(String, String)],
    sender: iced::futures::channel::mpsc::UnboundedSender<ShellEvent>,
) {
    use std::io::BufRead;
    use std::process::Stdio;

    let send = |event: ShellEvent| {
        let _ = sender.unbounded_send(event);
    };
    let mut child = match shell_command(cwd, command)
        .envs(environment.iter().map(|(name, value)| (name.as_str(), value.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            send(ShellEvent::Line {
                error: true,
                text: format!("could not start the shell: {error}"),
            });
            send(ShellEvent::Finished { cwd: None, code: None });
            return;
        }
    };
    send(ShellEvent::Started(child.id()));

    let errors = child.stderr.take().map(|pipe| {
        let sender = sender.clone();
        thread::spawn(move || {
            for line in std::io::BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
                let _ = sender.unbounded_send(ShellEvent::Line {
                    error: true,
                    text: String::from_utf8_lossy(&line).trim_end_matches('\r').to_string(),
                });
            }
        })
    });
    let mut final_cwd = None;
    if let Some(pipe) = child.stdout.take() {
        for line in std::io::BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
            let text = String::from_utf8_lossy(&line).trim_end_matches('\r').to_string();
            // The mark can follow output that did not end in a newline.
            match text.split_once(CWD_MARK) {
                Some((before, folder)) => {
                    if !before.is_empty() {
                        send(ShellEvent::Line { error: false, text: before.to_string() });
                    }
                    final_cwd = Some(folder.trim().to_string()).filter(|folder| !folder.is_empty());
                }
                None => send(ShellEvent::Line { error: false, text }),
            }
        }
    }
    if let Some(errors) = errors {
        let _ = errors.join();
    }
    let code = child.wait().ok().and_then(|status| status.code());
    send(ShellEvent::Finished { cwd: final_cwd, code });
}

/// The shell process for one command. PowerShell 7 (`pwsh`) when installed, else Windows
/// PowerShell; `sh` elsewhere. The script goes in encoded, so quotes in it need no escaping.
fn shell_command(cwd: &str, command: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = format!(
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\n\
             $OutputEncoding = [System.Text.Encoding]::UTF8\n\
             Set-Location -LiteralPath '{folder}'\n\
             try {{\n{command}\n}} finally {{\n[Console]::Out.WriteLine('{mark}' + (Get-Location).ProviderPath)\n}}",
            folder = cwd.replace('\'', "''"),
            mark = CWD_MARK,
        );
        #[expect(clippy::disallowed_methods, reason = "C1: predates the rule. To move behind a port; see the fitness-tests spec, Non-goals.")]
        let mut process = std::process::Command::new(powershell_program());
        process
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand"])
            .arg(encode_powershell(&script))
            .current_dir(cwd)
            .env("GIT_TERMINAL_PROMPT", "0")
            .creation_flags(CREATE_NO_WINDOW);
        process
    }
    #[cfg(not(windows))]
    {
        #[expect(clippy::disallowed_methods, reason = "C1: predates the rule. To move behind a port; see the fitness-tests spec, Non-goals.")]
        let mut process = std::process::Command::new("sh");
        process
            .arg("-c")
            .arg(format!("cd -- \"$1\" || exit; eval \"$2\"; status=$?; printf '{CWD_MARK}%s\\n' \"$PWD\"; exit $status"))
            .arg("sh")
            .arg(cwd)
            .arg(command)
            .current_dir(cwd)
            .env("GIT_TERMINAL_PROMPT", "0");
        process
    }
}

/// The program and arguments for the interactive shell. PowerShell 7 (`pwsh`) when
/// installed, else Windows PowerShell; the user's `$SHELL` (a login shell) elsewhere.
/// The profile loads as in any terminal: no `-NoProfile`. The folder is set by the caller.
/// `command` is the user's own choice of program, empty for none.
pub(crate) fn shell_launch(command: &str) -> (String, Vec<String>) {
    if let Some(chosen) = core_domain::program_and_arguments(command) {
        return chosen;
    }
    #[cfg(windows)]
    {
        (powershell_program().to_string(), vec!["-NoLogo".to_string()])
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").ok().filter(|shell| !shell.is_empty()).unwrap_or_else(|| "/bin/sh".to_string());
        (shell, vec!["-l".to_string()])
    }
}

/// `program` as the terminal's header names it: its file's name, without the folder or `.exe`.
pub(crate) fn shell_name(program: &str) -> String {
    let name = std::path::Path::new(program).file_stem();
    name.map_or_else(|| program.to_string(), |name| name.to_string_lossy().into_owned())
}

/// A shell this computer has, and the command that starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShellChoice {
    pub name: &'static str,
    pub command: String,
}

impl std::fmt::Display for ShellChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

/// The shells found on PATH, and Git's own bash beside git. Looked for once.
pub(crate) fn shells_here() -> &'static [ShellChoice] {
    use std::sync::OnceLock;
    static SHELLS: OnceLock<Vec<ShellChoice>> = OnceLock::new();
    SHELLS.get_or_init(|| {
        let folders: Vec<_> = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
        shells_in(&folders)
    })
}

fn shells_in(folders: &[std::path::PathBuf]) -> Vec<ShellChoice> {
    /// A shell's name, its program, and the arguments it needs.
    const SHELLS: [(&str, &str, &str); 3] = [
        ("PowerShell 7", "pwsh", " -NoLogo"),
        ("Windows PowerShell", "powershell", " -NoLogo"),
        ("Command Prompt", "cmd", ""),
    ];
    let there = |program: &str| folders.iter().find(|folder| folder.join(program).is_file());
    let mut found: Vec<ShellChoice> = SHELLS
        .into_iter()
        .filter(|(_, program, _)| there(&format!("{program}.exe")).is_some())
        .map(|(name, program, arguments)| ShellChoice { name, command: format!("{program}{arguments}") })
        .collect();
    // Git puts only its `cmd` folder on PATH; its bash is next door. Inside Git Bash itself git is
    // found in `mingw64\bin`, one folder deeper.
    let bash = there("git.exe")
        .into_iter()
        .flat_map(|folder| folder.ancestors().skip(1).take(2))
        .map(|git| git.join("bin").join("bash.exe"))
        .find(|bash| bash.is_file());
    if let Some(bash) = bash {
        found.push(ShellChoice { name: "Git Bash", command: format!("\"{}\" --login -i", bash.display()) });
    }
    found
}

/// `pwsh` when it is on PATH, checked once.
#[cfg(windows)]
fn powershell_program() -> &'static str {
    use std::sync::OnceLock;
    static PROGRAM: OnceLock<&'static str> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        let found = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|folder| folder.join("pwsh.exe").is_file())
        });
        if found { "pwsh" } else { "powershell" }
    })
}

/// PowerShell's `-EncodedCommand`: base64 of the script in UTF-16LE.
#[cfg_attr(not(windows), allow(dead_code))]
fn encode_powershell(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64(&bytes)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                out.push(ALPHABET[((n >> shift) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// End a running shell command and everything it started (git, a pager…).
pub(crate) fn stop_shell(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        #[expect(clippy::disallowed_methods, reason = "C1: predates the rule. To move behind a port; see the fitness-tests spec, Non-goals.")]
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(not(windows))]
    {
        #[expect(clippy::disallowed_methods, reason = "C1: predates the rule. To move behind a port; see the fitness-tests spec, Non-goals.")]
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .spawn();
    }
}

/// Where each repository's activity log is kept between runs.
pub(crate) type SharedActivityStore = Arc<dyn core_domain::ActivityStore + Send + Sync>;

/// A repository's saved activity, oldest first. A store that cannot be read gives nothing:
/// the log is a convenience and must never stop a repository from opening.
pub(crate) fn load_activity_in_background(
    store: SharedActivityStore,
    repository: String,
) -> impl Future<Output = Vec<core_domain::ActivityRecord>> {
    in_background(
        move || {
            store
                .load_activity(&repository, crate::activity::KEEP_PER_REPOSITORY)
                .unwrap_or_default()
        },
        Vec::new,
    )
}

/// Save one finished action, or clear a repository's log (`record` = `None`).
/// Failures are ignored for the same reason as above.
pub(crate) fn save_activity_in_background(
    store: SharedActivityStore,
    repository: String,
    record: Option<core_domain::ActivityRecord>,
) -> impl Future<Output = ()> {
    in_background(
        move || {
            let _ = match record {
                Some(record) => store.append_activity(&repository, &record),
                None => store.clear_activity(&repository),
            };
        },
        || (),
    )
}

/// Diff of one file between two versions, for the Compare window.
pub(crate) fn compare_in_background(
    repo: SharedRepository,
    path: String,
    left: String,
    right: Option<String>,
    line_ends: LineEnds,
) -> impl Future<Output = Result<Patch, DomainError>> {
    in_background(
        move || repo.compare_file_as(&path, &left, right.as_deref(), line_ends),
        || Err(DomainError::Unknown("compare was interrupted".to_string())),
    )
}

/// The new version of a file in a diff, for the lines its patch leaves out.
pub(crate) fn read_new_side_in_background(
    repo: SharedRepository,
    side: crate::diff_folds::NewSide,
) -> impl Future<Output = Result<String, DomainError>> {
    in_background(
        move || side.read(repo.as_ref()),
        || Err(DomainError::Unknown("reading the file was interrupted".to_string())),
    )
}

pub(crate) fn list_models_in_background(
    list: crate::ModelLister,
    token: String,
) -> impl Future<Output = crate::ModelList> {
    in_background(
        move || list(token),
        || crate::ModelList {
            ids: Err(DomainError::Unknown(
                "model list was interrupted".to_string(),
            )),
            exchange: crate::ProviderExchange::kilo("model list was interrupted"),
        },
    )
}

/// Reads the patches in `scope` (the last commit's first when amending), caps them into a
/// request, and asks the provider for a message. No patch text at all means no call.
pub(crate) fn suggest_commit_in_background(
    repo: SharedRepository,
    scope: crate::suggestion::Scope,
    recent_subjects: Vec<String>,
    branch: Option<String>,
    token: String,
    model: String,
    suggest: crate::CommitSuggester,
) -> impl Future<Output = crate::CommitSuggestion> {
    in_background(
        move || {
            use crate::suggestion::{DIFF_LIMIT, FILE_DIFF_LIMIT, FILE_LIST_LIMIT};
            let failed = |error: DomainError| crate::CommitSuggestion::local_failure(error_message(&error));
            let mut entries: Vec<(crate::SuggestionFile, Option<String>)> = Vec::new();
            // Patches are read only while diff budget is left and the file will be listed: past
            // that each read is a git process (or a whole untracked file) whose text is dropped.
            let mut budget = DIFF_LIMIT;
            if let Some(head) = &scope.amend_head {
                match repo.commit_patch(head) {
                    Ok(patches) => {
                        for patch in patches {
                            let file = read_file(patch.path.clone(), crate::view::patch_kind(&patch), &patch);
                            let text = format_patch(&patch.path, &patch);
                            budget = budget.saturating_sub(text.chars().count().min(FILE_DIFF_LIMIT));
                            entries.push((file, Some(text)));
                        }
                    }
                    Err(error) => return failed(error),
                }
            }
            for scoped in &scope.files {
                // An untracked file with no count is binary or too large to count: never read whole.
                let unreadable = scoped.place == FileDisposition::Untracked && scoped.lines.is_none();
                if budget == 0 || entries.len() >= FILE_LIST_LIMIT || unreadable {
                    let file = crate::SuggestionFile {
                        path: scoped.path.clone(),
                        kind: scoped.kind,
                        lines: scoped.lines,
                        binary: false,
                    };
                    entries.push((file, None));
                    continue;
                }
                match repo.file_patch(&scoped.path, scoped.place) {
                    Ok(patch) => {
                        let text = format_patch(&scoped.path, &patch);
                        budget = budget.saturating_sub(text.chars().count().min(FILE_DIFF_LIMIT));
                        entries.push((read_file(scoped.path.clone(), scoped.kind, &patch), Some(text)));
                    }
                    Err(error) => return failed(error),
                }
            }
            // A header alone is not a diff: a file with no hunks has nothing to describe. A file
            // that was not read is assumed to have something.
            let described = |text: &Option<String>| {
                text.as_ref().is_none_or(|text| text.lines().any(|line| !line.starts_with("# ")))
            };
            if !entries.iter().any(|(_, text)| described(text)) {
                return crate::CommitSuggestion::local_failure("Those files have no diff to describe.");
            }
            let request = crate::suggestion::assemble(entries, recent_subjects, branch, scope.amend_head.is_some());
            suggest(token, model, request)
        },
        || crate::CommitSuggestion::local_failure("commit suggestion was interrupted"),
    )
}

/// A file whose patch was read: counts from the patch, none for a binary file.
fn read_file(path: String, kind: core_domain::ChangeKind, patch: &Patch) -> crate::SuggestionFile {
    let lines = (!patch.binary).then(|| {
        let (added, removed) = crate::view::patch_stats(patch);
        (u32::try_from(added).unwrap_or(u32::MAX), u32::try_from(removed).unwrap_or(u32::MAX))
    });
    crate::SuggestionFile { path, kind, lines, binary: patch.binary }
}

/// One file's diff as the provider reads it, headed by `path` (the path in scope, which a
/// rename's patch may name differently).
fn format_patch(path: &str, patch: &Patch) -> String {
    let mut text = format!("# {path}\n");
    if patch.binary {
        text.push_str("binary file\n");
        return text;
    }
    for hunk in &patch.hunks {
        text.push_str(&hunk.header);
        text.push('\n');
        for line in &hunk.lines {
            let mark = match line.kind {
                core_domain::DiffLineKind::Added => '+',
                core_domain::DiffLineKind::Removed => '-',
                core_domain::DiffLineKind::Context => ' ',
            };
            text.push(mark);
            text.push_str(&line.text);
            text.push('\n');
        }
    }
    text
}

/// One part of a tab's load, off-thread, in a foreground read slot. Each part opens the
/// repository once, so the parts of one load running together stay within [`READ_SLOTS`].
pub(crate) fn load_part_in_background(
    repo: SharedRepository,
    part: LoadPart,
    limit: usize,
    known: Option<HistoryRoots>,
    at: String,
) -> impl Future<Output = Vec<ViewEvent>> {
    in_background(
        move || {
            let _slot = read_slot(ReadKind::Foreground);
            load_part(repo.as_ref(), part, limit, known.as_ref(), &at)
        },
        || {
            vec![ViewEvent::ErrorOccurred(DomainError::Unknown(
                "repository load was interrupted".to_string(),
            ))]
        },
    )
}

/// The walk a tab reads older history through, shared with the job advancing it. Empty until
/// the first page is asked for; a tab replaces it when its log is reloaded from the top.
pub(crate) type HistoryCursor = Arc<std::sync::Mutex<Option<Box<dyn core_domain::LogCursor>>>>;

/// The next `count` older commits of a tab's history, off-thread. The first page makes the
/// cursor, leaving out `already_loaded`; every later page continues the same walk, so a chunk
/// never re-reads what is on screen.
pub(crate) fn history_page_in_background(
    repo: SharedRepository,
    cursor: HistoryCursor,
    already_loaded: Vec<String>,
    count: usize,
) -> impl Future<Output = Result<Vec<core_domain::Commit>, DomainError>> {
    in_background(
        move || {
            let mut slot = cursor
                .lock()
                .map_err(|_| DomainError::Unknown("the history cursor was poisoned".to_string()))?;
            if slot.is_none() {
                *slot = Some(repo.log_cursor(already_loaded)?);
            }
            slot.as_mut().expect("set above").next_page(count)
        },
        || Err(DomainError::Unknown("history read was interrupted".to_string())),
    )
}

pub(crate) fn checkout_in_background(
    repo: SharedRepository,
    branch: String,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.checkout_branch(&branch),
        || Err(DomainError::Unknown("checkout was interrupted".to_string())),
    )
}

/// Stash everything (untracked files too), then switch with a clean tree. The changes stay in
/// the stash "Switching to <name>". If the switch fails the stash is popped straight back, so
/// the tree is as the user left it; the error says whether the changes are back or still stashed.
pub(crate) fn stash_and_checkout_in_background(
    repo: SharedRepository,
    name: String,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || stash_and_checkout(repo.as_ref(), &name),
        || Err(DomainError::Unknown("switching branches was interrupted".to_string())),
    )
}

fn stash_and_checkout(repo: &dyn GitRepository, name: &str) -> Result<(), DomainError> {
    let message = format!("Switching to {name}");
    let before = repo.stashes()?;
    if let Err(error) = repo.stash_push(&message, true) {
        // git makes the stash first and clears the folder after, which a file held open can stop.
        let made = repo
            .stashes()
            .is_ok_and(|after| after.iter().any(|stash| !before.iter().any(|old| old.commit_id == stash.commit_id)));
        return Err(if made {
            DomainError::Unknown(format!(
                "Your changes are saved in the stash '{message}', but not all of them could be cleared from the folder. Nothing was switched.\n{}",
                error_message(&error)
            ))
        } else {
            error
        });
    }
    // The push may have made the stash, so a failed read says where the changes may be.
    let after = repo.stashes().map_err(|read| {
        DomainError::Unknown(format!("Your changes may be in the stash '{message}'. {}", error_message(&read)))
    })?;
    // `git stash push` succeeds without making a stash when nothing needs saving; popping then
    // would restore an older, unrelated stash.
    let made = after.into_iter().find(|stash| !before.iter().any(|old| old.commit_id == stash.commit_id));
    let Some(made) = made else {
        return repo.checkout_branch(name);
    };
    match repo.checkout_branch(name) {
        Ok(()) => Ok(()),
        // On the new branch already: popping now would put the changes there.
        Err(DomainError::SwitchedWithWarning(reason)) => {
            Err(DomainError::SwitchedWithWarning(format!("Your changes are in the stash '{message}'.\n{reason}")))
        }
        Err(error) => {
            let reason = error_message(&error);
            // Where the changes are comes first: the collapsed status strip shows only the first line.
            Err(DomainError::Unknown(match repo.stash_pop(&made.commit_id) {
                Ok(()) => format!("Your changes are back.\n{reason}"),
                Err(pop) => format!(
                    "Your changes are saved in the stash '{message}'.\n{reason}\n{}",
                    error_message(&pop)
                ),
            }))
        }
    }
}

pub(crate) fn checkout_detached_in_background(
    repo: SharedRepository,
    commit_id: String,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.checkout_detached(&commit_id),
        || Err(DomainError::Unknown("detach was interrupted".to_string())),
    )
}

/// `Ok(true)` when git reported a change.
pub(crate) fn fetch_in_background(
    repo: SharedRepository,
    prune: bool,
    limit: Option<std::time::Duration>,
) -> impl Future<Output = Result<bool, DomainError>> {
    in_background(
        move || repo.fetch(prune, limit),
        || Err(DomainError::Unknown("fetch was interrupted".to_string())),
    )
}

pub(crate) fn push_in_background(
    repo: SharedRepository,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.push(),
        || Err(DomainError::Unknown("push was interrupted".to_string())),
    )
}

/// Push to `upstream`, the branch of another name that the user chose.
pub(crate) fn push_to_upstream_in_background(
    repo: SharedRepository,
    upstream: String,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.push_to_upstream(&upstream),
        || Err(DomainError::Unknown("push was interrupted".to_string())),
    )
}

pub(crate) fn publish_in_background(
    repo: SharedRepository,
    remote: String,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.publish(&remote),
        || Err(DomainError::Unknown("publish was interrupted".to_string())),
    )
}

/// Force push over `expected_upstream`, the upstream the user confirmed.
pub(crate) fn force_push_in_background(
    repo: SharedRepository,
    expected_upstream: String,
) -> impl Future<Output = Result<core_domain::ForceGuard, DomainError>> {
    in_background(
        move || repo.force_push(&expected_upstream),
        || Err(DomainError::Unknown("force push was interrupted".to_string())),
    )
}

pub(crate) fn pull_in_background(
    repo: SharedRepository,
    mode: core_domain::PullMode,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.pull(mode),
        || Err(DomainError::Unknown("pull was interrupted".to_string())),
    )
}

pub(crate) fn edit_in_background(
    repo: SharedRepository,
    edit: WorktreeEdit,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || match &edit {
            WorktreeEdit::Stage(paths) => repo.stage_paths(paths),
            WorktreeEdit::Unstage(paths) => repo.unstage_paths(paths),
            WorktreeEdit::Untrack { paths, ignore } => {
                match repo.untrack_paths(paths) {
                    // Nothing to stop tracking is no reason not to ignore it.
                    Err(DomainError::Unknown(reason)) if reason == core_domain::NOTHING_TRACKED && !ignore.is_empty() => {}
                    result => result?,
                }
                if ignore.is_empty() {
                    Ok(())
                } else {
                    repo.append_gitignore(ignore)
                }
            }
            WorktreeEdit::Commit(message) => repo.commit(message),
            WorktreeEdit::Amend { message, expected_head } => repo.amend(message, expected_head),
        },
        || {
            Err(DomainError::Unknown(
                "worktree edit was interrupted".to_string(),
            ))
        },
    )
}

/// The full message of `commit_id`, to fill the draft when Amend is ticked.
pub(crate) fn commit_message_in_background(
    repo: SharedRepository,
    commit_id: String,
) -> impl Future<Output = Result<String, DomainError>> {
    in_background(
        move || repo.commit_message(&commit_id),
        || Err(DomainError::Unknown("reading the commit message was interrupted".to_string())),
    )
}

/// Undo the HEAD commit, keeping its changes staged, if HEAD is still `expected_head`.
/// Gives back the undone commit's full message.
pub(crate) fn undo_commit_in_background(
    repo: SharedRepository,
    expected_head: String,
) -> impl Future<Output = Result<String, DomainError>> {
    in_background(
        move || repo.undo_commit(&expected_head),
        || Err(DomainError::Unknown("undo commit was interrupted".to_string())),
    )
}

/// Native folder picker. Cancel and a crashed dialog both yield `None`.
pub(crate) fn choose_repository_folder(
    title: &'static str,
) -> impl Future<Output = Option<String>> {
    in_background(
        move || {
            rfd::FileDialog::new()
                .set_title(title)
                .pick_folder()
                .map(|path| path.to_string_lossy().into_owned())
        },
        || None,
    )
}

/// Open and read a repository off-thread. The window swaps workspaces only on `Ok`.
pub(crate) fn open_repository_in_background(
    open: crate::RepositoryOpener,
    path: String,
) -> impl Future<Output = (String, Result<crate::opening::OpenedWorkspace, crate::opening::OpenFailure>)> {
    // The interrupted fallback echoes the requested path, like the success path.
    let echoed = path.clone();
    let started = std::time::Instant::now();
    in_background(
        move || {
            let _span = crate::perf::span("open-repository", &path);
            let result = crate::opening::open_and_read(&open, &path);
            (path, result)
        },
        move || {
            let error = DomainError::Unknown(
                "the open stopped unexpectedly (an internal error); see the crash report".to_string(),
            );
            let failure = crate::opening::OpenFailure::new(
                &echoed,
                crate::opening::OpenStage::Opening,
                &error,
                started.elapsed(),
            );
            (echoed, Err(failure))
        },
    )
}

/// Build a worktree tab's adapter off-thread. Its first load runs as a normal refresh.
pub(crate) fn open_worktree_in_background(
    open: crate::WorktreeOpener,
    path: String,
) -> impl Future<Output = (String, Result<SharedRepository, DomainError>)> {
    let echoed = path.clone();
    in_background(
        move || {
            let _span = crate::perf::span("open-worktree", &path);
            let result = open(&path);
            (path, result)
        },
        move || {
            (
                echoed,
                Err(DomainError::Unknown("worktree open was interrupted".to_string())),
            )
        },
    )
}

/// Read the status of a worktree that has no tab, through a transient adapter the
/// `WorktreeOpener` builds for this one read. Only `status_without_tracking` is called (the
/// read-only view never shows ahead/behind); the adapter is dropped when the read ends. The
/// path and `generation` come back so a stale read is dropped. `kind` is foreground when
/// someone is waiting on the Inspector, background when it only refreshes what is shown.
pub(crate) fn probe_worktree_in_background(
    open: crate::WorktreeOpener,
    path: String,
    generation: u64,
    kind: ReadKind,
) -> impl Future<Output = (String, u64, Result<core_domain::RepoStatus, DomainError>)> {
    let echoed = path.clone();
    in_background(
        move || {
            // The repository handle, and the packs it mapped, are dropped before the slot is.
            let _slot = read_slot(kind);
            let _probe = crate::perf::span("probe", &path);
            let result = {
                let opened = {
                    let _span = crate::perf::span("probe-open", &path);
                    open(&path)
                };
                opened.and_then(|repo| {
                    let _span = crate::perf::span("probe-status", &path);
                    repo.status_without_tracking()
                })
            };
            (path, generation, result)
        },
        move || {
            (
                echoed,
                generation,
                Err(DomainError::Unknown("worktree status read was interrupted".to_string())),
            )
        },
    )
}

pub(crate) fn worktrees_in_background(
    repo: SharedRepository,
) -> impl Future<Output = Result<Vec<Worktree>, DomainError>> {
    in_background(
        move || repo.worktrees(),
        || {
            Err(DomainError::Unknown(
                "worktree list was interrupted".to_string(),
            ))
        },
    )
}

/// What `glancer` reads of each of `repositories`, in order, as one answer keyed by
/// `repository_key`. Blocking file reads, so on a thread of their own.
pub(crate) fn glance_in_background(
    glancer: crate::GlanceKeeper,
    repositories: Vec<String>,
) -> impl Future<Output = Vec<(String, Option<core_domain::RepositoryGlance>)>> {
    in_background(
        move || {
            repositories
                .into_iter()
                .map(|path| {
                    let glance = glancer.glance(&path);
                    (core_domain::repository_key(&path), glance)
                })
                .collect()
        },
        Vec::new,
    )
}

/// Read what the New worktree dialog chooses from. The repository need not be the open one: the
/// adapter is built for this one read.
pub(crate) fn worktree_choices_in_background(
    open: crate::WorktreeOpener,
    repository: String,
) -> impl Future<Output = Result<WorktreeChoices, DomainError>> {
    in_background(
        move || {
            let _slot = read_slot(ReadKind::Foreground);
            open(&repository)?.worktree_choices()
        },
        || Err(DomainError::Unknown("reading the branches was interrupted".to_string())),
    )
}

/// How long the typing in the folder field must stop before it is checked.
const TYPING_PAUSE: std::time::Duration = std::time::Duration::from_millis(250);

/// Look for what is in the way of `wanted`. `None` when a later check was asked for meanwhile.
/// `typed` waits for a pause in the typing first.
pub(crate) fn check_worktree_in_background(
    open: crate::WorktreeOpener,
    repository: String,
    wanted: NewWorktree,
    ask: u64,
    typed: bool,
) -> impl Future<Output = Option<Result<Vec<WorktreeFault>, DomainError>>> {
    in_background(
        move || {
            if typed {
                thread::sleep(TYPING_PAUSE);
            }
            crate::new_worktree::is_newest(ask)
                .then(|| open(&repository).and_then(|repo| repo.check_worktree(&wanted)))
        },
        || Some(Err(DomainError::Unknown("the check was interrupted".to_string()))),
    )
}

/// Make the worktree in `repository`, through an adapter of its own: it need not be the open one.
/// `Ok(Some(_))` is a warning (see `GitRepository::add_worktree`).
pub(crate) fn add_worktree_in_background(
    open: crate::WorktreeOpener,
    repository: String,
    wanted: NewWorktree,
) -> impl Future<Output = Result<Option<String>, DomainError>> {
    in_background(
        move || open(&repository)?.add_worktree(&wanted),
        || Err(DomainError::Unknown("worktree create was interrupted".to_string())),
    )
}

/// Make a missing worktree again, clear its record, or unlock one.
pub(crate) fn upkeep_in_background(
    open: crate::WorktreeOpener,
    repository: String,
    path: String,
    upkeep: crate::new_worktree::Upkeep,
) -> impl Future<Output = Result<(), DomainError>> {
    use crate::new_worktree::Upkeep;
    in_background(
        move || {
            let repo = open(&repository)?;
            match upkeep {
                Upkeep::CreateAgain => repo.restore_worktree(&path),
                Upkeep::ClearRecord => repo.clear_worktree_record(&path),
                Upkeep::Unlock => repo.unlock_worktree(&path),
            }
        },
        || Err(DomainError::Unknown("the worktree command was interrupted".to_string())),
    )
}

/// The worktrees whose folder is missing. A list that cannot be read is empty: the list beside
/// it, read at the same time, says what is wrong.
pub(crate) fn missing_worktrees_in_background(repo: SharedRepository) -> impl Future<Output = Vec<MissingWorktree>> {
    in_background(move || repo.missing_worktrees().unwrap_or_default(), Vec::new)
}

pub(crate) fn worktree_losses_in_background(
    repo: SharedRepository,
    path: String,
) -> impl Future<Output = Result<core_domain::WorktreeLosses, DomainError>> {
    in_background(
        move || repo.worktree_losses(&path),
        || Err(DomainError::Unknown("reading the worktree was interrupted".to_string())),
    )
}

pub(crate) fn remove_worktree_in_background(
    repo: SharedRepository,
    path: String,
    request: crate::worktree_removal::RemovalRequest,
) -> impl Future<Output = Result<crate::worktree_removal::RemovalOutcome, DomainError>> {
    in_background(
        move || crate::worktree_removal::run(repo.as_ref(), &path, request),
        || {
            Err(DomainError::Unknown(
                "worktree remove was interrupted".to_string(),
            ))
        },
    )
}

pub(crate) fn save_settings_in_background(
    save: crate::SettingsSaver,
    settings: core_domain::AppSettings,
) -> impl Future<Output = ()> {
    in_background(
        move || {
            save(settings);
        },
        || {},
    )
}

/// Store `path` as the repository reopened at launch, off the window's thread.
pub(crate) fn remember_in_background(remember: crate::RepositoryRememberer, path: String) -> impl Future<Output = ()> {
    in_background(move || remember(&path), || {})
}

pub(crate) fn init_in_background(
    initialise: crate::RepositoryInitialiser,
    path: String,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || initialise(&path),
        || Err(DomainError::Unknown("init was interrupted".to_string())),
    )
}

/// What a clone reports while it runs: git's progress lines, then how it ended.
#[derive(Debug, Clone)]
pub(crate) enum CloneEvent {
    Line(String),
    Done(Result<String, DomainError>),
}

/// Run a clone on its own thread, streaming its progress. Setting `cancel` stops git.
pub(crate) fn clone_stream(
    clone_repository: crate::RepositoryCloner,
    request: core_domain::CloneRequest,
    cancel: Arc<std::sync::atomic::AtomicBool>,
) -> impl iced::futures::Stream<Item = CloneEvent> {
    let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
    thread::spawn(move || {
        let lines = sender.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            clone_repository(&request, &mut |line| {
                let _ = lines.unbounded_send(CloneEvent::Line(line.to_string()));
            }, &cancel)
        }))
        .unwrap_or_else(|_| Err(DomainError::Unknown("the clone stopped unexpectedly".to_string())));
        let _ = sender.unbounded_send(CloneEvent::Done(result));
    });
    receiver
}

/// Pick a folder, starting in `start` when it is given.
pub(crate) fn choose_folder_in(title: &'static str, start: Option<String>) -> impl Future<Output = Option<String>> {
    in_background(
        move || {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            if let Some(start) = start.filter(|start| std::path::Path::new(start).is_dir()) {
                dialog = dialog.set_directory(start);
            }
            dialog.pick_folder().map(|path| path.to_string_lossy().into_owned())
        },
        || None,
    )
}

/// Pick a program's file.
pub(crate) fn choose_program(title: &'static str) -> impl Future<Output = Option<String>> {
    in_background(
        move || {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            if cfg!(windows) {
                dialog = dialog.add_filter("Programs", &["exe"]);
            }
            dialog.pick_file().map(|path| path.to_string_lossy().into_owned())
        },
        || None,
    )
}

pub(crate) fn load_patch(
    repo: &dyn GitRepository,
    query: PatchQuery,
    line_ends: LineEnds,
) -> Result<Vec<Patch>, DomainError> {
    match query {
        PatchQuery::Commit(id) => repo.commit_patch_as(&id, line_ends),
        PatchQuery::File { path, place } => repo.file_patch_as(&path, place, line_ends).map(|patch| vec![patch]),
    }
}

pub(crate) fn load_patch_in_background(
    repo: SharedRepository,
    query: PatchQuery,
    line_ends: LineEnds,
) -> impl Future<Output = Result<Vec<Patch>, DomainError>> {
    in_background(
        move || load_patch(repo.as_ref(), query, line_ends),
        || {
            Err(DomainError::Unknown(
                "patch load was interrupted".to_string(),
            ))
        },
    )
}

/// The span of several commits selected in the history, read through the Outgoing reads of the
/// worktree at `worktree`: [`crate::commit_span::read_span`] on a thread.
pub(crate) fn read_span_in_background(
    opener: crate::OutgoingOpenerKeeper,
    worktree: String,
    ids: Vec<String>,
) -> impl Future<Output = Result<crate::commit_span::SpanRead, DomainError>> {
    in_background(
        move || crate::commit_span::read_span(opener.as_ref(), &worktree, &ids),
        || Err(DomainError::Unknown("reading the selected commits was interrupted".to_string())),
    )
}

/// One file's net diff across several selected commits: the two sides of `comparison`.
pub(crate) fn read_span_diff_in_background(
    reads: crate::outgoing_window::Reads,
    comparison: core_domain::OutgoingComparison,
) -> impl Future<Output = Result<core_domain::OutgoingDiff, DomainError>> {
    in_background(
        move || reads.0.outgoing_diff(comparison.left.as_ref(), comparison.right.as_ref()),
        || Err(DomainError::Unknown("reading the diff was interrupted".to_string())),
    )
}

/// Both whole texts of one file's diff, for the Diff window, and whether its file can be opened.
pub(crate) fn read_diff_in_background(
    repo: SharedRepository,
    source: core_domain::DiffSource,
    root: String,
) -> impl Future<Output = Result<crate::diff_window::DiffRead, DomainError>> {
    in_background(
        move || crate::diff_window::read_diff(repo.as_ref(), &source, &root),
        || Err(DomainError::Unknown("reading the diff was interrupted".to_string())),
    )
}

/// Jump to Source: [`crate::diff_window::open_file`] on a thread.
pub(crate) fn open_file_in_background(
    editor: crate::EditorKeeper,
    command: String,
    root: String,
    path: String,
    line: u32,
) -> impl Future<Output = Result<(), String>> {
    in_background(
        move || crate::diff_window::open_file(editor.as_ref(), &command, &root, &path, line),
        || Err("Could not start the editor: it was interrupted".to_string()),
    )
}

/// Push, apply, pop, or drop.
#[derive(Debug, Clone)]
pub(crate) enum StashAction {
    /// `git stash push [-u] [-m <message>]`.
    Push { message: String, include_untracked: bool },
    /// `git stash push [-m <message>] -- <paths>…`
    PushPaths { message: String, paths: Vec<String> },
    Apply(core_domain::Stash),
    Pop(core_domain::Stash),
    Drop(core_domain::Stash),
}

/// Create or rename one local branch, or set the upstream it tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BranchAction {
    /// `follow` makes a remote `start` its upstream, when `name` is that branch's own.
    Create { name: String, start: String, follow: bool },
    Rename { from: String, to: String },
}

/// Cherry-pick, reset, merge, or rebase the commit or branch the user confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HistoryAction {
    CherryPick { id: String },
    /// A new commit that undoes `id` on the current branch.
    Revert { id: String },
    Reset { id: String, mode: ResetMode },
    Merge { name: String, no_ff: bool },
    Rebase { name: String },
    /// Stop the merge, rebase… in progress and restore the state before it.
    Abort(core_domain::RepoOperation),
    /// Finish it once conflicts are resolved.
    Continue(core_domain::RepoOperation),
    /// Leave out the commit it is stopped at.
    Skip(core_domain::RepoOperation),
    /// Keep one side of a conflicted file and stage it.
    /// `kept` is the side's name in a rebase, for the activity log.
    Resolve { path: String, side: core_domain::ConflictSide, kept: Option<String> },
    /// Resolve a conflicted file in the user's merge tool; git stages it when the tool saves.
    MergeTool { path: String, tool: String },
    /// Resolve a conflicted file in whichever merge tool applies here: the one the user chose
    /// in git, otherwise the built-in resolver.
    ResolveInTool { path: String },
}

impl HistoryAction {
    /// It is a step of the merge, rebase… that is stopped, and not something else.
    pub(crate) fn goes_on(&self) -> bool {
        matches!(
            self,
            Self::Continue(_) | Self::Skip(_) | Self::Resolve { .. } | Self::MergeTool { .. } | Self::ResolveInTool { .. }
        )
    }
}

pub(crate) fn merge_preview_in_background(
    repo: SharedRepository,
    name: String,
) -> impl Future<Output = Result<core_domain::MergePreview, DomainError>> {
    in_background(
        move || repo.merge_preview(&name),
        || Err(DomainError::Unknown("merge preview was interrupted".to_string())),
    )
}

pub(crate) fn history_in_background(
    repo: SharedRepository,
    action: HistoryAction,
    look: core_domain::MergeToolLook,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || match action {
            HistoryAction::CherryPick { id } => repo.cherry_pick(&id),
            HistoryAction::Revert { id } => repo.revert(&id),
            HistoryAction::Reset { id, mode } => repo.reset(&id, mode),
            HistoryAction::Merge { name, no_ff } => repo.merge_branch(&name, no_ff),
            HistoryAction::Abort(operation) => repo.abort_operation(operation),
            HistoryAction::Continue(operation) => repo.continue_operation(operation),
            HistoryAction::Skip(operation) => repo.skip_operation(operation),
            HistoryAction::Resolve { path, side, .. } => repo.resolve_conflict(&path, side),
            HistoryAction::Rebase { name } => repo.rebase_onto(&name),
            HistoryAction::MergeTool { path, tool } => repo.run_merge_tool(&path, &tool, &look),
            HistoryAction::ResolveInTool { path } => match repo.merge_tool()? {
                Some(tool) => repo.run_merge_tool(&path, &tool, &look),
                None => Err(DomainError::Unknown(
                    "No merge tool to open: Cthulhu Resolve is not built beside the app, and git has no merge.tool set."
                        .to_string(),
                )),
            },
        },
        || {
            Err(DomainError::Unknown(
                "history update was interrupted".to_string(),
            ))
        },
    )
}

/// Which merge tool `git mergetool` would run in this repository, if one is set up.
pub(crate) fn merge_tool_in_background(
    repo: SharedRepository,
) -> impl Future<Output = Result<Option<String>, DomainError>> {
    in_background(
        move || repo.merge_tool(),
        || Err(DomainError::Unknown("merge tool lookup was interrupted".to_string())),
    )
}

/// The web page of the remote branch that `branch` stands for, for the menu open on it. `None`
/// when there is none, its service's pages are not known, or it could not be read: the menu
/// greys its row, whichever it is.
pub(crate) fn branch_page_in_background(
    repo: SharedRepository,
    branch: String,
    is_remote: bool,
) -> impl Future<Output = Option<crate::context_menu::BranchPage>> {
    in_background(
        move || {
            let found = repo.remote_branch(&branch, is_remote).ok().flatten()?;
            let url = crate::clone_source::branch_page(&found.address, &found.name)?;
            let other_name = (!is_remote && found.name != branch).then(|| format!("{}/{}", found.remote, found.name));
            Some(crate::context_menu::BranchPage { url, other_name })
        },
        || None,
    )
}

pub(crate) fn branch_in_background(
    repo: SharedRepository,
    action: BranchAction,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || match action {
            BranchAction::Create { name, start, follow } => repo.create_branch(&name, &start, follow),
            BranchAction::Rename { from, to } => repo.rename_branch(&from, &to),
        },
        || {
            Err(DomainError::Unknown(
                "branch update was interrupted".to_string(),
            ))
        },
    )
}

/// Search for stash commits that no longer have an entry. `git fsck` reads every object, so
/// it takes a read slot like the other repository reads.
pub(crate) fn lost_stashes_in_background(
    repo: SharedRepository,
) -> impl Future<Output = Result<Vec<core_domain::LostStash>, DomainError>> {
    in_background(
        move || {
            let _slot = read_slot(ReadKind::Foreground);
            repo.lost_stashes()
        },
        || Err(DomainError::Unknown("the search for lost stashes was interrupted".to_string())),
    )
}

pub(crate) fn apply_stash_commit_in_background(
    repo: SharedRepository,
    commit_id: String,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.apply_stash_commit(&commit_id),
        || Err(DomainError::Unknown("applying the stash was interrupted".to_string())),
    )
}

pub(crate) fn stash_in_background(
    repo: SharedRepository,
    action: StashAction,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || match action {
            StashAction::Push { message, include_untracked } => repo.stash_push(&message, include_untracked),
            StashAction::PushPaths { message, paths } => repo.stash_push_paths(&message, &paths),
            StashAction::Apply(stash) => repo.stash_apply(&stash.commit_id),
            StashAction::Pop(stash) => repo.stash_pop(&stash.commit_id),
            StashAction::Drop(stash) => repo.stash_drop(&stash.commit_id),
        },
        || Err(DomainError::Unknown("stash was interrupted".to_string())),
    )
}

/// Discard each file from the place it sits in (a selection can span Staged and Changes).
pub(crate) fn discard_paths_in_background(
    repo: SharedRepository,
    files: Vec<crate::changes::MarkedFile>,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || {
            // Unstaged edits first: discarding a file's staged change can delete it.
            let (staged, others): (Vec<_>, Vec<_>) =
                files.into_iter().partition(|file| file.place == core_domain::FileDisposition::Staged);
            for file in others.iter().chain(&staged) {
                repo.discard_path(&file.path, file.place)?;
            }
            Ok(())
        },
        || Err(DomainError::Unknown("discard was interrupted".to_string())),
    )
}

pub(crate) fn append_gitignore_in_background(
    repo: SharedRepository,
    patterns: Vec<String>,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.append_gitignore(&patterns),
        || {
            Err(DomainError::Unknown(
                "gitignore update was interrupted".to_string(),
            ))
        },
    )
}

pub(crate) fn stage_hunk_in_background(
    repo: SharedRepository,
    path: String,
    hunk: Hunk,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.stage_hunk(&path, &hunk),
        || {
            Err(DomainError::Unknown(
                "stage hunk was interrupted".to_string(),
            ))
        },
    )
}

pub(crate) fn discard_hunk_in_background(
    repo: SharedRepository,
    path: String,
    hunk: Hunk,
    place: FileDisposition,
) -> impl Future<Output = Result<(), DomainError>> {
    in_background(
        move || repo.discard_hunk(&path, &hunk, place),
        || {
            Err(DomainError::Unknown(
                "discard hunk was interrupted".to_string(),
            ))
        },
    )
}

pub(crate) fn error_message(error: &DomainError) -> String {
    match error {
        DomainError::RepositoryNotFound => "Not a Git repository.".to_string(),
        DomainError::AccessDenied => "Access denied.".to_string(),
        DomainError::AuthenticationFailed => {
            "Kilo authentication failed. Paste a valid API key under Settings → Agents and Models."
                .to_string()
        }
        DomainError::HeadMoved { .. } => crate::git_error::HEAD_MOVED.to_string(),
        DomainError::SwitchedWithWarning(reason) => {
            format!("The branch was switched, but the post-checkout hook failed.\n{reason}")
        }
        DomainError::UpstreamHasAnotherName { branch, upstream, .. } => {
            format!("{branch} follows {upstream}, which has another name. Push again to choose where it goes.")
        }
        // git's own words follow the explanation: the status bar unfolds them under "details".
        DomainError::WorkflowRefused(refusal) => format!("{}\n\n{}", refusal.explanation(), crate::opening::redact(&refusal.raw)),
        DomainError::Unknown(message) => message.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_starts_the_program_it_was_given_or_finds_one() {
        let (program, args) = shell_launch(r#""C:\Program Files\Git\bin\bash.exe" --login -i"#);
        assert_eq!((program.as_str(), args), (r"C:\Program Files\Git\bin\bash.exe", vec!["--login".to_string(), "-i".to_string()]));
        assert_eq!(shell_launch(" "), shell_launch(""), "blanks are no program");
        assert!(!shell_launch("").0.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn only_the_shells_this_computer_has_are_offered() {
        let disk = tempfile::tempdir().expect("disk");
        let (system, git) = (disk.path().join("system"), disk.path().join("Git"));
        for file in [system.join("cmd.exe"), git.join("cmd").join("git.exe"), git.join("mingw64").join("bin").join("git.exe"), git.join("bin").join("bash.exe")] {
            std::fs::create_dir_all(file.parent().expect("folder")).expect("folder");
            std::fs::write(file, "").expect("file");
        }
        let names = |folders: &[std::path::PathBuf]| shells_in(folders).iter().map(|shell| shell.name).collect::<Vec<_>>();
        assert_eq!(names(std::slice::from_ref(&system)), ["Command Prompt"]);
        let inside_git_bash = [git.join("mingw64").join("bin"), system.clone()];
        assert_eq!(names(&inside_git_bash), ["Command Prompt", "Git Bash"], "its PATH has git a folder deeper");
        let folders = [system, git.join("cmd")];
        assert_eq!(names(&folders), ["Command Prompt", "Git Bash"]);
        let bash = shells_in(&folders).pop().expect("bash").command;
        assert_eq!(shell_launch(&bash).0, git.join("bin").join("bash.exe").to_string_lossy());
        assert_eq!(shell_name(&shell_launch(&bash).0), "bash");
    }
    use core_domain::{Branch, Commit, DomainError, LineCounts};
    use test_support::FakeGitRepository;

    #[test]
    fn base64_pads_like_the_standard_alphabet() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b""), "");
    }

    /// Every event of one command, in order.
    fn run_to_end(cwd: &str, command: &str) -> Vec<ShellEvent> {
        let (sender, mut receiver) = iced::futures::channel::mpsc::unbounded();
        run_shell(cwd, command, sender);
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        events
    }

    #[test]
    fn a_shell_command_streams_its_lines_and_reports_where_cd_left_it() {
        let root = std::env::temp_dir().join(format!("gitcthulhu-shell-{}", std::process::id()));
        let inner = root.join("inner dir");
        std::fs::create_dir_all(&inner).expect("folders");
        let events = run_to_end(&inner.to_string_lossy(), "echo hello; cd ..");
        let _ = std::fs::remove_dir_all(&root);

        assert!(matches!(events.first(), Some(ShellEvent::Started(_))), "{events:?}");
        assert!(
            events.contains(&ShellEvent::Line { error: false, text: "hello".into() }),
            "{events:?}"
        );
        let Some(ShellEvent::Finished { cwd: Some(cwd), .. }) = events.last() else {
            panic!("no folder reported: {events:?}");
        };
        assert!(
            core_domain::same_repository_path(cwd, &root.to_string_lossy()),
            "{cwd} vs {}",
            root.display()
        );
    }

    /// A value that would run a second command if it were ever pasted into the script.
    #[test]
    fn a_custom_action_value_in_the_environment_reaches_the_command_as_text_and_is_not_run() {
        const HOSTILE: &str = "x; echo INJECTED; $(echo INJECTED) `echo INJECTED` \"'";
        let folder = std::env::temp_dir();
        let run = core_domain::action_run(
            "echo {branch}",
            &core_domain::ActionValues { branch: HOSTILE.into(), ..Default::default() },
            core_domain::ActionShell::here(),
        );
        let (sender, mut receiver) = iced::futures::channel::mpsc::unbounded();
        run_shell_with_environment(&folder.to_string_lossy(), &run.script, &run.environment, sender);
        let mut printed = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            if let ShellEvent::Line { error: false, text } = event {
                printed.push(text);
            }
        }
        assert_eq!(printed, vec![HOSTILE.to_string()], "one line, the name itself");
    }

    #[test]
    fn standard_error_is_flagged() {
        let folder = std::env::temp_dir();
        let command = if cfg!(windows) {
            "[Console]::Error.WriteLine('broken')"
        } else {
            "echo broken >&2"
        };
        let events = run_to_end(&folder.to_string_lossy(), command);
        assert!(
            events.contains(&ShellEvent::Line { error: true, text: "broken".into() }),
            "{events:?}"
        );
    }

    fn commit(id: &str) -> Commit {
        Commit {
            id: id.to_string(),
            parent_ids: vec![],
            author: "Test Author".to_string(),
            message: format!("commit {id}"),
            timestamp: 0,
        }
    }

    fn branch(name: &str, is_head: bool) -> Branch {
        Branch {
            name: name.to_string(),
            is_remote: false,
            is_head,
            tip: String::new(),
        ahead: 0,
        behind: 0,
        }
    }

    fn populated_repo() -> FakeGitRepository {
        FakeGitRepository {
            log_result: Ok(vec![commit("aaaaaaa1"), commit("bbbbbbb2")]),
            branches_result: Ok(vec![branch("main", true), branch("feature/x", false)]),
            remotes_result: Ok(vec!["origin".to_string()]),
            ..FakeGitRepository::ok()
        }
    }

    struct PanickingRepository;

    impl GitRepository for PanickingRepository {
        fn status(&self) -> Result<core_domain::RepoStatus, DomainError> {
            panic!("simulated adapter crash")
        }
        fn log(&self, _max_count: Option<usize>) -> Result<Vec<Commit>, DomainError> {
            unreachable!("status panics first")
        }
        fn branches(&self) -> Result<Vec<Branch>, DomainError> {
            unreachable!("status panics first")
        }
        fn stashes(&self) -> Result<Vec<core_domain::Stash>, DomainError> {
            unreachable!("status panics first")
        }
        fn tags(&self) -> Result<Vec<core_domain::Tag>, DomainError> {
            unreachable!("status panics first")
        }
        fn worktrees(&self) -> Result<Vec<core_domain::Worktree>, DomainError> {
            unreachable!("not used by load_repository")
        }
        fn add_worktree(&self, _wanted: &NewWorktree) -> Result<Option<String>, DomainError> {
            unreachable!("not used by load_repository")
        }
        fn remove_worktree(&self, _path: &str, _force: bool) -> Result<core_domain::WorktreeRemoval, DomainError> {
            unreachable!("not used by load_repository")
        }
        fn checkout_branch(&self, _branch_name: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn checkout_detached(&self, _commit_id: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn create_branch(&self, _name: &str, _start_point: &str, _follow: bool) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn rename_branch(&self, _from: &str, _to: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn delete_branch(&self, _name: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn cherry_pick(&self, _commit_id: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn reset(
            &self,
            _commit_id: &str,
            _mode: core_domain::ResetMode,
        ) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn merge_branch(&self, _name: &str, _no_ff: bool) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn rebase_onto(&self, _name: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn fetch(&self, _prune: bool, _limit: Option<std::time::Duration>) -> Result<bool, DomainError> {
            unreachable!("not used by load_repository")
        }
        fn push(&self) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn pull(&self, _mode: core_domain::PullMode) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn stage_paths(&self, _paths: &[String]) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn unstage_paths(&self, _paths: &[String]) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn untrack_paths(&self, _paths: &[String]) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn commit(&self, _message: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn commit_patch_as(&self, _commit_id: &str, _line_ends: LineEnds) -> Result<Vec<core_domain::Patch>, DomainError> {
            unreachable!("not used by load_repository")
        }
        fn file_patch_as(
            &self,
            _path: &str,
            _place: core_domain::FileDisposition,
            _line_ends: LineEnds,
        ) -> Result<core_domain::Patch, DomainError> {
            unreachable!("not used by load_repository")
        }
        fn discard_path(
            &self,
            _path: &str,
            _place: core_domain::FileDisposition,
        ) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn stage_hunk(&self, _path: &str, _hunk: &core_domain::Hunk) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn discard_hunk(
            &self,
            _path: &str,
            _hunk: &core_domain::Hunk,
            _place: core_domain::FileDisposition,
        ) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn stash_push(&self, _message: &str, _include_untracked: bool) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn abort_operation(&self, _operation: core_domain::RepoOperation) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn continue_operation(&self, _operation: core_domain::RepoOperation) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn resolve_conflict(&self, _path: &str, _side: core_domain::ConflictSide) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn compare_file_as(&self, _path: &str, _left: &str, _right: Option<&str>, _line_ends: LineEnds) -> Result<Patch, DomainError> {
            unreachable!("not used by load_repository")
        }
        fn stash_push_paths(&self, _message: &str, _paths: &[String]) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn append_gitignore(&self, _patterns: &[String]) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn stash_apply(&self, _commit_id: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn stash_pop(&self, _commit_id: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
        fn stash_drop(&self, _commit_id: &str) -> Result<(), DomainError> {
            unreachable!("not used by load_repository")
        }
    }

    #[test]
    fn load_repository_reports_status_log_and_branches_in_order() {
        let events = load_repository(&populated_repo());
        assert_eq!(events.len(), 10);
        assert!(matches!(&events[8], ViewEvent::IncomingUpdated(fetched) if fetched.commits.is_empty()));
        assert!(matches!(&events[9], ViewEvent::FetchedAt(None)));
        assert!(matches!(&events[0], ViewEvent::StatusUpdated(_)));
        assert!(
            matches!(&events[1], ViewEvent::LogUpdated(commits) if commits.len() == 2 && commits[0].id == "aaaaaaa1")
        );
        assert!(
            matches!(&events[2], ViewEvent::BranchesUpdated(branches) if branches.len() == 2 && branches[0].is_head)
        );
        assert!(matches!(&events[3], ViewEvent::StashesUpdated(stashes) if stashes.is_empty()));
        assert!(matches!(&events[4], ViewEvent::TagsUpdated(tags) if tags.is_empty()));
        assert!(matches!(&events[5], ViewEvent::UnpushedUpdated(ids) if ids.is_empty()));
        assert!(matches!(&events[6], ViewEvent::LineCountsUpdated(counts) if *counts == LineCounts::default()));
        assert!(matches!(&events[7], ViewEvent::RemotesUpdated(remotes) if *remotes == ["origin"]));
    }

    #[test]
    fn load_repository_keeps_other_results_when_one_call_fails() {
        let repo = FakeGitRepository {
            branches_result: Err(DomainError::AccessDenied),
            ..populated_repo()
        };
        let events = load_repository(&repo);
        assert!(matches!(&events[0], ViewEvent::StatusUpdated(_)));
        assert!(matches!(&events[1], ViewEvent::LogUpdated(commits) if commits.len() == 2));
        assert!(matches!(
            &events[2],
            ViewEvent::ErrorOccurred(DomainError::AccessDenied)
        ));
    }

    #[test]
    fn load_repository_reports_missing_repository_for_every_call() {
        let repo = FakeGitRepository {
            status_result: Err(DomainError::RepositoryNotFound),
            log_result: Err(DomainError::RepositoryNotFound),
            branches_result: Err(DomainError::RepositoryNotFound),
            stashes_result: Err(DomainError::RepositoryNotFound),
            tags_result: Err(DomainError::RepositoryNotFound),
            unpushed_result: Err(DomainError::RepositoryNotFound),
            line_counts_result: Err(DomainError::RepositoryNotFound),
            remotes_result: Err(DomainError::RepositoryNotFound),
            ..FakeGitRepository::ok()
        };
        let events = load_repository(&repo);
        assert_eq!(events.len(), 10);
        // The incoming marks and the last fetch are hints: never errors of their own.
        assert!(matches!(&events[8], ViewEvent::IncomingUpdated(fetched) if fetched.commits.is_empty()));
        assert!(matches!(&events[9], ViewEvent::FetchedAt(None)));
        assert!(events[..8].iter().all(|event| matches!(
            event,
            ViewEvent::ErrorOccurred(DomainError::RepositoryNotFound)
        )));
    }

    fn load_in_background(part: LoadPart) -> Vec<ViewEvent> {
        iced::futures::executor::block_on(load_part_in_background(
            Arc::new(populated_repo()),
            part,
            COMMIT_PAGE_SIZE,
            None,
            String::new(),
        ))
    }

    #[test]
    fn the_graph_part_reads_history_branches_and_tags() {
        let events = load_in_background(LoadPart::Graph);
        assert_eq!(events.len(), 3);
        assert!(matches!(&events[0], ViewEvent::LogUpdated(commits) if commits.len() == 2));
        assert!(matches!(&events[1], ViewEvent::BranchesUpdated(branches) if branches.len() == 2));
        assert!(matches!(&events[2], ViewEvent::TagsUpdated(tags) if tags.is_empty()));
    }

    fn roots(tip: &str) -> HistoryRoots {
        HistoryRoots { tips: vec![tip.to_string()], head: Some(tip.to_string()), shallow: vec![] }
    }

    /// The graph part of a repository that answers `answers` when asked for its roots.
    fn graph_with(answers: &[&str], known: Option<&HistoryRoots>) -> Vec<ViewEvent> {
        let repo = populated_repo();
        *repo.history_roots_answers.lock().expect("unpoisoned") = answers.iter().map(|tip| roots(tip)).collect();
        load_part(&repo, LoadPart::Graph, COMMIT_PAGE_SIZE, known, "")
    }

    #[test]
    fn the_log_is_not_read_again_while_no_branch_moved() {
        let events = graph_with(&["a"], Some(&roots("a")));
        assert_eq!(events.len(), 2, "{events:?}");
        assert!(matches!(&events[0], ViewEvent::BranchesUpdated(_)));
        assert!(matches!(&events[1], ViewEvent::TagsUpdated(_)));
    }

    #[test]
    fn a_log_read_says_what_it_was_read_from_unless_a_branch_moved_meanwhile() {
        for known in [None, Some(roots("a"))] {
            let events = graph_with(&["b"], known.as_ref());
            assert!(matches!(&events[0], ViewEvent::LogUpdated(_)), "{events:?}");
            assert!(matches!(&events[1], ViewEvent::HistoryRootsRead(from) if *from == roots("b")), "{events:?}");
        }
        let moved = graph_with(&["a", "b"], None);
        assert!(matches!(&moved[0], ViewEvent::LogUpdated(_)));
        assert!(!moved.iter().any(|event| matches!(event, ViewEvent::HistoryRootsRead(_))), "{moved:?}");
    }

    #[test]
    fn a_log_that_could_not_be_read_is_read_again_next_time() {
        let repo = FakeGitRepository { log_result: Err(DomainError::RepositoryNotFound), ..populated_repo() };
        repo.history_roots_answers.lock().expect("unpoisoned").push(roots("a"));
        let events = load_part(&repo, LoadPart::Graph, COMMIT_PAGE_SIZE, None, "");
        assert!(!events.iter().any(|event| matches!(event, ViewEvent::HistoryRootsRead(_))), "{events:?}");
    }

    #[test]
    fn the_changes_part_reads_status_then_line_counts() {
        let events = load_in_background(LoadPart::Changes);
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], ViewEvent::StatusUpdated(_)));
        assert!(matches!(&events[1], ViewEvent::LineCountsUpdated(_)));
    }

    #[test]
    fn the_extras_part_reads_stashes_unpushed_and_remotes() {
        let events = load_in_background(LoadPart::Extras);
        assert_eq!(events.len(), 5);
        assert!(matches!(&events[0], ViewEvent::StashesUpdated(stashes) if stashes.is_empty()));
        assert!(matches!(&events[1], ViewEvent::UnpushedUpdated(_)));
        assert!(matches!(&events[2], ViewEvent::RemotesUpdated(_)));
        assert!(matches!(&events[3], ViewEvent::IncomingUpdated(_)));
        assert!(matches!(&events[4], ViewEvent::FetchedAt(_)));
    }

    #[test]
    fn the_parts_together_read_what_one_whole_load_reads() {
        let whole = load_repository(&populated_repo());
        let parts: Vec<ViewEvent> = [LoadPart::Graph, LoadPart::Changes, LoadPart::Extras]
            .into_iter()
            .flat_map(load_in_background)
            .collect();
        let names = |events: &[ViewEvent]| {
            let mut names: Vec<String> =
                events.iter().map(|event| format!("{event:?}").split('(').next().unwrap_or_default().to_string()).collect();
            names.sort();
            names
        };
        assert_eq!(names(&parts), names(&whole), "no read is lost or doubled by the split");
    }

    #[test]
    fn background_load_reports_a_crashed_adapter_as_an_error() {
        let events = iced::futures::executor::block_on(load_part_in_background(
            Arc::new(PanickingRepository),
            LoadPart::Graph,
            COMMIT_PAGE_SIZE,
            None,
            String::new(),
        ));
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            ViewEvent::ErrorOccurred(DomainError::Unknown(_))
        ));
    }

    fn one_line_patch(path: &str) -> Patch {
        Patch {
            path: path.to_string(),
            hunks: vec![Hunk {
                header: "@@ -1 +1 @@".to_string(),
                lines: vec![
                    core_domain::DiffLine::new(core_domain::DiffLineKind::Added, "a"),
                    core_domain::DiffLine::new(core_domain::DiffLineKind::Removed, "b"),
                ],
            }],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }
    }

    type Captured = Arc<std::sync::Mutex<Option<crate::SuggestionRequest>>>;

    /// A suggester that keeps the request it was given and answers with a fixed message.
    fn capturing() -> (crate::CommitSuggester, Captured) {
        let seen: Captured = Arc::default();
        let keep = Arc::clone(&seen);
        let suggester: crate::CommitSuggester = Arc::new(move |_, _, request| {
            *keep.lock().unwrap() = Some(request);
            crate::CommitSuggestion { message: Ok("Fix x".to_string()), note: None, exchange: crate::ProviderExchange::kilo("ok") }
        });
        (suggester, seen)
    }

    fn staged(path: &str) -> crate::suggestion::ScopedFile {
        crate::suggestion::ScopedFile {
            path: path.to_string(),
            place: FileDisposition::Staged,
            kind: core_domain::ChangeKind::Modified,
            lines: Some((2, 0)),
        }
    }

    fn patch_of(chars: usize) -> Patch {
        Patch {
            path: "ignored.rs".to_string(),
            hunks: vec![Hunk {
                header: "@@ -0,0 +1 @@".to_string(),
                lines: vec![core_domain::DiffLine::new(core_domain::DiffLineKind::Added, "z".repeat(chars))],
            }],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }
    }

    fn suggest_now(repo: FakeGitRepository, scope: crate::suggestion::Scope) -> (Arc<FakeGitRepository>, Option<crate::SuggestionRequest>) {
        let repo = Arc::new(repo);
        let (suggester, seen) = capturing();
        let _ = iced::futures::executor::block_on(suggest_commit_in_background(
            repo.clone(),
            scope,
            vec![],
            None,
            String::new(),
            "model".to_string(),
            suggester,
        ));
        let request = seen.lock().unwrap().clone();
        (repo, request)
    }

    #[test]
    fn reading_stops_once_the_diff_budget_is_spent() {
        let repo = FakeGitRepository { file_patch_result: Ok(patch_of(5_000)), ..FakeGitRepository::ok() };
        let files = (0..300).map(|n| staged(&format!("f{n}.rs"))).collect();
        let (repo, request) = suggest_now(repo, crate::suggestion::Scope { files, amend_head: None });
        let request = request.expect("the suggester was asked");
        // 12,000 characters of budget at 3,000 a file: four reads, then the loaded counts.
        assert_eq!(*repo.file_patch_calls.lock().unwrap(), 4);
        assert_eq!(request.files.len(), 200);
        assert_eq!(request.more_files, 100);
        assert_eq!(request.files[0].lines, Some((1, 0)), "read from the patch");
        assert_eq!(request.files[10].lines, Some((2, 0)), "taken from the loaded counts");
    }

    #[test]
    fn an_untracked_file_without_a_loaded_count_is_not_read() {
        let repo = FakeGitRepository { file_patch_result: Ok(patch_of(10)), ..FakeGitRepository::ok() };
        let big = crate::suggestion::ScopedFile {
            path: "dump.log".to_string(),
            place: FileDisposition::Untracked,
            kind: core_domain::ChangeKind::Untracked,
            lines: None,
        };
        let (repo, request) = suggest_now(repo, crate::suggestion::Scope { files: vec![staged("a.rs"), big], amend_head: None });
        let request = request.expect("the suggester was asked");
        assert_eq!(*repo.file_patch_calls.lock().unwrap(), 1, "only a.rs was read");
        assert_eq!(request.files[1].path, "dump.log");
        assert_eq!((request.files[1].lines, request.files[1].binary), (None, false));
    }

    #[test]
    fn the_suggester_gets_the_staged_files_with_their_counts() {
        let repo = FakeGitRepository { file_patch_result: Ok(one_line_patch("ignored.rs")), ..FakeGitRepository::ok() };
        let (suggester, seen) = capturing();
        let scope = crate::suggestion::Scope { files: vec![staged("src/x.rs")], amend_head: None };
        let result = iced::futures::executor::block_on(suggest_commit_in_background(
            Arc::new(repo),
            scope,
            vec!["Fix y".to_string()],
            Some("main".to_string()),
            "token".to_string(),
            "model".to_string(),
            suggester,
        ));
        assert_eq!(result.message, Ok("Fix x".to_string()));
        let request = seen.lock().unwrap().clone().expect("the suggester was asked");
        assert_eq!(
            request.files,
            vec![crate::SuggestionFile {
                path: "src/x.rs".to_string(),
                kind: core_domain::ChangeKind::Modified,
                lines: Some((1, 1)),
                binary: false,
            }]
        );
        assert!(request.diff.starts_with("# src/x.rs\n"), "{}", request.diff);
        assert_eq!(request.recent_subjects, vec!["Fix y".to_string()]);
        assert_eq!(request.branch.as_deref(), Some("main"));
        assert!(!request.amending);
    }

    #[test]
    fn amending_reads_the_last_commit_first() {
        let repo = FakeGitRepository {
            commit_patch_result: Ok(vec![one_line_patch("old.rs")]),
            file_patch_result: Ok(one_line_patch("ignored.rs")),
            ..FakeGitRepository::ok()
        };
        let (suggester, seen) = capturing();
        let scope = crate::suggestion::Scope { files: vec![staged("src/x.rs")], amend_head: Some("abc".to_string()) };
        let _ = iced::futures::executor::block_on(suggest_commit_in_background(
            Arc::new(repo),
            scope,
            vec![],
            None,
            String::new(),
            "model".to_string(),
            suggester,
        ));
        let request = seen.lock().unwrap().clone().expect("the suggester was asked");
        let paths: Vec<_> = request.files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, vec!["old.rs", "src/x.rs"]);
        assert!(request.amending);
    }

    #[test]
    fn amending_an_empty_commit_with_nothing_staged_does_not_ask_the_model() {
        let repo = FakeGitRepository { commit_patch_result: Ok(vec![]), ..FakeGitRepository::ok() };
        let (suggester, seen) = capturing();
        let scope = crate::suggestion::Scope { files: vec![], amend_head: Some("abc".to_string()) };
        let result = iced::futures::executor::block_on(suggest_commit_in_background(
            Arc::new(repo),
            scope,
            vec![],
            None,
            String::new(),
            "model".to_string(),
            suggester,
        ));
        assert_eq!(result.message, Err(DomainError::Unknown("Those files have no diff to describe.".to_string())));
        assert!(seen.lock().unwrap().is_none());
    }

    #[test]
    fn background_checkout_returns_the_adapter_result() {
        let refusing = FakeGitRepository {
            checkout_result: Err(DomainError::AccessDenied),
            ..FakeGitRepository::ok()
        };
        let ok = iced::futures::executor::block_on(checkout_in_background(
            Arc::new(FakeGitRepository::ok()),
            "feature".to_string(),
        ));
        let refused = iced::futures::executor::block_on(checkout_in_background(
            Arc::new(refusing),
            "feature".to_string(),
        ));
        assert_eq!(ok, Ok(()));
        assert_eq!(refused, Err(DomainError::AccessDenied));
    }

    fn stash_and_switch(repo: FakeGitRepository) -> Result<(), DomainError> {
        iced::futures::executor::block_on(stash_and_checkout_in_background(Arc::new(repo), "feature".to_string()))
    }

    #[test]
    fn stash_and_switch_pops_the_stash_back_when_the_checkout_fails() {
        let refused = stash_and_switch(stashing_repo(FakeGitRepository {
            checkout_result: Err(DomainError::Unknown("error: pathspec 'feature' did not match".to_string())),
            ..FakeGitRepository::ok()
        }));
        assert_eq!(
            refused,
            Err(DomainError::Unknown(
                "Your changes are back.\nerror: pathspec 'feature' did not match".to_string()
            ))
        );
        assert_eq!(summary_of(refused), "Your changes are back.");
    }

    /// The one line the collapsed status strip shows for a failed job.
    fn summary_of(result: Result<(), DomainError>) -> String {
        let Err(DomainError::Unknown(message)) = result else {
            panic!("expected git's message, got {result:?}");
        };
        crate::git_error::present(&message).summary
    }

    /// A new file staged and then edited is in both lists. Its staged change is a deletion, after
    /// which there is no later edit left to discard.
    #[test]
    fn a_discard_takes_unstaged_edits_before_staged_changes() {
        use core_domain::FileDisposition::{Staged, Unstaged, Untracked};
        let file = |path: &str, place| crate::changes::MarkedFile { path: path.to_string(), place };
        let repo = Arc::new(FakeGitRepository::ok());
        let files = vec![file("new.rs", Staged), file("new.rs", Unstaged), file("x.log", Untracked)];
        let done = iced::futures::executor::block_on(discard_paths_in_background(repo.clone(), files));
        assert_eq!(done, Ok(()));
        let order: Vec<_> = repo.discards.lock().expect("discards").iter().map(|(_, place)| *place).collect();
        assert_eq!(order, [Unstaged, Untracked, Staged]);
    }

    fn a_stash(commit_id: &str) -> core_domain::Stash {
        core_domain::Stash { index: 0, message: "x".to_string(), commit_id: commit_id.to_string() }
    }

    /// A repository where pushing a stash adds one.
    fn stashing_repo(base: FakeGitRepository) -> FakeGitRepository {
        FakeGitRepository { stashes_after_push: Some(Ok(vec![a_stash("new")])), ..base }
    }

    fn pops(repo: &FakeGitRepository) -> usize {
        repo.stash_pop_calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[test]
    fn stash_and_switch_names_the_stash_and_the_reason_when_it_cannot_be_popped_back() {
        let stuck = stash_and_switch(stashing_repo(FakeGitRepository {
            checkout_result: Err(DomainError::Unknown("boom".to_string())),
            stash_pop_result: Err(DomainError::Unknown("pop failed".to_string())),
            ..FakeGitRepository::ok()
        }));
        assert_eq!(
            stuck,
            Err(DomainError::Unknown(
                "Your changes are saved in the stash 'Switching to feature'.\nboom\npop failed".to_string()
            ))
        );
        assert_eq!(summary_of(stuck), "Your changes are saved in the stash 'Switching to feature'.");
    }

    #[test]
    fn stash_and_switch_names_the_stash_when_the_list_cannot_be_read_after_stashing() {
        let unsure = stash_and_switch(FakeGitRepository {
            stashes_after_push: Some(Err(DomainError::Unknown("no list".to_string()))),
            ..FakeGitRepository::ok()
        });
        assert_eq!(
            unsure,
            Err(DomainError::Unknown("Your changes may be in the stash 'Switching to feature'. no list".to_string()))
        );
        assert_eq!(summary_of(unsure), "Your changes may be in the stash 'Switching to feature'. no list");
    }

    #[test]
    fn stash_and_switch_leaves_the_changes_stashed_on_success() {
        let repo = Arc::new(stashing_repo(FakeGitRepository {
            stash_pop_result: Err(DomainError::Unknown("must not be called".to_string())),
            ..FakeGitRepository::ok()
        }));
        let done = iced::futures::executor::block_on(stash_and_checkout_in_background(repo.clone(), "feature".to_string()));
        assert_eq!(done, Ok(()));
        assert_eq!(pops(&repo), 0);
    }

    #[test]
    fn stash_and_switch_never_pops_a_stash_it_did_not_make() {
        // An older stash exists and the push made no new one: "No local changes to save".
        let repo = Arc::new(FakeGitRepository {
            stashes_result: Ok(vec![a_stash("older")]),
            checkout_result: Err(DomainError::Unknown("boom".to_string())),
            ..FakeGitRepository::ok()
        });
        let done = iced::futures::executor::block_on(stash_and_checkout_in_background(repo.clone(), "feature".to_string()));
        assert_eq!(done, Err(DomainError::Unknown("boom".to_string())), "a plain checkout, nothing popped");
        assert_eq!(pops(&repo), 0);
    }

    #[test]
    fn stash_and_switch_refuses_when_the_stash_list_cannot_be_read() {
        let refused = stash_and_switch(FakeGitRepository {
            stashes_result: Err(DomainError::Unknown("no list".to_string())),
            ..FakeGitRepository::ok()
        });
        assert_eq!(refused, Err(DomainError::Unknown("no list".to_string())));
    }

    #[test]
    fn stash_and_switch_leaves_the_stash_when_only_the_hook_failed() {
        let repo = Arc::new(stashing_repo(FakeGitRepository {
            checkout_result: Err(DomainError::SwitchedWithWarning("hook says no".to_string())),
            ..FakeGitRepository::ok()
        }));
        let done = iced::futures::executor::block_on(stash_and_checkout_in_background(repo.clone(), "feature".to_string()));
        assert_eq!(
            done,
            Err(DomainError::SwitchedWithWarning(
                "Your changes are in the stash 'Switching to feature'.\nhook says no".to_string()
            ))
        );
        assert_eq!(pops(&repo), 0, "they would land on the wrong branch");
    }

    #[test]
    fn stash_and_switch_says_so_when_the_stash_was_made_but_the_folder_not_cleared() {
        let half = stash_and_switch(stashing_repo(FakeGitRepository {
            stash_push_result: Err(DomainError::Unknown("unable to unlink".to_string())),
            ..FakeGitRepository::ok()
        }));
        assert_eq!(
            summary_of(half),
            "Your changes are saved in the stash 'Switching to feature', but not all of them could be cleared from the folder. Nothing was switched."
        );
    }

    #[test]
    fn stash_and_switch_stops_when_nothing_could_be_stashed() {
        let refused = stash_and_switch(FakeGitRepository {
            stash_push_result: Err(DomainError::Unknown("no stash".to_string())),
            ..FakeGitRepository::ok()
        });
        assert_eq!(refused, Err(DomainError::Unknown("no stash".to_string())));
    }

    #[test]
    fn background_fetch_returns_the_adapter_result() {
        let failing = FakeGitRepository {
            fetch_result: Err(DomainError::Unknown("no remote".to_string())),
            ..FakeGitRepository::ok()
        };
        let fine = Arc::new(FakeGitRepository::ok());
        let ok = iced::futures::executor::block_on(fetch_in_background(fine.clone(), true, None));
        let failed = iced::futures::executor::block_on(fetch_in_background(Arc::new(failing), false, None));
        assert_eq!(ok, Ok(true));
        assert_eq!(failed, Err(DomainError::Unknown("no remote".to_string())));
        assert_eq!(fine.fetch_prunes.lock().expect("unpoisoned").as_slice(), [true], "--prune reaches the port");
    }

    #[test]
    fn background_push_returns_the_adapter_result() {
        let failing = FakeGitRepository {
            push_result: Err(DomainError::Unknown("no upstream".to_string())),
            ..FakeGitRepository::ok()
        };
        let ok = iced::futures::executor::block_on(push_in_background(Arc::new(
            FakeGitRepository::ok(),
        )));
        let failed = iced::futures::executor::block_on(push_in_background(Arc::new(failing)));
        assert_eq!(ok, Ok(()));
        assert_eq!(failed, Err(DomainError::Unknown("no upstream".to_string())));
    }

    #[test]
    fn background_publish_and_force_push_return_the_adapter_result() {
        let refusing = FakeGitRepository {
            publish_result: Err(DomainError::Unknown("no such remote".to_string())),
            force_push_result: Err(DomainError::Unknown("! [rejected] main -> main (stale info)".to_string())),
            ..FakeGitRepository::ok()
        };
        let lease_only = FakeGitRepository {
            force_push_result: Ok(core_domain::ForceGuard::LeaseOnly),
            ..FakeGitRepository::ok()
        };
        let refusing = Arc::new(refusing);
        assert_eq!(
            iced::futures::executor::block_on(publish_in_background(Arc::new(FakeGitRepository::ok()), "origin".to_string())),
            Ok(())
        );
        assert_eq!(
            iced::futures::executor::block_on(publish_in_background(refusing.clone(), "origin".to_string())),
            Err(DomainError::Unknown("no such remote".to_string()))
        );
        assert_eq!(
            iced::futures::executor::block_on(force_push_in_background(Arc::new(lease_only), "origin/main".to_string())),
            Ok(core_domain::ForceGuard::LeaseOnly)
        );
        assert!(iced::futures::executor::block_on(force_push_in_background(refusing.clone(), "origin/main".to_string())).is_err());
        assert_eq!(
            refusing.force_push_upstreams.lock().expect("unpoisoned").as_slice(),
            ["origin/main".to_string()],
            "the upstream the dialog named reaches the port"
        );
    }

    #[test]
    fn background_pull_returns_the_adapter_result() {
        let failing = FakeGitRepository {
            pull_result: Err(DomainError::Unknown(
                "not possible to fast-forward".to_string(),
            )),
            ..FakeGitRepository::ok()
        };
        let fine = Arc::new(FakeGitRepository::ok());
        let ok = iced::futures::executor::block_on(pull_in_background(fine.clone(), core_domain::PullMode::Rebase));
        let failed = iced::futures::executor::block_on(pull_in_background(Arc::new(failing), core_domain::PullMode::FastForwardOnly));
        assert_eq!(ok, Ok(()));
        assert_eq!(fine.pull_modes.lock().expect("unpoisoned").as_slice(), [core_domain::PullMode::Rebase], "the mode reaches the port");
        assert_eq!(
            failed,
            Err(DomainError::Unknown(
                "not possible to fast-forward".to_string()
            ))
        );
    }

    #[test]
    fn background_open_returns_the_opener_result() {
        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let seen_in_opener = Arc::clone(&seen);
        let open: crate::RepositoryOpener = Arc::new(move |path| {
            *seen_in_opener.lock().expect("path lock") = path.to_string();
            Ok(Arc::new(FakeGitRepository::ok()) as SharedRepository)
        });
        let (path, result) = iced::futures::executor::block_on(open_repository_in_background(
            open,
            r"D:\repo".to_string(),
        ));
        assert_eq!(path, r"D:\repo");
        assert!(result.is_ok());
        assert_eq!(seen.lock().expect("path lock").as_str(), r"D:\repo");
    }

    #[test]
    fn an_interrupted_open_echoes_the_requested_path() {
        let open: crate::RepositoryOpener = Arc::new(|_| panic!("opener thread died"));
        let (path, result) = iced::futures::executor::block_on(open_repository_in_background(
            open,
            r"D:\repo".to_string(),
        ));
        assert_eq!(path, r"D:\repo");
        assert!(result.is_err());
    }

    #[test]
    fn background_edit_returns_the_adapter_result() {
        let declining = FakeGitRepository {
            commit_result: Err(DomainError::Unknown("hook declined".to_string())),
            ..FakeGitRepository::ok()
        };
        let ok = iced::futures::executor::block_on(edit_in_background(
            Arc::new(FakeGitRepository::ok()),
            WorktreeEdit::Commit("record the change".to_string()),
        ));
        let declined = iced::futures::executor::block_on(edit_in_background(
            Arc::new(declining),
            WorktreeEdit::Commit("record the change".to_string()),
        ));
        assert_eq!(ok, Ok(()));
        assert_eq!(
            declined,
            Err(DomainError::Unknown("hook declined".to_string()))
        );
    }

    #[test]
    fn background_undo_returns_the_message_or_the_refusal() {
        let undoing = FakeGitRepository {
            undo_commit_result: Ok("Fix\n\nWhy".to_string()),
            ..FakeGitRepository::ok()
        };
        let moved = DomainError::HeadMoved { expected: "abc".into(), actual: "def".into() };
        let refusing = FakeGitRepository {
            undo_commit_result: Err(moved.clone()),
            ..FakeGitRepository::ok()
        };
        let undone = iced::futures::executor::block_on(undo_commit_in_background(
            Arc::new(undoing),
            "abc".to_string(),
        ));
        let refused = iced::futures::executor::block_on(undo_commit_in_background(
            Arc::new(refusing),
            "abc".to_string(),
        ));
        assert_eq!(undone, Ok("Fix\n\nWhy".to_string()));
        assert_eq!(refused, Err(moved.clone()));
        assert_eq!(error_message(&moved), crate::git_error::HEAD_MOVED);
    }

    #[test]
    fn background_worktree_jobs_return_the_adapter_result() {
        let linked = Worktree {
            path: r"D:\repo-wt".to_string(),
            branch: "topic".to_string(),
            is_main: false,
            locked: None,
        };
        let repo = FakeGitRepository {
            worktrees_result: Ok(vec![linked.clone()]),
            add_worktree_result: Err(DomainError::Unknown("path exists".to_string())),
            ..FakeGitRepository::ok()
        };
        let shared: SharedRepository = Arc::new(repo);

        let listed =
            iced::futures::executor::block_on(worktrees_in_background(Arc::clone(&shared)));
        let added = iced::futures::executor::block_on(add_worktree_in_background(
            {
                let shared = Arc::clone(&shared);
                Arc::new(move |_| Ok(Arc::clone(&shared)))
            },
            r"D:\repo".to_string(),
            NewWorktree::new_branch(r"D:\repo-wt", "topic", None),
        ));
        let removed = iced::futures::executor::block_on(remove_worktree_in_background(
            shared,
            r"D:\repo-wt".to_string(),
            crate::worktree_removal::RemovalRequest::RemoveUnseen,
        ));

        assert_eq!(listed, Ok(vec![linked]));
        assert_eq!(added, Err(DomainError::Unknown("path exists".to_string())));
        assert_eq!(removed, Ok(crate::worktree_removal::RemovalOutcome::Removed));
    }

    #[test]
    fn a_worktree_probe_reads_status_through_an_adapter_for_its_own_path() {
        use std::sync::Mutex;
        let asked: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        let open: crate::WorktreeOpener = Arc::new(move |path: &str| {
            seen.lock().unwrap().push(path.to_string());
            let mut repo = FakeGitRepository::ok();
            if let Ok(status) = repo.status_result.as_mut() {
                status.unstaged_files = vec!["notes.md".to_string()];
            }
            Ok(Arc::new(repo) as SharedRepository)
        });

        let (path, generation, result) = iced::futures::executor::block_on(
            probe_worktree_in_background(open, r"D:\wt\Knowl-analy-3bd5e".to_string(), 7, ReadKind::Foreground),
        );

        assert_eq!(asked.lock().unwrap().as_slice(), [r"D:\wt\Knowl-analy-3bd5e".to_string()]);
        assert_eq!(path, r"D:\wt\Knowl-analy-3bd5e");
        assert_eq!(generation, 7);
        assert_eq!(result.unwrap().unstaged_files, vec!["notes.md".to_string()]);
    }

    #[test]
    fn a_worktree_probe_for_a_removed_folder_reports_the_error() {
        let open: crate::WorktreeOpener =
            Arc::new(|_: &str| Err(DomainError::RepositoryNotFound));

        let (_, _, result) = iced::futures::executor::block_on(probe_worktree_in_background(
            open,
            "/gone".to_string(),
            1,
            ReadKind::Background,
        ));

        assert_eq!(result, Err(DomainError::RepositoryNotFound));
    }
}

#[cfg(test)]
mod read_gate_tests {
    use super::{ReadGate, ReadKind, BACKGROUND_SLOTS, READ_SLOTS};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    /// A gate of its own, so no other test's reads count against it.
    fn private_gate() -> &'static ReadGate {
        Box::leak(Box::new(ReadGate::new()))
    }

    /// Run `readers` reads of `kind` through `gate` at once; return the most that ran together.
    fn most_at_once(gate: &'static ReadGate, readers: usize, kind: ReadKind) -> usize {
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..readers)
            .map(|_| {
                let (running, most) = (Arc::clone(&running), Arc::clone(&most));
                std::thread::spawn(move || {
                    let _slot = gate.enter(kind);
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    running.fetch_sub(1, Ordering::SeqCst);
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("reader");
        }
        most.load(Ordering::SeqCst)
    }

    #[test]
    fn no_more_reads_run_at_once_than_there_are_slots() {
        let most = most_at_once(private_gate(), 24, ReadKind::Foreground);
        assert!((1..=READ_SLOTS).contains(&most), "{most} ran together");
    }

    #[test]
    fn background_reads_never_take_the_slot_kept_for_the_foreground() {
        let most = most_at_once(private_gate(), 24, ReadKind::Background);
        assert!((1..=BACKGROUND_SLOTS).contains(&most), "{most} background reads ran together");
    }

    #[test]
    fn a_foreground_read_starts_while_background_reads_hold_and_queue() {
        let gate = private_gate();
        // Background reads fill every slot they may take, and more queue behind them.
        let (release, released) = mpsc::channel::<()>();
        let released = Arc::new(std::sync::Mutex::new(released));
        let (entered, holding) = mpsc::channel();
        let background: Vec<_> = (0..BACKGROUND_SLOTS + 8)
            .map(|_| {
                let (released, entered) = (Arc::clone(&released), entered.clone());
                std::thread::spawn(move || {
                    let _slot = gate.enter(ReadKind::Background);
                    let _ = entered.send(());
                    let _ = released.lock().expect("release").recv();
                })
            })
            .collect();
        for _ in 0..BACKGROUND_SLOTS {
            holding.recv_timeout(Duration::from_secs(5)).expect("a background read holds");
        }

        // The foreground read does not wait for any of them to finish.
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let _slot = gate.enter(ReadKind::Foreground);
            let _ = done.send(());
        });
        finished
            .recv_timeout(Duration::from_secs(5))
            .expect("the foreground read started while background reads held their slots");

        for _ in &background {
            let _ = release.send(());
        }
        for thread in background {
            thread.join().expect("background reader");
        }
    }

    #[test]
    fn a_waiting_foreground_read_goes_before_queued_background_reads() {
        let gate = private_gate();
        // Foreground reads take every slot.
        let mut held: Vec<_> = (0..READ_SLOTS).map(|_| gate.enter(ReadKind::Foreground)).collect();
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let spawn = |kind: ReadKind| {
            let order = Arc::clone(&order);
            std::thread::spawn(move || {
                // Recorded while the slot is held, so the order is the order of entry.
                let _slot = gate.enter(kind);
                order.lock().expect("order").push(kind);
            })
        };
        // The probe queues first, then a foreground read behind it.
        let background = spawn(ReadKind::Background);
        std::thread::sleep(Duration::from_millis(20));
        let foreground = spawn(ReadKind::Foreground);
        while gate.lock().foreground_waiting == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }

        // One slot frees: the foreground read takes it although the probe came first. The
        // probe gets in only once the foreground read is done.
        drop(held.pop());
        foreground.join().expect("foreground");
        background.join().expect("background");
        drop(held);
        assert_eq!(*order.lock().expect("order"), vec![ReadKind::Foreground, ReadKind::Background]);
    }
}
