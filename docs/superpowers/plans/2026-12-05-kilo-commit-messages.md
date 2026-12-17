---
summary: Kilo Commit Message Suggestions Implementation Plan
status: pending
type: note
word_count: 1858
language: en
---
# Kilo Commit Message Suggestions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ✦ suggests a full commit message (subject in the repository's style, optional body) for exactly what Commit will commit.

**Architecture:**
- `gui_app` decides the scope (staged / amend / nothing staged) from state already in memory, reads the patches off-thread, and caps them into a `SuggestionRequest`.
- `app/src/kilo.rs` alone turns that request into the prompt and parses the reply.
- The window still never sees the gateway.

**Tech Stack:** Rust, iced 0.13, ureq, serde_json; `test_support::FakeGitRepository` for job tests.

**Spec:** `docs/superpowers/specs/2026-12-05-kilo-commit-messages-design.md`

## Global Constraints

- **Scope:**
  - commit → staged files;
  - amend → `commit_patch(HEAD)` plus staged files;
  - nothing staged and not amending → unstaged plus untracked files.
- **Marks and the selected file no longer steer ✦.**
- **Caps:**
  - total diff 12,000 characters;
  - per file 3,000 characters;
  - cut on character boundaries, never bytes.
- **File list:** complete up to 200 files, then one line `… and N more files`. This bound is the plan's call: the spec says "complete", but a mass rename must not blow up the prompt.
- **Context:** 15 recent subjects (first line of each loaded commit's message, newest first, blank ones skipped).
- **Reply:**
  - `max_tokens` 400;
  - the subject is clipped to 72 characters and the body is kept;
  - no fallback to the `reasoning` field;
  - a `refusal` is an error, not a message (the plan's call, by the spec's "never a guessed line").
- **House style:**
  - no new settings and no change to the gateway URL or the 90 s timeout;
  - British English in prose and identifiers;
  - files keep their line endings (edit with the Edit tool, never `sed -i`).
- **Commits:** straight to `main`, no branches, no push.

## Review Focus

1. **A diff whose cap falls inside a multi-byte character** (`é`, `→`, emoji) must cut cleanly, not panic. Test: Task 1, `a_cut_inside_a_multi_byte_character_does_not_split_it`.
2. **Hundreds of staged files.** The list stops at 200 with a count, and every file before the diff cap still has its diff. Test: Task 1, `a_long_file_list_ends_with_a_count`.
3. **A binary file** is listed as binary, not as `+0 −0`, and has no diff text. Test: Task 1, `a_binary_file_is_listed_without_counts`.
4. **A reply wrapped in a code fence or quotes** yields the bare message. Test: Task 3, `a_fenced_reply_is_unwrapped`.
5. **Amend with nothing staged on a commit with no patch** (an empty or merge HEAD) gives the existing "Those files have no diff to describe." and does not call the model. Test: Task 2, `amending_an_empty_commit_with_nothing_staged_does_not_ask_the_model`.

---

### Task 1: The request and its scope (pure)

**Files:**
- Create: `gui_app/src/suggestion.rs`
- Modify: `gui_app/src/lib.rs` (add `mod suggestion;` and `pub use suggestion::{SuggestionFile, SuggestionRequest};`)

**Interfaces:**
- Produces:

```rust
pub struct SuggestionFile { pub path: String, pub kind: core_domain::ChangeKind, pub lines: Option<(u32, u32)> } // None = binary
pub struct SuggestionRequest { pub files: Vec<SuggestionFile>, pub more_files: usize, pub diff: String,
                               pub recent_subjects: Vec<String>, pub branch: Option<String>, pub amending: bool }
pub(crate) struct ScopedFile { pub path: String, pub place: FileDisposition, pub kind: ChangeKind }
pub(crate) struct Scope { pub files: Vec<ScopedFile>, pub amend_head: Option<String> }
impl Scope { pub(crate) fn is_empty(&self) -> bool } // no files and no amend_head
pub(crate) fn suggestion_scope(status: Option<&RepoStatus>, amending: Option<&str>) -> Scope
pub(crate) fn recent_subjects(commits: &[Commit]) -> Vec<String>
pub(crate) fn assemble(entries: Vec<(SuggestionFile, String)>, recent_subjects: Vec<String>,
                       branch: Option<String>, amending: bool) -> SuggestionRequest
```

Constants: `DIFF_LIMIT = 12_000`, `FILE_DIFF_LIMIT = 3_000`, `FILE_LIST_LIMIT = 200`, `RECENT_SUBJECTS = 15`.

All derive `Debug, Clone, PartialEq, Eq`.

- [ ] **Step 1: Write the failing tests** in `suggestion.rs`'s `mod tests`
  - `staged_files_are_the_scope_when_any_are_staged`: status with staged `a.rs` and unstaged `b.rs`, not amending. The scope is exactly `[a.rs, Staged]`, with `amend_head == None`.
  - `amending_adds_the_last_commit_to_the_staged_files`: amending `Some("abc")` with staged `a.rs`. The files are `[a.rs]` and `amend_head == Some("abc")`. With nothing staged, the files are empty but the scope is not `is_empty()`.
  - `nothing_staged_falls_back_to_unstaged_and_untracked`: unstaged `b.rs` (kind from `status.kinds`) and untracked `n.txt`. The kinds are `Modified` and `Untracked`, in that order.
  - `no_status_or_no_changes_is_an_empty_scope`: `suggestion_scope(None, None).is_empty()`.
  - `recent_subjects_are_first_lines_newest_first_and_at_most_fifteen`: 20 commits, the newest with message `"Fix x\n\nbody"` and one blank message. The result has 15 entries, the first is `"Fix x"`, and none are empty.
  - `assemble_caps_each_file_and_the_whole`: three 5,000-character diffs.
    - Each file's text in `diff` is at most 3,000 characters plus a marker line `[diff of <path> cut]`.
    - The total `diff.chars().count() <= 12_000 + 200` (the markers' allowance).
    - All three files are in `files`.
  - `a_cut_inside_a_multi_byte_character_does_not_split_it`: a 3,001-character diff of `→`. No panic, and the result contains only whole `→` characters.
  - `a_long_file_list_ends_with_a_count`: 250 entries. `files.len() == 200` and `more_files == 50`.
  - `a_binary_file_is_listed_without_counts`: an entry with `lines: None` and text `"binary file\n"` keeps `lines == None`.
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib suggestion::` — expect compile failure (module missing).
- [ ] **Step 3: Implement the module.**
  - Use `ChangeKinds::of(place, path)` for kinds, and `ChangeKind::Untracked` for untracked files.
  - `assemble` keeps entries in order. A file whose diff would cross `DIFF_LIMIT` is clipped to the room left. Files after that keep their list entry but get no diff text, with one closing line `[N more files not shown; see the file list]`.
- [ ] **Step 4: Run** the same command — all pass.
- [ ] **Step 5: Commit** `feat(gui): the commit suggestion's scope and capped request`

### Task 2: ✦ sends the request for what Commit commits

**Files:**
- Modify:
  - `gui_app/src/lib.rs:84-86` (`CommitSuggester` takes `SuggestionRequest`);
  - `gui_app/src/terminal.rs:46-60` (rename `CommitSuggestion.subject` → `message`, doc "A commit message plus the reply that produced it");
  - `gui_app/src/view/mod.rs` (`pub(crate) use patch::{patch_kind, patch_stats};`);
  - `gui_app/src/jobs.rs:569-631`;
  - `gui_app/src/app.rs:1924-1986`, `:3219-3237`, `:7729-7734`, and the tests at `:8568`, `:9556`, `:10305`, `:10326`;
  - `gui_app/src/view/changes.rs:34-50,210`;
  - `app/src/kilo.rs:21-23`.

**Interfaces:**
- Consumes: Task 1's `Scope`, `suggestion_scope`, `recent_subjects`, `assemble`, `SuggestionFile`, `SuggestionRequest`.
- Produces:
  - `pub type CommitSuggester = Arc<dyn Fn(String, String, SuggestionRequest) -> CommitSuggestion + Send + Sync>;`
  - `CommitSuggestion { message: Result<String, DomainError>, exchange }`
  - `pub(crate) fn suggest_commit_in_background(repo: SharedRepository, scope: Scope, recent_subjects: Vec<String>, branch: Option<String>, token: String, model: String, suggest: CommitSuggester) -> impl Future<Output = CommitSuggestion>`
  - `fn format_patch(path: &str, patch: &Patch) -> String`: the header uses the given path, not `patch.path`.

- [ ] **Step 1: Write the failing tests**
  - In `jobs.rs` tests:
    - `the_suggester_gets_the_staged_files_with_their_counts`: a fake repository whose `file_patch_result` has one hunk (`+a`, `-b`). The scope is staged `src/x.rs` (Modified), and a capturing suggester stores the request. `block_on`, then assert:
      - `files == [SuggestionFile { path: "src/x.rs", kind: Modified, lines: Some((1, 1)) }]`;
      - `diff` starts with `"# src/x.rs\n"`;
      - `recent_subjects` and `branch` are passed through.
    - `amending_reads_the_last_commit_first`: `commit_patch_result` holds one patch for `old.rs`. With amend head `"abc"` and staged `src/x.rs`, the request lists `old.rs` then `src/x.rs` and `amending == true`.
    - `amending_an_empty_commit_with_nothing_staged_does_not_ask_the_model`: `commit_patch_result = Ok(vec![])`, nothing staged. The result's message is `Err` with "Those files have no diff to describe.", and the suggester was never called.
  - In `app.rs` tests:
    - Rename `suggest_without_a_file_explains_why` to `suggest_with_no_changes_explains_why`. It expects error `"There are no changes to describe."`.
    - Update the three `CommitSuggested` tests to `message:`.
  - In `view/changes.rs` tests: `suggest_is_offered_for_staged_work_or_an_amend_only`, built on `suggestion_scope`. Enabled with only staged files, or with only `amending`; disabled with no status.
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib` — expect compile failures on the new signature.
- [ ] **Step 3: Implement**
  - **`suggest_commit_message`:**
    - build `suggestion_scope(status, session.amending.as_deref())`;
    - when it's empty, show `"There are no changes to describe."`;
    - pass `recent_subjects(&state.commits)`;
    - branch: the head local branch name, `None` when detached;
    - delete `files_for_suggestion`.
  - **The job:**
    - read `commit_patch(head)` first, each patch becoming `SuggestionFile { kind: patch_kind, lines: None if binary, else patch_stats converted from (usize, usize) to (u32, u32) with saturation }`;
    - then `file_patch` per scoped file;
    - call `assemble`;
    - if every entry's text is empty, return the existing local failure;
    - drop `SUGGEST_DIFF_LIMIT` and the byte `truncate`.
  - **The handler:** reads `result.message` and still uses `split_summary_and_body`.
  - **`selection_has_suggestable_files`:** becomes `!suggestion_scope(..).is_empty()`, and drops its `selection` parameter.
  - **`unavailable_suggester`:** takes `|_, _, _|` as before, with the new types.
  - **`kilo.rs`:** for now, the suggester passes `&request.diff` to the old `suggest`. Task 3 replaces this.
- [ ] **Step 4: Run** `cargo test --workspace --offline` — all pass.
- [ ] **Step 5: Commit** `feat(gui): ✦ describes what Commit will commit`

### Task 3: Kilo writes a subject and body from the request

**Files:**
- Modify: `app/src/kilo.rs`:
  - `:13` (remove `DIFF_IN_PROMPT`; add `MAX_TOKENS: u32 = 400` and `SUBJECT_LIMIT: usize = 72`);
  - `:21-79` (`suggest`);
  - `:213-238` (`parse_commit_subject` → `parse_commit_message`);
  - `:271-286` (`extract_assistant_text`);
  - the tests.

**Interfaces:**
- Consumes: `gui_app::{SuggestionRequest, SuggestionFile}` and `CommitSuggestion.message` from Task 2.
- Produces:
  - `pub(crate) fn prompt(request: &SuggestionRequest) -> (String, String)`, as (system, user);
  - `pub(crate) fn parse_commit_message(body: &str) -> Result<String, DomainError>`.

- [ ] **Step 1: Write the failing tests**
  - `the_prompt_carries_the_branch_subjects_files_and_diff`. The user text contains:
    - `"Branch: main"`;
    - each recent subject on its own line;
    - `"M src/x.rs (+3 −1)"`;
    - `"A logo.png (binary)"`;
    - `"… and 2 more files"` when `more_files == 2`;
    - the diff.

    The system text contains `"72"` and `"blank line"`. When `amending`, the user text says the message replaces the last commit's.
  - `a_reply_with_a_body_is_kept_whole`: content `"Add x\n\nWhy it matters."` gives exactly that.
  - `only_the_subject_is_clipped`: an 80-character subject plus a body gives a subject of 72 characters plus `…`, with the body unchanged.
  - `a_fenced_reply_is_unwrapped`: content ```` "```\n\"Add x\"\n\nBody\n```" ```` gives `"Add x\n\nBody"`.
  - `a_reasoning_only_reply_is_an_error`: `{"choices":[{"message":{"content":"","reasoning":"We need to…"},"finish_reason":"length"}]}` gives an `Err` mentioning `finish_reason=length`.
  - `a_refusal_is_an_error`: a `refusal` field gives an `Err` that quotes the refusal.
  - Keep the existing tests and rename `a_completion_keeps_the_first_line_without_quotes` to `a_completion_drops_quotes_round_the_subject`, expecting `"Record the open folder.\nmore"`.
- [ ] **Step 2: Run** `cargo test --offline -p app` — expect failures.
- [ ] **Step 3: Implement**
  - **`suggest(token, model, request: &SuggestionRequest)`:** uses `prompt` and `max_tokens: MAX_TOKENS`; temperature stays 0.2.
  - **The system message:**
    - write a git commit message;
    - a subject line of at most 72 characters, in the style of the recent subjects given (prefixes, case, tense);
    - then, only if the change needs explaining, a blank line and a body wrapped at 72 that says what changed and why;
    - no markdown, quotes, preamble or sign-off.
  - **`parse_commit_message`:**
    - strip one surrounding code fence;
    - trim, and strip quotes and backticks round the subject line;
    - strip leading `*`, `-` and `#` from the subject;
    - clip the subject to `SUBJECT_LIMIT`;
    - keep the rest with its lines;
    - an empty result is the existing "returned an empty commit message" error.
  - **`extract_assistant_text`:**
    - remove `"reasoning"` from the fallback keys;
    - a non-empty `refusal` returns `Err("Kilo declined: <refusal>")` from `parse_commit_message`.
  - **File lines in the user text:** one per file as `<letter> <path> (+a −r)`, or `(binary)` when `lines` is `None`. The letters are A Added, M Modified, D Deleted, R Renamed, C Conflicted, U Untracked.
  - **The suggester closure:** `|token, model, request| suggest(&token, &model, &request)`.
- [ ] **Step 4: Run** `cargo test --workspace --offline` — all pass.
- [ ] **Step 5: Commit** `feat(app): Kilo suggests a subject in the repository's style and a body`

### Task 4: Record it

**Files:**
- Modify:
  - `docs/analysis/2026-11-24-usability-triage.md` (item 5's row: built, its commits, and that the live check is grego's);
  - section 5's line "**body fixed on `main`; suggestion quality open**" → "**fixed**";
  - memory `requested-items-status.md`.

- [ ] **Step 1: Run** `cargo test --workspace --offline` and `cargo clippy --workspace --offline` — no new warnings in the touched files.
- [ ] **Step 2: Update** the triage row and the memory note. The live check is one ✦ on `D:\Repos\Backend` with staged files, then one while amending, done by grego (the gateway is unreachable from tests).
- [ ] **Step 3: Commit** `docs(triage): item 5 built; live check pending`
