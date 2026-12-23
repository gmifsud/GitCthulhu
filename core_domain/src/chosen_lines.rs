//! Cutting a hunk down to the lines the user chose, so that `git apply` stages, unstages or
//! discards those and leaves the rest of the hunk alone.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{DiffLine, DiffLineKind, Hunk, LineEnd};

/// Lines of a file's two versions by their 1-based numbers, as a diff shows them beside its text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineChoice {
    pub old: BTreeSet<u32>,
    pub new: BTreeSet<u32>,
}

/// The version a cut-down hunk is applied to, whose unchosen lines must stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkBase {
    /// Staging: the index still holds the old version.
    Old,
    /// Unstaging and discarding: the index, or the disk, holds the new one.
    New,
}

/// A hunk cut down to some of its changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenHunk {
    pub hunk: Hunk,
    /// How many removed and added lines it changes.
    pub lines: usize,
    /// The same with a removed line and the one that replaced it counted once, as they share a
    /// row side by side.
    pub rows: usize,
}

impl Hunk {
    /// This hunk with only the changes in `choice`, to apply to `base`. `None` when it has none of
    /// them. A line that cannot change alone, at the end of a file without a last newline, brings
    /// the lines it depends on.
    pub fn only(&self, choice: &LineChoice, base: HunkBase) -> Option<ChosenHunk> {
        let ranges = self.ranges()?;
        let (mut old, mut new) = (ranges.old_start, ranges.new_start);
        let mut picked: Vec<bool> = self
            .lines
            .iter()
            .map(|line| {
                let numbers = (old, new);
                old += u32::from(line.kind != DiffLineKind::Added);
                new += u32::from(line.kind != DiffLineKind::Removed);
                match line.kind {
                    DiffLineKind::Removed => choice.old.contains(&numbers.0),
                    DiffLineKind::Added => choice.new.contains(&numbers.1),
                    DiffLineKind::Context => false,
                }
            })
            .collect();
        if !picked.contains(&true) {
            return None;
        }
        let rows = self.paired_rows();
        self.pick_what_cannot_stay(&rows, base, &mut picked);

        let changed = |row: &&Vec<usize>| row.iter().any(|&at| picked[at]);
        let (lines, changed_rows) = (picked.iter().filter(|&&on| on).count(), rows.iter().filter(changed).count());
        let all = self.lines.iter().zip(&picked).all(|(line, on)| *on || line.kind == DiffLineKind::Context);
        let hunk = if all { self.clone() } else { self.cut(&rows, base, &picked) };
        Some(ChosenHunk { hunk, lines, rows: changed_rows })
    }

    /// Each run of changed lines on its own, in order.
    pub fn changes(&self) -> Vec<LineChoice> {
        let Some(ranges) = self.ranges() else {
            return Vec::new();
        };
        let (mut old, mut new) = (ranges.first_old(), ranges.first_new());
        let mut changes: Vec<LineChoice> = Vec::new();
        let mut inside = false;
        for line in &self.lines {
            let change = line.kind != DiffLineKind::Context;
            if change && !inside {
                changes.push(LineChoice::default());
            }
            inside = change;
            if let Some(run) = changes.last_mut().filter(|_| change) {
                match line.kind {
                    DiffLineKind::Removed => run.old.insert(old),
                    _ => run.new.insert(new),
                };
            }
            old += u32::from(line.kind != DiffLineKind::Added);
            new += u32::from(line.kind != DiffLineKind::Removed);
        }
        changes
    }

    /// The lines by row as they stand side by side: in each run of changes the first removed line
    /// with the first added one, and so on. Taken row by row, a chosen new line lands where its
    /// old one was; taken as git prints them, it would land after every old line of the run.
    fn paired_rows(&self) -> Vec<Vec<usize>> {
        let mut rows = Vec::new();
        let mut at = 0;
        let run = |from: usize, kind| self.lines[from..].iter().take_while(|line| line.kind == kind).count();
        while at < self.lines.len() {
            let removed = run(at, DiffLineKind::Removed);
            let added = run(at + removed, DiffLineKind::Added);
            if removed + added == 0 {
                rows.push(vec![at]);
                at += 1;
                continue;
            }
            for pair in 0..removed.max(added) {
                let old = (pair < removed).then_some(at + pair);
                let new = (pair < added).then_some(at + removed + pair);
                rows.push(old.into_iter().chain(new).collect());
            }
            at += removed + added;
        }
        rows
    }

