# Repository boxes in the tab strip Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Draw each repository group of the tab strip as a compact box (title over its tabs, subtle background), the boxes side by side in one wrapping row.

**Architecture:** View-only change in `gui_app/src/view/tabs.rs`: the groups' column of lines becomes one `Row::wrap()` of boxes, each a `container` holding a column of the group's label and its tabs (themselves a wrapping row). The model (`Strip`, `TabGroup`, `StripTab`, `front_share`) is unchanged.

**Tech Stack:** Rust, iced 0.13.

**Spec:** `docs/superpowers/specs/2026-12-18-repository-boxes-design.md` (read it from git).

## Global Constraints

- `gui_app` depends on `core_domain` and iced only (ADR 0001); `view` draws the model and scans nothing (ADR 0007); no model change.
- Background: one neutral tint for every box, lighter than the strip's `bg-chrome` and unlike an inactive tab's fill, hairline border, `radius-tab`; no per-repository colour.
- Unchanged: the pinned row first on its own line with no box; group order; badge on every tab; 280 px tab cap; 40 percent height cap and the snap to the front tab; drags within a repository; busy chip slot and `+` after the last box; a tab never drawn twice.
- British English. Commit straight to `main` by path; never `git add -A`, push, stash, reset or switch branch; files keep their line endings; never touch `%APPDATA%\git_cthulhu`.

## Review Focus

- A repository with more tabs than fit on a line: its tabs wrap inside its box and nothing spills past the strip's edge.
- Many one-tab repositories: several boxes share a line instead of a line each.
- The box's title never sits apart from its tabs, and two boxes are told apart by the gap and border alone.
- The front tab stays in view under the height cap after the layout change.
- The tint reads in both the light and the dark look (design tokens, not a hard-coded colour).

---

### Task 1: Repository boxes

**Files:** Modify `gui_app/src/view/tabs.rs` (the groups' drawing; a `box_style` beside the existing styles); `design/system/components/Tab/README.md`, `design/system/layout.md`, `docs/analysis/2026-11-24-usability-triage.md`.

- [ ] **Step 1: A failing test** where the view has pure helpers (e.g. a test that the box style's background differs from both `bg-chrome` and an inactive tab's fill, using the design tokens; and, if the drawing is factored, that a strip of three groups yields three boxes in one wrapping row). Run `cargo test --offline -p gui_app --lib tabs`: fails.
- [ ] **Step 2: Implement** the boxes: one `Row::wrap()` holding a box per `TabGroup`; each box a `container` with the group label (small, muted, as the labels now) over the group's tabs in a wrapping row; the busy chip slot and `+` after the last box; the pinned row unchanged above. Remove the label-with-first-tab line logic it replaces.
- [ ] **Step 3:** `cargo test --offline --workspace` and `cargo clippy --offline --workspace --all-targets`: pass, no new warning in `tabs.rs`.
- [ ] **Step 4: Render** the spec's Checks scenes (off-screen probe, memory note `offscreen-render-check`) and look at every shot; if a box's inner tabs do not wrap at the strip's width, fix it (e.g. give the inner row the strip's width as its maximum) and say what was done.
- [ ] **Step 5:** `perf_harness` before (the commit before this task) and after, from `git archive` copies, alternated: level.
- [ ] **Step 6:** The Tab and layout pages describe the boxes; the triage row says built. Commit code `feat(gui): each repository is a box in the tab strip, the boxes side by side` and docs `docs: repository boxes, built`, by path.
