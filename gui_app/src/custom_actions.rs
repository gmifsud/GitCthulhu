//! Custom actions on the dock: the commands the user saved, the dialog that lists them, and
//! the one that is running. Design: `docs/superpowers/specs/2026-12-26-custom-actions-design.md`.
//!
//! The dialog has its own small state on `GitApp` rather than going through the shared dialog
//! pipeline in `ref_admin`: that pipeline runs one blocking call and then closes, and an action
//! here has to stream its output, be stopped, and go on running with the dialog closed.

use std::collections::VecDeque;
use std::time::Instant;

use crate::activity::{duration_label, Action, Lane};
use crate::app::{GitApp, Message};
use crate::jobs::{shell_stream_with_environment, stop_shell, ShellEvent};
use crate::selection::Selection;
use crate::session::SessionKey;
use core_domain::{
    action_name_fault, action_placeholder_without_value, action_run, ActionRun, ActionShell, ActionValues, ActivityOutcome, CustomAction,
};
use iced::Task;

/// The title of a run in Activity.
pub(crate) const RUN_TITLE: &str = "Custom action";
/// The title, in Activity, of an action taken off the list. Its entry carries the command.
pub(crate) const REMOVED_TITLE: &str = "Remove custom action";
/// The id of the name field, so it can be given the keyboard when the form opens.
pub(crate) const NAME_FIELD_ID: &str = "custom-action-name";
/// How much of what an action prints is kept, in bytes: the last part. The activity log is
/// compacted by size, so this is counted in bytes and not in lines.
pub(crate) const OUTPUT_CAP: usize = 8 * 1024;
/// The first line of kept output when earlier lines were dropped.
pub(crate) const CUT_MARK: &str = "(earlier output is not kept)";
/// What the kept lines may add up to, leaving room for [`CUT_MARK`] and its line end.
const LINES_CAP: usize = OUTPUT_CAP - CUT_MARK.len() - 1;
const ALREADY_RUNNING: &str = "Another action is still running. Stop it, or wait for it to end.";
const NO_WORKTREE: &str = "Open a repository before running an action.";
const NO_COMMAND: &str = "Give the action a command to run.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CustomMessage {
    /// The dock button: show the list.
    Open,
    /// Close the dialog. An action that is running goes on.
    Close,
    /// From a form or a question back to the list; from the list, close.
    Back,
    Add,
    /// Change the action at this place in the list.
    Edit(usize),
    NameTyped(String),
    CommandTyped(String),
    /// Keep what the form holds.
    Save,
    /// Ask before taking this action off the list.
    AskRemove(usize),
    /// The answer to that question was yes.
    Remove,
    Run(usize),
    /// The command was shown and agreed to.
    RunConfirmed,
    Stop,
    /// Something the running action reported. The number says which run, so that a late line
    /// from an earlier one is dropped.
    Shell(u64, ShellEvent),
}

/// What the dialog is showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Page {
    List,
    /// Adding (`editing` is `None`) or changing the action at that place.
    Form { editing: Option<usize>, name: String, command: String },
    /// "Remove this action?" for the action at this place.
    Remove(usize),
    /// The command with its values written in, to be agreed to before it runs.
    ConfirmRun(usize),
}

/// The action that is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Running {
    pub(crate) name: String,
    /// The tab it runs in, to reload when it ends.
    key: SessionKey,
    /// Known once the shell has started; Stop needs it.
    pid: Option<u32>,
    /// Stop was pressed, so however it ends it is recorded as stopped.
    stopped: bool,
    began: Instant,
}

/// One printed line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputLine {
    /// It came on standard error.
    pub(crate) error: bool,
    pub(crate) text: String,
}

/// The last part of what an action printed, never more than [`OUTPUT_CAP`] bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Output {
    lines: VecDeque<OutputLine>,
    /// The bytes of `lines`, each with its line end.
    bytes: usize,
    /// Earlier lines were dropped to stay within the cap.
    cut: bool,
}