    /// Whether an unchosen line of this kind is in `base`, and so stays.
    fn stays(kind: DiffLineKind, base: HunkBase) -> bool {
        kind != if base == HunkBase::Old { DiffLineKind::Added } else { DiffLineKind::Removed }
    }

    /// A line without a newline can only be a file's last: with another after it git would join
    /// the two without a word. Pick the changes that keep it last, until every such line is.
    fn pick_what_cannot_stay(&self, rows: &[Vec<usize>], base: HunkBase, picked: &mut [bool]) {
        loop {
            // The file as it would be: a chosen line is there when it is not in `base`.
            let result: Vec<usize> = rows
                .iter()
                .flatten()
                .copied()
                .filter(|&at| {
                    let kind = self.lines[at].kind;
                    kind == DiffLineKind::Context || Self::stays(kind, base) != picked[at]
                })
                .collect();
            let Some(early) = result.iter().position(|&at| self.lines[at].end == LineEnd::Missing).filter(|at| at + 1 < result.len())
            else {
                return;
            };
            let before = picked.iter().filter(|&&on| on).count();
            let line = result[early];
            // Either it is the old last line, which changes with its row, or the new one, which
            // the lines still after it must make way for.
            let forced = if picked[line] { &result[early + 1..] } else { &result[early..=early] };
            for row in rows.iter().filter(|row| row.iter().any(|at| forced.contains(at))) {
                for &at in row.iter().filter(|&&at| self.lines[at].kind != DiffLineKind::Context) {
                    picked[at] = true;
                }
            }
            if picked.iter().filter(|&&on| on).count() == before {
                return;
            }
        }
    }

    /// The hunk with its unchosen changes made part of what does not change, or left out.
    fn cut(&self, rows: &[Vec<usize>], base: HunkBase, picked: &[bool]) -> Hunk {
        let mut lines = Vec::new();
        for &at in rows.iter().flatten() {
            let line = &self.lines[at];
            if picked[at] {
                lines.push(line.clone());
            } else if Self::stays(line.kind, base) {
                lines.push(DiffLine { kind: DiffLineKind::Context, ..line.clone() });
            }
        }
        Hunk { header: self.header.clone(), lines }.placed_on(base)
    }

