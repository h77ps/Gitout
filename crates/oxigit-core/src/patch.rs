//! Builds partial patches for staging, unstaging and discarding hunks or lines.

use std::collections::BTreeSet;
use std::fmt::Write;

use crate::model::{ChangeKind, FileDiff, LineKind};
use crate::ops::Op;

/// What to do with the selected lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchMode {
    /// Apply unstaged changes to the index (diff = index -> workdir).
    Stage,
    /// Remove staged changes from the index (diff = HEAD -> index).
    Unstage,
    /// Revert unstaged changes in the working tree (diff = index -> workdir).
    Discard,
}

impl PatchMode {
    fn reverse(self) -> bool {
        !matches!(self, PatchMode::Stage)
    }
}

/// True if this diff supports hunk/line level operations (otherwise only whole-file).
pub fn supports_partial(diff: &FileDiff) -> bool {
    !diff.binary && !diff.truncated && matches!(diff.kind, ChangeKind::Modified | ChangeKind::Renamed)
}

/// Builds a unified diff containing only the selected `(hunk, line)` changes.
///
/// Unselected changes are turned into context or dropped, depending on whether
/// the patch will be applied forwards or in reverse. Returns `None` if no
/// changed line is selected.
pub fn build_patch(diff: &FileDiff, selected: &BTreeSet<(usize, usize)>, reverse: bool) -> Option<String> {
    let old_path = diff.old_path.as_deref().unwrap_or(&diff.path);
    let mut body = String::new();
    let mut delta: i64 = 0; // (+lines - -lines) of hunks emitted so far
    let mut any = false;

    for (hi, hunk) in diff.hunks.iter().enumerate() {
        let mut lines: Vec<(char, &str, bool)> = Vec::new();
        let mut has_change = false;
        for (li, line) in hunk.lines.iter().enumerate() {
            let sel = selected.contains(&(hi, li));
            let entry = match (line.kind, sel, reverse) {
                (LineKind::Context, _, _) => Some(' '),
                (LineKind::Added, true, _) => Some('+'),
                (LineKind::Removed, true, _) => Some('-'),
                (LineKind::Added, false, false) => None,
                (LineKind::Added, false, true) => Some(' '),
                (LineKind::Removed, false, false) => Some(' '),
                (LineKind::Removed, false, true) => None,
            };
            if let Some(c) = entry {
                has_change |= c != ' ';
                lines.push((c, &line.content, line.no_newline));
            }
        }
        if !has_change {
            continue;
        }
        any = true;
        let old_count = lines.iter().filter(|l| l.0 != '+').count() as i64;
        let new_count = lines.iter().filter(|l| l.0 != '-').count() as i64;
        let (old_start, new_start) = if reverse {
            let n = hunk.new_start as i64;
            (n - delta, n)
        } else {
            let o = hunk.old_start as i64;
            (o, o + delta)
        };
        delta += new_count - old_count;
        let _ = writeln!(body, "@@ -{},{} +{},{} @@", old_start.max(0), old_count, new_start.max(0), new_count);
        for (c, content, no_nl) in lines {
            let _ = writeln!(body, "{c}{content}");
            if no_nl {
                body.push_str("\\ No newline at end of file\n");
            }
        }
    }
    if !any {
        return None;
    }
    let mut out = String::new();
    let _ = writeln!(out, "diff --git a/{old_path} b/{}", diff.path);
    let _ = writeln!(out, "--- a/{old_path}");
    let _ = writeln!(out, "+++ b/{}", diff.path);
    out.push_str(&body);
    Some(out)
}

fn file_op(diff: &FileDiff, mode: PatchMode) -> Op {
    let paths = vec![diff.path.clone()];
    match mode {
        PatchMode::Stage => Op::Stage { paths },
        PatchMode::Unstage => Op::Unstage { paths },
        PatchMode::Discard => Op::Discard { paths },
    }
}

/// Operation applying the selected lines; falls back to a whole-file
/// operation for diffs that don't support partial patches.
pub fn selection_op(diff: &FileDiff, selected: &BTreeSet<(usize, usize)>, mode: PatchMode) -> Option<Op> {
    if !supports_partial(diff) {
        return if selected.is_empty() { None } else { Some(file_op(diff, mode)) };
    }
    let patch = build_patch(diff, selected, mode.reverse())?;
    Some(Op::ApplyPatch { patch, cached: mode != PatchMode::Discard, reverse: mode.reverse() })
}

/// Operation applying a whole hunk.
pub fn hunk_op(diff: &FileDiff, hunk: usize, mode: PatchMode) -> Option<Op> {
    if !supports_partial(diff) {
        return Some(file_op(diff, mode));
    }
    let h = diff.hunks.get(hunk)?;
    let selected: BTreeSet<_> =
        h.lines.iter().enumerate().filter(|(_, l)| l.kind != LineKind::Context).map(|(i, _)| (hunk, i)).collect();
    selection_op(diff, &selected, mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DiffLine, Hunk};

    fn line(kind: LineKind, n: (Option<u32>, Option<u32>), c: &str) -> DiffLine {
        DiffLine { kind, old_lineno: n.0, new_lineno: n.1, content: c.into(), no_newline: false }
    }

    fn sample() -> FileDiff {
        FileDiff {
            path: "f".into(),
            old_path: None,
            kind: ChangeKind::Modified,
            binary: false,
            truncated: false,
            hunks: vec![Hunk {
                header: "@@ -1,3 +1,3 @@".into(),
                old_start: 1,
                old_lines: 3,
                new_start: 1,
                new_lines: 3,
                lines: vec![
                    line(LineKind::Context, (Some(1), Some(1)), "a"),
                    line(LineKind::Removed, (Some(2), None), "b"),
                    line(LineKind::Added, (None, Some(2)), "B"),
                    line(LineKind::Context, (Some(3), Some(3)), "c"),
                ],
            }],
        }
    }

    #[test]
    fn forward_only_addition() {
        let p = build_patch(&sample(), &[(0, 2)].into(), false).unwrap();
        assert!(p.ends_with("@@ -1,3 +1,4 @@\n a\n b\n+B\n c\n"), "{p}");
    }

    #[test]
    fn reverse_only_removal() {
        let p = build_patch(&sample(), &[(0, 1)].into(), true).unwrap();
        assert!(p.ends_with("@@ -1,4 +1,3 @@\n a\n-b\n B\n c\n"), "{p}");
    }

    #[test]
    fn nothing_selected() {
        assert!(build_patch(&sample(), &BTreeSet::new(), false).is_none());
    }

    #[test]
    fn binary_falls_back_to_file_op() {
        let mut d = sample();
        d.binary = true;
        assert!(matches!(hunk_op(&d, 0, PatchMode::Stage), Some(Op::Stage { .. })));
    }
}
