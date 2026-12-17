//! State of the merge tool: the editable result and what has been done with each change.
//!
//! The result starts as the base version. Each chunk of the three-way merge keeps its line range
//! in the result, and each side of a changed chunk can be applied or ignored. Applying both sides
//! of a conflict puts one after the other. The result can also be edited freely: chunk ranges
//! follow the edit, and chunks whose text was changed by hand are marked as edited.

use std::ops::Range;

use oxigit_core::merge::{Chunk, ChunkKind, Merge3, Side};
use oxigit_core::textdiff::split_lines;
use similar::{Algorithm, DiffOp, capture_diff_slices};

/// What has been done with one side of a chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideState {
    /// This side did not change the chunk.
    Unchanged,
    Pending,
    Applied,
    Ignored,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkState {
    pub chunk: Chunk,
    /// Lines of the result this chunk occupies.
    pub result: Range<usize>,
    pub ours: SideState,
    pub theirs: SideState,
    /// The result lines of this chunk were edited by hand.
    pub edited: bool,
}

impl ChunkState {
    pub fn kind(&self) -> ChunkKind {
        self.chunk.kind
    }

    pub fn side(&self, side: Side) -> SideState {
        match side {
            Side::Ours => self.ours,
            Side::Theirs => self.theirs,
        }
    }

    fn side_mut(&mut self, side: Side) -> &mut SideState {
        match side {
            Side::Ours => &mut self.ours,
            Side::Theirs => &mut self.theirs,
        }
    }

    pub fn is_change(&self) -> bool {
        self.kind() != ChunkKind::Unchanged
    }

    /// Nothing left to decide.
    pub fn resolved(&self) -> bool {
        self.ours != SideState::Pending && self.theirs != SideState::Pending
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Action,
    Edit,
}

#[derive(Debug, Clone)]
struct Snapshot {
    result: String,
    chunks: Vec<ChunkState>,
}

pub struct MergeState {
    pub merge: Merge3,
    pub result: String,
    pub chunks: Vec<ChunkState>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Kind and time of the last undoable step, so consecutive typing undoes as one step.
    last: Option<(Step, f64)>,
    /// The result as last saved; `None` before the first save.
    saved: Option<String>,
    /// Line ending used where one has to be added.
    eol: &'static str,
}

/// Typing pauses longer than this start a new undo step.
const EDIT_GROUP_SECONDS: f64 = 1.0;

impl MergeState {
    pub fn new(merge: Merge3) -> MergeState {
        let eol = if merge.ours.contains("\r\n") { "\r\n" } else { "\n" };
        let (result, chunks) = initial(&merge);
        MergeState { merge, result, chunks, undo: vec![], redo: vec![], last: None, saved: None, eol }
    }

    pub fn conflicts_left(&self) -> usize {
        self.chunks.iter().filter(|c| c.kind() == ChunkKind::Conflict && !c.resolved()).count()
    }

    pub fn changes_left(&self) -> usize {
        self.chunks.iter().filter(|c| c.is_change() && c.kind() != ChunkKind::Conflict && !c.resolved()).count()
    }

    /// Something changed since the last save (or since opening, before any save).
    pub fn unsaved(&self) -> bool {
        match &self.saved {
            Some(s) => *s != self.result,
            None => !self.undo.is_empty(),
        }
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.result.clone());
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { result: self.result.clone(), chunks: self.chunks.clone() }
    }