    /// This hunk as a patch of its own to apply to `base`: both sides start where `base` has it,
    /// since the changes above it are not applied with it. git looks for a hunk's place from its
    /// other side's number, so among repeated text it would change the wrong copy.
    pub fn placed_on(self, base: HunkBase) -> Hunk {
        let Some(ranges) = self.ranges() else {
            return self;
        };
        let start = if base == HunkBase::Old { ranges.old_start } else { ranges.new_start }.max(1);
        // A side with no lines is named by the line before it, as git does.
        let range = |without| match self.lines.iter().filter(|line| line.kind != without).count() {
            0 => format!("{},0", start - 1),
            count => format!("{start},{count}"),
        };
        let header = format!("@@ -{} +{} @@", range(DiffLineKind::Added), range(DiffLineKind::Removed));
        Hunk { header, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hunk from its lines as a patch has them; `~` at the end of one is a missing newline.
    fn hunk(header: &str, lines: &[&str]) -> Hunk {
        let lines = lines.iter().map(|line| {
            let kind = match &line[..1] {
                "-" => DiffLineKind::Removed,
                "+" => DiffLineKind::Added,
                _ => DiffLineKind::Context,
            };
            let text = line[1..].trim_end_matches('~');
            DiffLine { end: if line.ends_with('~') { LineEnd::Missing } else { LineEnd::Lf }, ..DiffLine::new(kind, text) }
        });
        Hunk { header: header.into(), lines: lines.collect() }
    }

    fn choice(old: &[u32], new: &[u32]) -> LineChoice {
        LineChoice { old: old.iter().copied().collect(), new: new.iter().copied().collect() }
    }

    /// Three changed lines between two that did not change, at line 10.
    fn three() -> Hunk {
        hunk("@@ -10,5 +20,5 @@ fn", &[" top", "-a", "-b", "-c", "+A", "+B", "+C", " end"])
    }

    #[test]
    fn each_run_of_changes_can_be_taken_alone() {
        let near = hunk("@@ -14,4 +14,5 @@", &["-a", "+A", " b", "+new", "+er", " c", "-d"]);
        assert_eq!(near.changes(), [choice(&[14], &[14]), choice(&[], &[16, 17]), choice(&[17], &[])]);
        let first = near.only(&near.changes()[0], HunkBase::New).expect("chosen");
        assert_eq!(first.hunk, hunk("@@ -14,5 +14,5 @@", &["-a", "+A", " b", " new", " er", " c"]), "discarding it leaves the others");
        // A new file starts at line 1, though its header says the old one is at 0.
        assert_eq!(hunk("@@ -0,0 +1,2 @@", &["+a", "+b"]).changes(), [choice(&[], &[1, 2])]);
        assert_eq!(hunk("no numbers", &["+a"]).changes(), []);
    }

    #[test]
    fn a_new_line_takes_the_place_of_its_old_one() {
        let first = three().only(&choice(&[11], &[21]), HunkBase::Old).expect("chosen");
        assert_eq!(first.hunk, hunk("@@ -10,5 +10,5 @@", &[" top", "-a", "+A", " b", " c", " end"]));
        assert_eq!((first.lines, first.rows), (2, 1));

        let middle = three().only(&choice(&[12], &[22]), HunkBase::Old).expect("chosen");
        assert_eq!(middle.hunk, hunk("@@ -10,5 +10,5 @@", &[" top", " a", "-b", "+B", " c", " end"]));
    }

    #[test]
    fn taking_a_change_back_keeps_the_new_lines_not_chosen() {
        let middle = three().only(&choice(&[12], &[22]), HunkBase::New).expect("chosen");
        assert_eq!(middle.hunk, hunk("@@ -20,5 +20,5 @@", &[" top", " A", "-b", "+B", " C", " end"]));
    }

    #[test]
    fn an_old_line_and_its_new_one_can_be_taken_apart() {
        let removal = three().only(&choice(&[11], &[]), HunkBase::Old).expect("chosen");
        assert_eq!(removal.hunk, hunk("@@ -10,5 +10,4 @@", &[" top", "-a", " b", " c", " end"]));
        assert_eq!((removal.lines, removal.rows), (1, 1));
        let addition = three().only(&choice(&[], &[21]), HunkBase::Old).expect("chosen");
        assert_eq!(addition.hunk, hunk("@@ -10,5 +10,6 @@", &[" top", " a", "+A", " b", " c", " end"]));
    }

    #[test]
    fn every_line_chosen_is_the_hunk_itself_and_none_is_nothing() {
        assert_eq!(three().only(&choice(&[11, 12, 13], &[21, 22, 23]), HunkBase::Old).expect("chosen").hunk, three());
        assert_eq!(three().only(&choice(&[10, 14], &[20, 24]), HunkBase::Old), None, "unchanged lines");
        assert_eq!(three().only(&choice(&[99], &[]), HunkBase::Old), None, "another hunk's");
    }

    #[test]
    fn one_line_of_a_new_or_a_deleted_file() {
        let new = hunk("@@ -0,0 +1,3 @@", &["+a", "+b", "+c"]);
        let staged = new.only(&choice(&[], &[2]), HunkBase::Old).expect("chosen");
        assert_eq!(staged.hunk, hunk("@@ -0,0 +1,1 @@", &["+b"]));
        let taken_back = new.only(&choice(&[], &[2]), HunkBase::New).expect("chosen");
        assert_eq!(taken_back.hunk, hunk("@@ -1,2 +1,3 @@", &[" a", "+b", " c"]));

        let deleted = hunk("@@ -1,3 +0,0 @@", &["-a", "-b", "-c"]);
        let staged = deleted.only(&choice(&[2], &[]), HunkBase::Old).expect("chosen");
        assert_eq!(staged.hunk, hunk("@@ -1,3 +1,2 @@", &[" a", "-b", " c"]));
        let taken_back = deleted.only(&choice(&[2], &[]), HunkBase::New).expect("chosen");
        assert_eq!(taken_back.hunk, hunk("@@ -1,1 +0,0 @@", &["-b"]));
    }

    #[test]
    fn a_line_after_one_without_a_newline_brings_it_along() {
        // `b` had no newline; `c` was added after it, so `b` gained one.
        let grown = hunk("@@ -1,2 +1,3 @@", &[" a", "-b~", "+b", "+c~"]);
        let chosen = grown.only(&choice(&[], &[3]), HunkBase::Old).expect("chosen");
        assert_eq!((chosen.hunk, chosen.lines, chosen.rows), (grown, 3, 2));
        // The other way: the last line goes, and the one before it loses its newline.
        let shrunk = hunk("@@ -1,3 +1,2 @@", &[" a", "-b", "-c~", "+b~"]);
        let chosen = shrunk.only(&choice(&[3], &[]), HunkBase::New).expect("chosen");
        assert_eq!((chosen.hunk, chosen.lines), (shrunk.clone(), 3));
        let chosen = shrunk.only(&choice(&[2], &[2]), HunkBase::Old).expect("chosen");
        assert_eq!((chosen.hunk, chosen.lines), (shrunk, 3), "`b` without a newline cannot stand before `c`");
    }

    /// Whatever is chosen, each side of the cut hunk is a possible file: only its last line may
    /// lack a newline, and the side it is applied to is what is there.
    #[test]
    fn every_choice_leaves_two_whole_files() {
        let hunks = [
            three(),
            hunk("@@ -1,2 +1,3 @@", &[" a", "-b~", "+b", "+c~"]),
            hunk("@@ -1,3 +1,2 @@", &["-a", "-b", "-c~", "+A", "+B~"]),
            hunk("@@ -1,3 +1,2 @@", &["-a", "-b", "-c", "+A", "+B~"]),
            hunk("@@ -1,2 +1,3 @@", &["-a", "-b~", "+A", "+B", "+C"]),
            hunk("@@ -1,5 +1,5 @@", &["-a", "+A", " x", "-b", "-c~", "+B", "+C", "+D~"]),
        ];
        for whole in &hunks {
            let ranges = whole.ranges().expect("ranges");
            let sides = |hunk: &Hunk| {
                let side = |without| hunk.lines.iter().filter(|line| line.kind != without).map(|line| (line.text.clone(), line.end)).collect::<Vec<_>>();
                (side(DiffLineKind::Added), side(DiffLineKind::Removed))
            };
            let numbers = |start: u32, count: u32, bits: u32| (0..count).filter(move |at| bits >> at & 1 == 1).map(move |at| start + at).collect();
            for old in 0..1 << ranges.old_lines {
                for new in 0..1 << ranges.new_lines {
                    let choice = LineChoice { old: numbers(ranges.old_start, ranges.old_lines, old), new: numbers(ranges.new_start, ranges.new_lines, new) };
                    for base in [HunkBase::Old, HunkBase::New] {
                        let Some(chosen) = whole.only(&choice, base) else { continue };
                        let ((before, after), (was, is)) = (sides(whole), sides(&chosen.hunk));
                        match base {
                            HunkBase::Old => assert_eq!(was, before),
                            HunkBase::New => assert_eq!(is, after),
                        }
                        for side in [&was, &is] {
                            let early = side.iter().rev().skip(1).any(|(_, end)| *end == LineEnd::Missing);
                            assert!(!early, "{choice:?} {base:?}: {:?}", chosen.hunk.lines);
                        }
                    }
                }
            }
        }
    }
}