impl Output {
    pub(crate) fn push(&mut self, error: bool, line: &str) {
        let mut text = crate::terminal::strip_ansi(line);
        // One enormous line (a minified file, a progress bar) keeps only its end.
        if text.len() >= LINES_CAP {
            let mut from = text.len() - (LINES_CAP - 1);
            while !text.is_char_boundary(from) {
                from += 1;
            }
            text = text[from..].to_string();
            self.cut = true;
        }
        self.bytes += text.len() + 1;
        self.lines.push_back(OutputLine { error, text });
        while self.bytes > LINES_CAP {
            let Some(dropped) = self.lines.pop_front() else {
                break;
            };
            self.bytes -= dropped.text.len() + 1;
            self.cut = true;
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub(crate) fn was_cut(&self) -> bool {
        self.cut
    }

    pub(crate) fn lines(&self) -> impl Iterator<Item = &OutputLine> {
        self.lines.iter()
    }

    /// The kept lines as one text, for the activity log.
    pub(crate) fn text(&self) -> String {
        let mut text = String::with_capacity(self.bytes + CUT_MARK.len() + 1);
        if self.cut {
            text.push_str(CUT_MARK);
            text.push('\n');
        }
        for line in &self.lines {
            text.push_str(&line.text);
            text.push('\n');
        }
        text
    }
}

/// The custom actions dialog and the action that is running. The actions themselves are in
/// the settings (`AppSettings::custom_actions`), so they are the user's in every repository.
#[derive(Debug, Default)]
pub(crate) struct CustomActions {
    /// `None` while the dialog is closed.
    pub(crate) page: Option<Page>,
    pub(crate) running: Option<Running>,
    /// What the running action, or the last one, printed.
    pub(crate) output: Output,
    /// Whose output that is, and how it ended once it has: "Build: finished in 1.2 s".
    pub(crate) last: Option<String>,
    /// Why the last press did nothing. Cleared by the next one.
    pub(crate) fault: Option<String>,
    /// Counts the runs, so each run's reports can be told from an earlier one's.
    run: u64,
}

impl CustomActions {
    pub(crate) fn is_open(&self) -> bool {
        self.page.is_some()
    }

    /// Whether the action called `name` is the one running.
    pub(crate) fn is_running(&self, name: &str) -> bool {
        self.running.as_ref().is_some_and(|running| running.name == name)
    }
}

/// Why the form cannot be saved as it stands. `others` are the names of the other actions.
pub(crate) fn form_fault(name: &str, command: &str, others: &[&str]) -> Option<String> {
    action_name_fault(name, others).or_else(|| command.trim().is_empty().then(|| NO_COMMAND.to_string()))
}

/// How a run ended, for Activity. Stop wins over whatever exit code the killed shell gave.
pub(crate) fn outcome_of(stopped: bool, code: Option<i32>) -> ActivityOutcome {
    match (stopped, code) {
        (true, _) => ActivityOutcome::Stopped,
        (false, Some(0)) => ActivityOutcome::Succeeded,
        (false, Some(code)) => ActivityOutcome::Failed(format!("exit code {code}")),
        (false, None) => ActivityOutcome::Failed("ended without an exit code".to_string()),
    }
}

/// "Build: finished in 1.2 s", for the line over the output.
fn ended_words(name: &str, outcome: &ActivityOutcome, took_ms: u64) -> String {
    let took = duration_label(took_ms);
    match outcome {
        ActivityOutcome::Succeeded => format!("{name}: finished in {took}"),
        ActivityOutcome::Failed(why) => format!("{name}: failed after {took} ({why})"),
        ActivityOutcome::Stopped => format!("{name}: stopped after {took}"),
    }
}

impl GitApp {
    /// What the placeholders stand for in the tab on screen, and that tab.
    pub(crate) fn custom_action_values(&self) -> Option<(SessionKey, ActionValues)> {
        let session = self.active_session()?;
        // The branch's own name, and nothing at all when none is checked out: the words the
        // header shows for a detached HEAD are not a branch to hand to a command.
        let branch = session.state.branches.iter().find(|branch| branch.is_head && !branch.is_remote);
        let commit = match &session.selection {
            Some(Selection::Commit { id }) => id.clone(),
            _ => String::new(),
        };
        let values = ActionValues {
            repo: session.path.clone(),
            branch: branch.map(|branch| branch.name.clone()).unwrap_or_default(),
            commit,
        };
        Some((session.key(), values))
    }

    /// What running the action at `index` would start, or why it cannot run now.
    pub(crate) fn custom_action_run(&self, index: usize) -> Result<(SessionKey, ActionRun), String> {
        let action = self.settings.custom_actions.get(index).ok_or_else(|| "That action is no longer on the list.".to_string())?;
        let (key, values) = self.custom_action_values().ok_or_else(|| NO_WORKTREE.to_string())?;
        if let Some(placeholder) = action_placeholder_without_value(&action.command, &values) {
            return Err(format!("This action uses {}, and there is no {}.", placeholder.token(), placeholder.stands_for()));
        }
        Ok((key, action_run(&action.command, &values, ActionShell::here())))
    }

    pub(crate) fn on_custom_message(&mut self, message: CustomMessage) -> Task<Message> {
        // What a press was refused for is said once.
        if !matches!(message, CustomMessage::Shell(..)) {
            self.custom_actions.fault = None;
        }
        match message {
            CustomMessage::Open => {
                if !self.modal_open() && self.active_session().is_some() {
                    self.custom_actions.page = Some(Page::List);
                }
                Task::none()
            }
            CustomMessage::Close => {
                self.custom_actions.page = None;
                Task::none()
            }
            CustomMessage::Back => {
                self.custom_actions.page = match self.custom_actions.page {
                    Some(Page::List) | None => None,
                    Some(_) => Some(Page::List),
                };
                Task::none()
            }
            CustomMessage::Add => self.open_custom_form(None),
            CustomMessage::Edit(index) => self.open_custom_form(Some(index)),
            CustomMessage::NameTyped(typed) => {
                if let Some(Page::Form { name, .. }) = &mut self.custom_actions.page {
                    *name = typed;
                }
                Task::none()
            }
            CustomMessage::CommandTyped(typed) => {
                if let Some(Page::Form { command, .. }) = &mut self.custom_actions.page {
                    *command = typed;
                }
                Task::none()
            }
            CustomMessage::Save => self.save_custom_form(),
            CustomMessage::AskRemove(index) => {
                let Some(action) = self.settings.custom_actions.get(index) else {
                    return Task::none();
                };
                if self.custom_actions.is_running(&action.name) {
                    self.custom_actions.fault = Some(format!("{} is running. Stop it before removing it.", action.name));
                } else if self.custom_actions.is_open() {
                    self.custom_actions.page = Some(Page::Remove(index));
                }
                Task::none()
            }
            CustomMessage::Remove => self.remove_custom_action(),
            CustomMessage::Run(index) => {
                if self.custom_actions.running.is_some() {
                    self.custom_actions.fault = Some(ALREADY_RUNNING.to_string());
                    return Task::none();
                }
                let asks = match self.settings.custom_actions.get(index) {
                    Some(action) => action.needs_confirmation(),
                    None => return Task::none(),
                };
                // Refused here as well, so the question is not asked about a run that cannot start.
                if let Err(fault) = self.custom_action_run(index) {
                    self.custom_actions.fault = Some(fault);
                    return Task::none();
                }
                if asks {
                    self.custom_actions.page = Some(Page::ConfirmRun(index));
                    return Task::none();
                }
                self.start_custom_action(index)
            }
            CustomMessage::RunConfirmed => {
                let Some(Page::ConfirmRun(index)) = self.custom_actions.page else {
                    return Task::none();
                };
                self.custom_actions.page = Some(Page::List);
                let Some(action) = self.settings.custom_actions.get_mut(index) else {
                    return Task::none();
                };
                // Remember what was agreed to, so the next run of the same command starts at once.
                action.accepted = action.command.clone();
                let saved = self.persist_settings(self.settings.clone());
                Task::batch([saved, self.start_custom_action(index)])
            }
            CustomMessage::Stop => {
                if let Some(running) = &mut self.custom_actions.running {
                    running.stopped = true;
                    // Before the shell has said its process id there is nothing to end yet;
                    // `Started` ends it as soon as it arrives.
                    if let Some(pid) = running.pid {
                        stop_shell(pid);
                    }
                }
                Task::none()
            }
            CustomMessage::Shell(run, event) => self.custom_action_event(run, event),
        }
    }

    fn open_custom_form(&mut self, editing: Option<usize>) -> Task<Message> {
        if !self.custom_actions.is_open() {
            return Task::none();
        }
        let (name, command) = match editing {
            Some(index) => {
                let Some(action) = self.settings.custom_actions.get(index) else {
                    return Task::none();
                };
                if self.custom_actions.is_running(&action.name) {
                    self.custom_actions.fault = Some(format!("{} is running. Stop it before changing it.", action.name));
                    return Task::none();
                }
                (action.name.clone(), action.command.clone())
            }
            None => (String::new(), String::new()),
        };
        self.custom_actions.page = Some(Page::Form { editing, name, command });
        iced::widget::text_input::focus(NAME_FIELD_ID)
    }

    /// Why the open form cannot be saved, for the dialog to say and to grey Save.
    pub(crate) fn custom_form_fault(&self) -> Option<String> {
        let Some(Page::Form { editing, name, command }) = &self.custom_actions.page else {
            return None;
        };
        let others: Vec<&str> = self
            .settings
            .custom_actions
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != *editing)
            .map(|(_, action)| action.name.as_str())
            .collect();
        form_fault(name, command, &others)
    }

    fn save_custom_form(&mut self) -> Task<Message> {
        if self.custom_form_fault().is_some() {
            return Task::none();
        }
        let Some(Page::Form { editing, name, command }) = self.custom_actions.page.take() else {
            return Task::none();
        };
        self.custom_actions.page = Some(Page::List);
        let (name, command) = (name.trim().to_string(), command.trim().to_string());
        match editing.and_then(|index| self.settings.custom_actions.get_mut(index)) {
            // `accepted` stays as it was: a changed command no longer matches it, so the next
            // run asks again, and a changed name alone asks nothing.
            Some(action) => {
                action.name = name;
                action.command = command;
            }
            None => self.settings.custom_actions.push(CustomAction { name, command, accepted: String::new() }),
        }
        self.persist_settings(self.settings.clone())
    }

    fn remove_custom_action(&mut self) -> Task<Message> {
        let Some(Page::Remove(index)) = self.custom_actions.page else {
            return Task::none();
        };
        self.custom_actions.page = Some(Page::List);
        if index >= self.settings.custom_actions.len() {
            return Task::none();
        }
        let removed = self.settings.custom_actions.remove(index);
        let saved = self.persist_settings(self.settings.clone());
        // The command goes into Activity as it was typed, so it can be typed in again.
        let Some(worktree) = self.active_session().map(|session| session.path.clone()) else {
            return saved;
        };
        self.begin_activity_in(&worktree, Lane::CustomActionRemoved, Action::new(REMOVED_TITLE, removed.name, removed.command));
        let logged = self.finish_activity(&Lane::CustomActionRemoved, ActivityOutcome::Succeeded);
        Task::batch([saved, logged])
    }

    fn start_custom_action(&mut self, index: usize) -> Task<Message> {
        // One at a time. Checked here too because `ActivityLog::begin` would close a running
        // entry in the same lane as stopped.
        if self.custom_actions.running.is_some() {
            self.custom_actions.fault = Some(ALREADY_RUNNING.to_string());
            return Task::none();
        }
        let (key, run) = match self.custom_action_run(index) {
            Ok(found) => found,
            Err(fault) => {
                self.custom_actions.fault = Some(fault);
                return Task::none();
            }
        };
        let Some(name) = self.settings.custom_actions.get(index).map(|action| action.name.clone()) else {
            return Task::none();
        };
        self.begin_activity_in(&key.path, Lane::CustomAction, Action::new(RUN_TITLE, name.clone(), run.shown));
        self.custom_actions.run = self.custom_actions.run.wrapping_add(1);
        self.custom_actions.output = Output::default();
        self.custom_actions.last = Some(format!("{name}: running…"));
        let cwd = key.path.clone();
        self.custom_actions.running = Some(Running { name, key, pid: None, stopped: false, began: Instant::now() });
        let number = self.custom_actions.run;
        // The shell is started when the window's runtime runs this task, not while it is being
        // made, so a test that only looks at the state starts no process.
        Task::done(()).then(move |()| {
            Task::run(shell_stream_with_environment(cwd.clone(), run.script.clone(), run.environment.clone()), move |event| {
                Message::Custom(CustomMessage::Shell(number, event))
            })
        })
    }

    fn custom_action_event(&mut self, run: u64, event: ShellEvent) -> Task<Message> {
        if run != self.custom_actions.run {
            return Task::none();
        }
        let Some(running) = &mut self.custom_actions.running else {
            return Task::none();
        };
        match event {
            ShellEvent::Started(pid) => {
                running.pid = Some(pid);
                if running.stopped {
                    stop_shell(pid);
                }
                Task::none()
            }
            ShellEvent::Line { error, text } => {
                self.custom_actions.output.push(error, &text);
                Task::none()
            }
            ShellEvent::Finished { code, .. } => {
                let outcome = outcome_of(running.stopped, code);
                let took = u64::try_from(running.began.elapsed().as_millis()).unwrap_or(u64::MAX);
                self.custom_actions.last = Some(ended_words(&running.name, &outcome, took));
                let key = running.key.clone();
                self.custom_actions.running = None;
                let output = self.custom_actions.output.text();
                self.activity.restate_running(&Lane::CustomAction, |record| record.output = output);
                let saved = self.finish_activity(&Lane::CustomAction, outcome);
                // The command may have changed the repository, so the tab it ran in is read again.
                Task::batch([saved, self.update(Message::RefreshSession(key))])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{AppSettings, Branch};
    use std::sync::{Arc, Mutex};
    use test_support::FakeGitRepository;

    const HOSTILE_BRANCH: &str = "feature/x\";rm${IFS}-rf${IFS}~;$(reboot)'";
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// A window on the fake repository with these actions, and every settings save recorded.
    fn app_with(actions: Vec<CustomAction>) -> (GitApp, Arc<Mutex<Vec<AppSettings>>>) {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let saves: Arc<Mutex<Vec<AppSettings>>> = Arc::default();
        let record = Arc::clone(&saves);
        app.save_settings = Arc::new(move |settings: AppSettings| record.lock().expect("unpoisoned").push(settings));
        app.settings.custom_actions = actions;
        let session = app.active_session_mut().expect("a tab");
        session.state.branches =
            vec![Branch { name: HOSTILE_BRANCH.into(), is_remote: false, is_head: true, tip: COMMIT.into(), ahead: 0, behind: 0 }];
        session.selection = Some(Selection::Commit { id: COMMIT.into() });
        let _ = app.update(Message::Custom(CustomMessage::Open));
        assert_eq!(app.custom_actions.page, Some(Page::List));
        (app, saves)
    }

    /// The actions of the `count`th save, waited for: saving happens on a background thread.
    fn saved(saves: &Arc<Mutex<Vec<AppSettings>>>, count: usize) -> Vec<CustomAction> {
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while saves.lock().expect("unpoisoned").len() < count && Instant::now() < deadline {
            std::thread::yield_now();
        }
        let saves = saves.lock().expect("unpoisoned");
        assert_eq!(saves.len(), count, "settings were saved {count} times");
        saves[count - 1].custom_actions.clone()
    }

    fn action(name: &str, command: &str, accepted: &str) -> CustomAction {
        CustomAction { name: name.into(), command: command.into(), accepted: accepted.into() }
    }

    fn send(app: &mut GitApp, message: CustomMessage) {
        let _ = app.update(Message::Custom(message));
    }

    fn type_form(app: &mut GitApp, name: &str, command: &str) {
        send(app, CustomMessage::NameTyped(name.into()));
        send(app, CustomMessage::CommandTyped(command.into()));
    }

    fn records(app: &GitApp) -> Vec<core_domain::ActivityRecord> {
        let repository = app.repository_root().expect("open");
        app.activity.for_repository(&repository).into_iter().map(|entry| entry.record.clone()).collect()
    }

    fn running_entries(app: &GitApp) -> usize {
        let repository = app.repository_root().expect("open");
        app.activity.for_repository(&repository).into_iter().filter(|entry| entry.is_running()).count()
    }

    #[test]
    fn custom_actions_are_added_and_edited_and_each_change_is_saved() {
        let (mut app, saves) = app_with(vec![]);
        send(&mut app, CustomMessage::Add);
        assert_eq!(app.custom_form_fault().as_deref(), Some("Give the action a name."));
        type_form(&mut app, " Build ", "");
        assert_eq!(app.custom_form_fault().as_deref(), Some(NO_COMMAND));
        send(&mut app, CustomMessage::Save);
        assert!(matches!(app.custom_actions.page, Some(Page::Form { .. })), "a form with a fault stays open");
        assert!(app.settings.custom_actions.is_empty());

        type_form(&mut app, " Build ", " cargo build ");
        send(&mut app, CustomMessage::Save);
        assert_eq!(app.custom_actions.page, Some(Page::List));
        assert_eq!(saved(&saves, 1), vec![action("Build", "cargo build", "")], "trimmed, and never agreed to");

        send(&mut app, CustomMessage::Add);
        type_form(&mut app, "build", "echo hi");
        assert_eq!(app.custom_form_fault().as_deref(), Some("Another action is already called build."));
        send(&mut app, CustomMessage::Back);
        assert_eq!(app.custom_actions.page, Some(Page::List), "Back leaves the form");
        assert_eq!(app.settings.custom_actions.len(), 1, "and keeps nothing of it");

        app.settings.custom_actions[0].accepted = "cargo build".into();
        send(&mut app, CustomMessage::Edit(0));
        assert_eq!(app.custom_actions.page, Some(Page::Form { editing: Some(0), name: "Build".into(), command: "cargo build".into() }));
        assert_eq!(app.custom_form_fault(), None, "its own name is not another's");
        type_form(&mut app, "Build all", "cargo build --workspace");
        send(&mut app, CustomMessage::Save);
        assert_eq!(saved(&saves, 2), vec![action("Build all", "cargo build --workspace", "cargo build")]);
        assert!(app.settings.custom_actions[0].needs_confirmation(), "the command changed, so it is asked about again");
    }

    #[test]
    fn removing_a_custom_action_asks_once_saves_and_leaves_its_command_in_activity() {
        let (mut app, saves) = app_with(vec![action("Build", "cargo build", "cargo build"), action("Push it", "git push origin {branch}", "")]);
        send(&mut app, CustomMessage::AskRemove(1));
        assert_eq!(app.custom_actions.page, Some(Page::Remove(1)));
        assert_eq!(app.settings.custom_actions.len(), 2, "asking removes nothing");
        send(&mut app, CustomMessage::Back);
        assert_eq!(app.settings.custom_actions.len(), 2, "nor does saying no");
        assert!(records(&app).is_empty());

        send(&mut app, CustomMessage::AskRemove(1));
        send(&mut app, CustomMessage::Remove);
        assert_eq!(app.custom_actions.page, Some(Page::List));
        assert_eq!(saved(&saves, 1), vec![action("Build", "cargo build", "cargo build")]);
        let log = records(&app);
        assert_eq!(log.len(), 1);
        assert_eq!(
            (log[0].title.as_str(), log[0].detail.as_str(), log[0].command.as_str()),
            (REMOVED_TITLE, "Push it", "git push origin {branch}"),
            "the command as it was typed, to type in again"
        );
        assert_eq!(log[0].outcome, ActivityOutcome::Succeeded);
        assert_eq!(running_entries(&app), 0, "it is a finished entry");
    }

    #[test]
    fn the_first_run_of_a_custom_action_shows_the_command_and_later_runs_start_at_once() {
        let (mut app, saves) = app_with(vec![action("Push it", "git push origin {branch}", "")]);
        send(&mut app, CustomMessage::Run(0));
        assert_eq!(app.custom_actions.page, Some(Page::ConfirmRun(0)), "never run: it asks");
        assert!(app.custom_actions.running.is_none());
        assert!(records(&app).is_empty(), "nothing has started");
        let (_, run) = app.custom_action_run(0).expect("it can run");
        assert_eq!(run.shown, format!("git push origin {HOSTILE_BRANCH}"), "what the question shows");

        send(&mut app, CustomMessage::Back);
        assert!(app.custom_actions.running.is_none(), "saying no runs nothing");
        assert!(app.settings.custom_actions[0].needs_confirmation(), "and it asks again next time");

        send(&mut app, CustomMessage::Run(0));
        send(&mut app, CustomMessage::RunConfirmed);
        assert_eq!(saved(&saves, 1), vec![action("Push it", "git push origin {branch}", "git push origin {branch}")]);
        assert!(app.custom_actions.is_running("Push it"));
        assert_eq!(app.custom_actions.page, Some(Page::List), "the list is back, with Stop on the row");
        assert_eq!(running_entries(&app), 1);
        send(&mut app, CustomMessage::Shell(1, ShellEvent::Finished { cwd: None, code: Some(0) }));
        assert!(app.custom_actions.running.is_none());

        send(&mut app, CustomMessage::Run(0));
        assert!(app.custom_actions.is_running("Push it"), "agreed to before: it starts at once");
        assert_eq!(app.custom_actions.page, Some(Page::List));
        send(&mut app, CustomMessage::Shell(2, ShellEvent::Finished { cwd: None, code: Some(0) }));

        // Changed in the dialog, or in the settings file by another program: either way it differs.
        app.settings.custom_actions[0].command = "git push --force origin {branch}".into();
        send(&mut app, CustomMessage::Run(0));
        assert_eq!(app.custom_actions.page, Some(Page::ConfirmRun(0)), "a changed command asks again");
        assert!(app.custom_actions.running.is_none());
    }

    #[test]
    fn a_custom_action_is_given_a_hostile_branch_name_in_the_environment_only() {
        // The fake repository's tab has no folder, so `{repo}` is left out of the command here.
        let (app, _) = app_with(vec![action("Push it", "git push origin {branch} # {commit}", "")]);
        let (key, run) = app.custom_action_run(0).expect("it can run");
        assert!(!run.script.contains(HOSTILE_BRANCH) && !run.script.contains("reboot"), "{}", run.script);
        assert!(run.environment.contains(&("GITCTHULHU_BRANCH".to_string(), HOSTILE_BRANCH.to_string())));
        assert!(run.environment.contains(&("GITCTHULHU_COMMIT".to_string(), COMMIT.to_string())));
        assert!(run.environment.contains(&("GITCTHULHU_REPO".to_string(), key.path.clone())));
        assert_eq!(run.shown, format!("git push origin {HOSTILE_BRANCH} # {COMMIT}"));
    }

    #[test]
    fn a_custom_action_that_names_a_commit_does_not_run_with_none_selected() {
        let (mut app, _) = app_with(vec![action("Show", "git show {commit}", "git show {commit}"), action("On", "echo {branch}", "echo {branch}")]);
        app.active_session_mut().expect("a tab").selection = None;
        send(&mut app, CustomMessage::Run(0));
        assert_eq!(app.custom_actions.fault.as_deref(), Some("This action uses {commit}, and there is no commit selected."));
        assert!(app.custom_actions.running.is_none());
        assert!(records(&app).is_empty());

        app.active_session_mut().expect("a tab").state.branches.clear();
        send(&mut app, CustomMessage::Run(1));
        assert_eq!(app.custom_actions.fault.as_deref(), Some("This action uses {branch}, and there is no branch checked out."));
        send(&mut app, CustomMessage::Back);
        assert_eq!(app.custom_actions.fault, None, "said once");
    }

    #[test]
    fn only_one_custom_action_runs_at_a_time_and_the_running_entry_is_not_closed_by_a_second_press() {
        let (mut app, _) = app_with(vec![action("Build", "cargo build", "cargo build"), action("Test", "cargo test", "cargo test")]);
        send(&mut app, CustomMessage::Run(0));
        assert!(app.custom_actions.is_running("Build"));
        send(&mut app, CustomMessage::Run(1));
        assert_eq!(app.custom_actions.fault.as_deref(), Some(ALREADY_RUNNING));
        assert!(app.custom_actions.is_running("Build") && !app.custom_actions.is_running("Test"));
        let log = records(&app);
        assert_eq!(log.len(), 1, "no second entry");
        assert_eq!(running_entries(&app), 1, "and the first is still running, not closed as stopped");

        // The running one cannot be changed or removed under itself; another can be removed.
        send(&mut app, CustomMessage::Edit(0));
        assert_eq!(app.custom_actions.page, Some(Page::List));
        send(&mut app, CustomMessage::AskRemove(0));
        assert_eq!(app.custom_actions.page, Some(Page::List));
        send(&mut app, CustomMessage::AskRemove(1));
        send(&mut app, CustomMessage::Remove);
        assert_eq!(running_entries(&app), 1, "recording the removal leaves the run running");

        // The dialog can be closed while it runs, and opened again.
        send(&mut app, CustomMessage::Close);
        assert!(!app.custom_actions.is_open() && app.custom_actions.is_running("Build"));
        send(&mut app, CustomMessage::Shell(1, ShellEvent::Line { error: false, text: "Compiling".into() }));
        send(&mut app, CustomMessage::Open);
        assert_eq!(app.custom_actions.output.text(), "Compiling\n");
    }

    #[test]
    fn a_custom_action_run_is_recorded_with_its_command_its_end_and_its_output() {
        let (mut app, _) = app_with(vec![action("Say", "echo {branch}", "echo {branch}")]);
        send(&mut app, CustomMessage::Run(0));
        let log = records(&app);
        assert_eq!(
            (log[0].title.as_str(), log[0].detail.as_str(), log[0].command.as_str()),
            (RUN_TITLE, "Say", format!("echo {HOSTILE_BRANCH}").as_str()),
            "the command with its values written in"
        );
        send(&mut app, CustomMessage::Shell(1, ShellEvent::Started(0)));
        send(&mut app, CustomMessage::Shell(1, ShellEvent::Line { error: false, text: "\u{1b}[32mgreen\u{1b}[0m".into() }));
        send(&mut app, CustomMessage::Shell(1, ShellEvent::Line { error: true, text: "warning: x".into() }));
        send(&mut app, CustomMessage::Shell(7, ShellEvent::Line { error: false, text: "from another run".into() }));
        assert_eq!(app.custom_actions.last.as_deref(), Some("Say: running…"));
        send(&mut app, CustomMessage::Shell(1, ShellEvent::Finished { cwd: None, code: Some(3) }));

        let log = records(&app);
        assert_eq!(log[0].outcome, ActivityOutcome::Failed("exit code 3".into()));
        assert_eq!(log[0].output, "green\nwarning: x\n", "colour codes are taken out, and the other run's line is not there");
        assert_eq!(running_entries(&app), 0);
        assert!(app.custom_actions.running.is_none());
        assert!(app.custom_actions.last.as_deref().is_some_and(|last| last.starts_with("Say: failed after ")), "{:?}", app.custom_actions.last);
        assert_eq!(app.custom_actions.output.text(), "green\nwarning: x\n", "the output stays to be read");
    }

    #[test]
    fn stopping_a_custom_action_records_it_as_stopped_whatever_the_shell_says() {
        let (mut app, _) = app_with(vec![action("Wait", "sleep 60", "sleep 60")]);
        send(&mut app, CustomMessage::Run(0));
        // Stop before the shell has said its process id: nothing to end yet, but it is remembered.
        send(&mut app, CustomMessage::Stop);
        assert!(app.custom_actions.is_running("Wait"), "it is running until the shell says it ended");
        send(&mut app, CustomMessage::Shell(1, ShellEvent::Finished { cwd: None, code: Some(1) }));
        assert_eq!(records(&app)[0].outcome, ActivityOutcome::Stopped);
        assert!(app.custom_actions.last.as_deref().is_some_and(|last| last.starts_with("Wait: stopped after ")));

        assert_eq!(outcome_of(false, Some(0)), ActivityOutcome::Succeeded);
        assert_eq!(outcome_of(false, None), ActivityOutcome::Failed("ended without an exit code".into()));
        assert_eq!(outcome_of(true, Some(0)), ActivityOutcome::Stopped);
    }

    #[test]
    fn custom_action_output_keeps_the_last_part_within_the_cap() {
        let mut output = Output::default();
        output.push(false, "first");
        output.push(true, "second");
        assert_eq!(output.text(), "first\nsecond\n");
        assert!(!output.was_cut());

        for number in 0..2_000 {
            output.push(false, &format!("line {number} of many, with some more words to fill it"));
        }
        let text = output.text();
        assert!(text.len() <= OUTPUT_CAP, "{} bytes", text.len());
        assert!(text.len() > OUTPUT_CAP / 2, "and not much less than the cap: {} bytes", text.len());
        assert!(text.starts_with(CUT_MARK), "it says that the start is gone");
        assert!(text.ends_with("line 1999 of many, with some more words to fill it\n"), "the end is what is kept");
        assert!(!text.contains("first"));

        // One line longer than the cap keeps its end, cut between characters and not inside one.
        let mut long = Output::default();
        long.push(false, &format!("{}END", "é".repeat(OUTPUT_CAP)));
        let text = long.text();
        assert!(text.len() <= OUTPUT_CAP && text.ends_with("éEND\n") && text.starts_with(CUT_MARK), "{} bytes", text.len());
    }

    #[test]
    fn the_custom_actions_dialog_opens_from_the_dock_and_escape_steps_back_out() {
        let (mut app, _) = app_with(vec![]);
        assert!(app.modal_open(), "it takes the keys while it is open");
        send(&mut app, CustomMessage::Add);
        send(&mut app, CustomMessage::Back);
        assert_eq!(app.custom_actions.page, Some(Page::List));
        send(&mut app, CustomMessage::Back);
        assert!(!app.custom_actions.is_open() && !app.modal_open());
        assert!(matches!(crate::dock_tools::DockTool::CustomActions.message(), Some(Message::Custom(CustomMessage::Open))));
    }
}