    /// Records an undo point before a change, merging consecutive edits made close together.
    fn checkpoint(&mut self, step: Step, now: f64) {
        let merge = step == Step::Edit && matches!(self.last, Some((Step::Edit, t)) if now - t <= EDIT_GROUP_SECONDS);
        if !merge {
            self.undo.push(self.snapshot());
        }
        self.redo.clear();
        self.last = Some((step, now));
    }

    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(s);
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(s);
        }
    }

    fn restore(&mut self, s: Snapshot) {
        self.result = s.result;
        self.chunks = s.chunks;
        self.last = None;
    }

    /// Replaces the result lines of chunk `i` and shifts the chunks after it.
    fn replace_lines(&mut self, i: usize, lines: &[&str]) {
        let mut text: Vec<String> = split_lines(&self.result).into_iter().map(str::to_string).collect();
        let range = self.chunks[i].result.clone();
        let mut new: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        // a line without a terminator is only allowed at the very end
        let at_end = range.end == text.len();
        if !at_end
            && let Some(last) = new.last_mut()
            && !last.ends_with('\n')
        {
            last.push_str(self.eol);
        }
        if range.start > 0 && range.start == text.len() && !text[range.start - 1].ends_with('\n') {
            text[range.start - 1].push_str(self.eol);
        }
        let delta = new.len() as isize - range.len() as isize;
        text.splice(range.clone(), new);
        self.result = text.concat();
        self.chunks[i].result.end = (range.end as isize + delta) as usize;
        for c in &mut self.chunks[i + 1..] {
            c.result.start = (c.result.start as isize + delta) as usize;
            c.result.end = (c.result.end as isize + delta) as usize;
        }
    }

    /// Takes `side`'s version of chunk `i`. If the other side is already applied, `side` goes
    /// after it (both).
    pub fn apply(&mut self, i: usize, side: Side, now: f64) {
        let state = self.chunks[i].side(side);
        if state == SideState::Unchanged || state == SideState::Applied {
            return;
        }
        let other = if side == Side::Ours { Side::Theirs } else { Side::Ours };
        let kind = self.chunks[i].kind();
        let both = kind == ChunkKind::Conflict && self.chunks[i].side(other) == SideState::Applied;
        let side_lines: Vec<String> =
            self.merge.lines(side)[self.chunks[i].chunk.range(side)].iter().map(|l| l.to_string()).collect();
        let mut new: Vec<String> = Vec::new();
        if both {
            new = split_lines(&self.result)[self.chunks[i].result.clone()].iter().map(|l| l.to_string()).collect();
            if let Some(last) = new.last_mut()
                && !last.ends_with('\n')
            {
                last.push_str(self.eol);
            }
        }
        new.extend(side_lines);
        self.checkpoint(Step::Action, now);
        let refs: Vec<&str> = new.iter().map(String::as_str).collect();
        self.replace_lines(i, &refs);
        let c = &mut self.chunks[i];
        *c.side_mut(side) = SideState::Applied;
        if kind == ChunkKind::Both {
            // the same change on both sides: applying one applies both
            *c.side_mut(other) = SideState::Applied;
        }
    }

    /// Leaves `side`'s change out.
    pub fn ignore(&mut self, i: usize, side: Side, now: f64) {
        if self.chunks[i].side(side) != SideState::Pending {
            return;
        }
        self.checkpoint(Step::Action, now);
        let c = &mut self.chunks[i];
        *c.side_mut(side) = SideState::Ignored;
        if c.kind() == ChunkKind::Both {
            let other = if side == Side::Ours { Side::Theirs } else { Side::Ours };
            *c.side_mut(other) = SideState::Ignored;
        }
    }

    /// Applies every change that does not conflict and is still pending.
    pub fn apply_non_conflicting(&mut self, now: f64) {
        let todo: Vec<(usize, Side)> = self
            .chunks
            .iter()
            .enumerate()
            .filter(|(_, c)| c.is_change() && c.kind() != ChunkKind::Conflict && !c.resolved())
            .map(|(i, c)| (i, if c.ours == SideState::Pending { Side::Ours } else { Side::Theirs }))
            .collect();
        if todo.is_empty() {
            return;
        }
        self.checkpoint(Step::Action, now);
        let undo_len = self.undo.len();
        for (i, side) in todo {
            self.apply(i, side, now);
        }
        // one undo step for the whole operation
        self.undo.truncate(undo_len);
    }

    /// Makes the result exactly `side`'s version: every change from it, none from the other.
    pub fn take_all(&mut self, side: Side, now: f64) {
        self.checkpoint(Step::Action, now);
        let other = if side == Side::Ours { Side::Theirs } else { Side::Ours };
        let lines: Vec<String> = self.merge.lines(side).into_iter().map(str::to_string).collect();
        let mut pos = 0;
        for c in &mut self.chunks {
            let len = c.chunk.range(side).len();
            c.result = pos..pos + len;
            pos += len;
            c.edited = false;
            if c.side(side) != SideState::Unchanged {
                *c.side_mut(side) = SideState::Applied;
            }
            if c.side(other) != SideState::Unchanged {
                *c.side_mut(other) = if c.kind() == ChunkKind::Both { SideState::Applied } else { SideState::Ignored };
            }
        }
        self.result = lines.concat();
    }

    /// Back to the base version with every change pending.
    pub fn reset(&mut self, now: f64) {
        self.checkpoint(Step::Action, now);
        let (result, chunks) = initial(&self.merge);
        self.result = result;
        self.chunks = chunks;
    }

    /// Takes the text after a free edit: chunk ranges follow the edit and touched chunks are
    /// marked as edited.
    pub fn edited(&mut self, new: String, now: f64) {
        if new == self.result {
            return;
        }
        self.checkpoint(Step::Edit, now);
        let old_lines = split_lines(&self.result);
        let new_lines = split_lines(&new);
        let ops = capture_diff_slices(Algorithm::Myers, &old_lines, &new_lines);
        // map each boundary between chunks once, so the ranges keep covering the text exactly
        let mut bounds = Vec::with_capacity(self.chunks.len() + 1);
        bounds.push(0);
        for i in 1..self.chunks.len() {
            // text added at a boundary goes to the changed chunk next to it, else the later one
            let to_later = self.chunks[i].is_change() || !self.chunks[i - 1].is_change();
            let b = map_boundary(&ops, self.chunks[i].result.start, to_later, new_lines.len());
            bounds.push(b.max(*bounds.last().unwrap()));
        }
        bounds.push(new_lines.len());
        for (i, c) in self.chunks.iter_mut().enumerate() {
            let range = bounds[i]..bounds[i + 1];
            if old_lines[c.result.clone()] != new_lines[range.clone()] {
                c.edited = true;
            }
            c.result = range;
        }
        self.result = new;
    }

    /// Index of the next or previous change after/before chunk `from` (or from the top),
    /// optionally only unresolved conflicts.
    pub fn step(&self, from: Option<usize>, forward: bool, conflicts_only: bool) -> Option<usize> {
        let wanted = |c: &ChunkState| {
            if conflicts_only { c.kind() == ChunkKind::Conflict && !c.resolved() } else { c.is_change() }
        };
        let n = self.chunks.len();
        if forward {
            let start = from.map(|f| f + 1).unwrap_or(0);
            (start..n).find(|&i| wanted(&self.chunks[i]))
        } else {
            let end = from.unwrap_or(n);
            (0..end).rev().find(|&i| wanted(&self.chunks[i]))
        }
    }
}

