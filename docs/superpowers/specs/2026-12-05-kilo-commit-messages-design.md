---
status: pending
type: note
word_count: 782
language: en
---
# Kilo commit message suggestions — design (short)

Triage item 5, `docs/analysis/2026-11-24-usability-triage.md`. Decided with grego on 2026-12-05.

## Why

On `D:\Repos\Backend`, ✦ (Suggest commit message) gave nonsense, and only ever a title. The aim is a message grego would keep: a subject in the repository's own style, and a body when the change needs one.

## What is wrong today

- **Title only by design.** The request asks for "a one-line subject", `max_tokens` is 120, and `parse_commit_subject` keeps only the first line, clipped to 72 characters. The summary/body split in the commit box never receives a body.
- **Nonsense.** When a reply carries no `content`, `extract_assistant_text` falls back to the model's `reasoning` field. A reasoning model that spends its 120 tokens thinking hands back its own first thought as the subject.
- **Wrong files.** ✦ describes the marked files, else the one selected file, else every staged, unstaged and untracked file. Commit only commits what is staged (`can_commit`).
- **No context.** No recent subjects, no branch. Past the 12,000-byte cap, the rest of the files are dropped without even their names.
- **Crash.** `diff.truncate(SUGGEST_DIFF_LIMIT)` cuts by bytes and panics on a non-ASCII boundary. The thread dies and the user sees "commit suggestion was interrupted".

## Goals

- ✦ describes exactly what Commit will commit:
  - **commit:** the staged files;
  - **amend:** the last commit's changes (`commit_patch`) plus the staged files;
  - **nothing staged:** all changes, as a draft to start from (Commit stays disabled until something is staged).
- The reply is a subject, then a blank line and a short body when the change needs explaining. It fills both the summary and the body.
- The subject follows the repository's recent subjects (for example `feat(gui): …` here, or whatever the other repository uses).
- An empty or reasoning-only reply is a clear error, never a guessed line.

## Non-goals

- Marks or the selected file no longer steer ✦.
- No second model call (summarise-then-compose).
- No new settings. Model and token stay where they are.
- No changes to models, the gateway URL or the timeout.

## Approaches

1. **Structured request (chosen).** `gui_app` gathers the context into a struct and passes it to the suggester. `app/src/kilo.rs` alone owns the prompt wording and the parsing. Each side is testable on its own. Cost: the `CommitSuggester` signature changes in both crates.
2. Same `(token, model, diff)` signature with the context written into the diff text. Smaller, but the prompt's wording would be split between the window and the provider, against the boundary ADR 0001 keeps.
3. Two passes (summarise each file, then compose). Dropped: twice the calls on models that already need a 90 s timeout.

## Design

- **The request (`gui_app`, crossing to `app`).** A `SuggestionRequest` with:
  - `files`: every file in scope, each with its path, kind (A/M/D/R/U) and +/− counts. Always complete, whatever the diff cap does.
  - `diff`: per-file patches, each under a per-file cap (a cut file says so), and the whole under the total cap. Cut on character boundaries.
  - `recent_subjects`: about 15, from the history already loaded, newest first.
  - `branch`: the current branch name, if any.
  - `amending`: whether this replaces the last commit.

  Everything except the patches is already in memory, so the only git reads are `file_patch` per file (and `commit_patch` for HEAD when amending).
- **The prompt (`app/src/kilo.rs`).** The system message:
  - asks for a git commit message;
  - asks for a subject of at most 72 characters in the style of the given recent subjects;
  - asks for an optional body after a blank line, wrapped at 72, saying what changed and why;
  - forbids markdown, quotes and preamble.

  The user message carries the branch, the recent subjects, the file list, then the diff. `max_tokens` goes to about 400.
- **The reply.** `parse_commit_message` keeps the whole text:
  - trims fences and quotes;
  - clips the subject line only to 72;
  - drops the `reasoning` fallback (content, `text` and array parts stay).

  The existing `split_summary_and_body` fills the two fields.

## Left to the builder

- The exact caps (total about 12,000 characters, per file about 3,000).
- The struct's name and home in `gui_app`'s public types.
- The prompt's final wording.
- Whether "nothing staged" includes untracked files (lean yes, under the same caps).

## Checks

- Unit tests:
  - the file scope for commit, amend and nothing staged;
  - a cut on a multi-byte character;
  - the file list is complete when the diff is cut;
  - a reply with a body fills both fields;
  - a reasoning-only reply is an error.
- Live: one ✦ run against a real repository by grego (the gateway cannot be reached from tests).