/// Result text and chunk states before anything is applied: the base version.
fn initial(merge: &Merge3) -> (String, Vec<ChunkState>) {
    let chunks = merge
        .chunks
        .iter()
        .map(|c| {
            let side = |s: Side| if c.changed_by(s) { SideState::Pending } else { SideState::Unchanged };
            ChunkState {
                chunk: c.clone(),
                result: c.base.clone(),
                ours: side(Side::Ours),
                theirs: side(Side::Theirs),
                edited: false,
            }
        })
        .collect();
    (merge.base.clone(), chunks)
}

/// Where the old line boundary `p` lands after an edit described by `ops`. Lines inserted at
/// `p`, or a replaced region that straddles it, go after the boundary when `to_later`, else
/// before it.
fn map_boundary(ops: &[DiffOp], p: usize, to_later: bool, new_len: usize) -> usize {
    for op in ops {
        let (oi, ol, ni, nl) = match *op {
            DiffOp::Equal { old_index, new_index, len } => (old_index, len, new_index, len),
            DiffOp::Delete { old_index, old_len, new_index } => (old_index, old_len, new_index, 0),
            DiffOp::Insert { old_index, new_index, new_len } => (old_index, 0, new_index, new_len),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => (old_index, old_len, new_index, new_len),
        };
        if p < oi {
            return ni;
        }
        if ol == 0 {
            if p == oi && to_later {
                return ni;
            }
            continue;
        }
        if p < oi + ol {
            return match op {
                DiffOp::Equal { .. } => ni + (p - oi),
                _ if p == oi || to_later => ni,
                _ => ni + nl,
            };
        }
    }
    new_len
}

#[cfg(test)]
mod tests {
    use super::*;

    /// base, ours and theirs with: a conflict (line 2), an ours-only change (line 4), a
    /// theirs-only change (line 6) and an identical change (line 8).
    fn state() -> MergeState {
        let base = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let ours = "1\n2-ours\n3\n4-ours\n5\n6\n7\n8-both\n9\n";
        let theirs = "1\n2-theirs\n3\n4\n5\n6-theirs\n7\n8-both\n9\n";
        MergeState::new(Merge3::new(base, ours, theirs))
    }

    fn changes(s: &MergeState) -> Vec<usize> {
        s.chunks.iter().enumerate().filter(|(_, c)| c.is_change()).map(|(i, _)| i).collect()
    }

    /// Checks that chunk ranges cover the result exactly, in order.
    fn assert_partition(s: &MergeState) {
        let mut pos = 0;
        for c in &s.chunks {
            assert_eq!(c.result.start, pos, "{:?}", s.chunks);
            pos = c.result.end;
        }
        assert_eq!(pos, split_lines(&s.result).len());
    }

    #[test]
    fn starts_from_the_base_with_everything_pending() {
        let s = state();
        assert_eq!(s.result, s.merge.base);
        let kinds: Vec<ChunkKind> = changes(&s).iter().map(|&i| s.chunks[i].kind()).collect();
        assert_eq!(kinds, [ChunkKind::Conflict, ChunkKind::Ours, ChunkKind::Theirs, ChunkKind::Both]);
        assert_eq!((s.conflicts_left(), s.changes_left()), (1, 3));
        let ours_only = &s.chunks[changes(&s)[1]];
        assert_eq!((ours_only.ours, ours_only.theirs), (SideState::Pending, SideState::Unchanged));
        assert!(!s.unsaved());
        assert_partition(&s);
    }

    #[test]
    fn apply_and_ignore_each_side() {
        let mut s = state();
        let c = changes(&s);
        s.apply(c[1], Side::Ours, 0.0);
        s.apply(c[2], Side::Theirs, 0.0);
        assert_eq!(s.result, "1\n2\n3\n4-ours\n5\n6-theirs\n7\n8\n9\n");
        s.ignore(c[3], Side::Theirs, 0.0);
        assert_eq!(s.chunks[c[3]].ours, SideState::Ignored, "an identical change is decided once");
        assert_eq!((s.conflicts_left(), s.changes_left()), (1, 0));
        s.apply(c[0], Side::Theirs, 0.0);
        assert_eq!(s.result, "1\n2-theirs\n3\n4-ours\n5\n6-theirs\n7\n8\n9\n");
        assert_eq!(s.conflicts_left(), 1, "ours is still undecided");
        s.ignore(c[0], Side::Ours, 0.0);
        assert_eq!(s.conflicts_left(), 0);
        assert!(s.unsaved());
        assert_partition(&s);
    }

    #[test]
    fn applying_both_sides_of_a_conflict_keeps_both_in_order_applied() {
        let mut s = state();
        let c = changes(&s)[0];
        s.apply(c, Side::Theirs, 0.0);
        s.apply(c, Side::Ours, 0.0);
        assert!(s.result.starts_with("1\n2-theirs\n2-ours\n3\n"));
        assert_eq!(s.chunks[c].result, 1..3);
        assert!(s.chunks[c].resolved());
        // applying again does nothing
        s.apply(c, Side::Ours, 0.0);
        assert!(s.result.starts_with("1\n2-theirs\n2-ours\n3\n"));
        assert_partition(&s);
    }

    #[test]
    fn apply_non_conflicting_is_one_undo_step() {
        let mut s = state();
        s.apply_non_conflicting(0.0);
        assert_eq!(s.result, s.merge.auto_merge());
        assert_eq!((s.conflicts_left(), s.changes_left()), (1, 0));
        s.undo();
        assert_eq!(s.result, s.merge.base);
        assert_eq!(s.changes_left(), 3);
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(s.result, s.merge.auto_merge());
    }

    #[test]
    fn taking_all_from_one_side_gives_that_version() {
        for side in [Side::Ours, Side::Theirs] {
            let mut s = state();
            let c = changes(&s);
            s.apply(c[2], Side::Theirs, 0.0); // overridden below
            s.take_all(side, 0.0);
            let want = if side == Side::Ours { &s.merge.ours } else { &s.merge.theirs };
            assert_eq!(&s.result, want);
            assert_eq!((s.conflicts_left(), s.changes_left()), (0, 0));
            assert_partition(&s);
            // and chunk ranges match that side's lines
            for ch in &s.chunks {
                assert_eq!(ch.result, ch.chunk.range(side));
            }
        }
    }

    #[test]
    fn reset_undo_and_redo() {
        let mut s = state();
        let c = changes(&s);
        s.apply(c[1], Side::Ours, 0.0);
        s.reset(0.0);
        assert_eq!(s.result, s.merge.base);
        assert_eq!(s.changes_left(), 3);
        s.undo();
        assert!(s.result.contains("4-ours"));
        s.undo();
        assert_eq!(s.result, s.merge.base);
        assert!(!s.can_undo() && s.can_redo());
        s.redo();
        assert!(s.result.contains("4-ours"));
        // a new action clears redo
        s.apply(c[2], Side::Theirs, 0.0);
        assert!(!s.can_redo());
    }

    #[test]
    fn free_edits_move_chunks_and_mark_the_ones_touched() {
        let mut s = state();
        let c = changes(&s);
        // insert a line at the top, inside unchanged text
        s.edited(format!("0\n{}", s.result), 0.0);
        assert_eq!(s.chunks[c[0]].result, 2..3);
        assert!(!s.chunks[c[0]].edited);
        assert!(s.chunks[0].edited, "the unchanged chunk at the top was edited");
        assert_partition(&s);

        // edit the conflict's line
        let text = s.result.replace("\n2\n", "\n2-mine\n");
        s.edited(text, 5.0);
        assert!(s.chunks[c[0]].edited);
        assert_eq!(s.chunks[c[0]].result, 2..3);
        // applying after an edit replaces the chunk's current lines
        s.apply(c[0], Side::Ours, 6.0);
        assert!(s.result.contains("\n2-ours\n") && !s.result.contains("2-mine"));
        assert_partition(&s);

        // lines added right after a changed chunk belong to it
        let text = s.result.replace("\n4\n", "\n4\nextra\n");
        s.edited(text, 7.0);
        let ours_only = &s.chunks[c[1]];
        assert!(ours_only.edited);
        assert_eq!(split_lines(&s.result)[ours_only.result.clone()], ["4\n", "extra\n"]);
        assert_partition(&s);

        // deleting everything leaves empty ranges, still in order
        s.edited(String::new(), 8.0);
        assert!(s.chunks.iter().all(|c| c.result.is_empty()));
    }

    #[test]
    fn typing_groups_into_one_undo_step_until_a_pause() {
        let mut s = state();
        let base = s.result.clone();
        s.edited(format!("a{base}"), 0.0);
        s.edited(format!("ab{base}"), 0.5);
        s.edited(format!("abc{base}"), 1.2);
        s.edited(format!("abcd{base}"), 5.0);
        s.undo();
        assert_eq!(s.result, format!("abc{base}"));
        s.undo();
        assert_eq!(s.result, base);
    }

    #[test]
    fn line_endings_and_final_newlines() {
        // CRLF files keep CRLF when lines are added
        let mut s = MergeState::new(Merge3::new("a\r\nb\r\nc", "a\r\nB1\r\nc", "a\r\nB2\r\nc"));
        let c = changes(&s)[0];
        s.apply(c, Side::Ours, 0.0);
        s.apply(c, Side::Theirs, 0.0);
        assert_eq!(s.result, "a\r\nB1\r\nB2\r\nc");

        // a last line without newline gets one when the other side is appended after it
        let mut s = MergeState::new(Merge3::new("a\nb", "a\nX", "a\nY"));
        let c = changes(&s)[0];
        s.apply(c, Side::Ours, 0.0);
        s.apply(c, Side::Theirs, 0.0);
        assert_eq!(s.result, "a\nX\nY");
    }

    #[test]
    fn navigation_through_changes_and_conflicts() {
        let mut s = state();
        let c = changes(&s);
        assert_eq!(s.step(None, true, false), Some(c[0]));
        assert_eq!(s.step(Some(c[0]), true, false), Some(c[1]));
        assert_eq!(s.step(Some(c[3]), true, false), None);
        assert_eq!(s.step(None, false, false), Some(c[3]));
        assert_eq!(s.step(Some(c[1]), false, false), Some(c[0]));
        assert_eq!(s.step(None, true, true), Some(c[0]));
        assert_eq!(s.step(Some(c[0]), true, true), None);
        s.ignore(c[0], Side::Ours, 0.0);
        s.ignore(c[0], Side::Theirs, 0.0);
        assert_eq!(s.step(None, true, true), None, "resolved conflicts are skipped");
    }

    #[test]
    fn random_actions_and_edits_keep_chunks_covering_the_result() {
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % n.max(1)
        };
        let mut s = state();
        for step in 0..2000 {
            let now = step as f64 * 2.0;
            let n = s.chunks.len();
            match rnd(7) {
                0 => s.apply(rnd(n), Side::Ours, now),
                1 => s.apply(rnd(n), Side::Theirs, now),
                2 => s.ignore(rnd(n), if rnd(2) == 0 { Side::Ours } else { Side::Theirs }, now),
                3 | 4 => {
                    let mut lines: Vec<String> = split_lines(&s.result).iter().map(|l| l.to_string()).collect();
                    let at = rnd(lines.len() + 1);
                    if rnd(2) == 0 || lines.is_empty() {
                        lines.insert(at, format!("typed{step}\n"));
                    } else {
                        lines.remove(at.min(lines.len() - 1));
                    }
                    s.edited(lines.concat(), now);
                }
                5 => s.undo(),
                _ => s.redo(),
            }
            assert_partition(&s);
            if step % 500 == 499 {
                s.reset(now);
            }
        }
    }

    #[test]
    fn saving_tracks_unsaved_changes() {
        let mut s = state();
        s.apply(changes(&s)[1], Side::Ours, 0.0);
        assert!(s.unsaved());
        s.mark_saved();
        assert!(!s.unsaved());
        s.undo();
        assert!(s.unsaved());
    }
}
