mod common;

use std::collections::BTreeSet;

use common::*;
use gitout_core::model::LineKind;
use gitout_core::patch::{PatchMode, hunk_op, selection_op};

/// Whole-line edit: replace the line equal to `from` with `to` (empty `to` deletes it).
trait Ed {
    fn ed(&self, from: &str, to: &str) -> String;
}

impl Ed for str {
    fn ed(&self, from: &str, to: &str) -> String {
        let mut out = String::new();
        for l in self.lines() {
            if l == from {
                if !to.is_empty() {
                    out.push_str(to);
                    out.push('\n');
                }
            } else {
                out.push_str(l);
                out.push('\n');
            }
        }
        out
    }
}

const BASE: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n16\n17\n18\n19\n20\n";

fn setup() -> TestRepo {
    let t = TestRepo::new();
    t.commit_file("f.txt", BASE, "f");
    t
}

/// Index of the changed lines in a hunk matching the given content.
fn line_idx(d: &gitout_core::model::FileDiff, hunk: usize, kind: LineKind, content: &str) -> (usize, usize) {
    let i = d.hunks[hunk]
        .lines
        .iter()
        .position(|l| l.kind == kind && l.content == content)
        .unwrap_or_else(|| panic!("line {content} not found"));
    (hunk, i)
}

#[test]
fn stage_one_hunk_of_two() {
    let t = setup();
    let modified = BASE.ed("2", "two").ed("18", "eighteen");
    t.write("f.txt", &modified);
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    assert_eq!(d.hunks.len(), 2);
    t.run(hunk_op(&d, 1, PatchMode::Stage).unwrap());
    assert_eq!(t.index_content("f.txt") + "\n", BASE.ed("18", "eighteen"));
    assert_eq!(t.read("f.txt"), modified);
}

#[test]
fn stage_selected_lines_only() {
    let t = setup();
    // Replace 5 with A, add B after 6
    let modified = BASE.ed("5", "A").ed("6", "6\nB");
    t.write("f.txt", &modified);
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    assert_eq!(d.hunks.len(), 1);
    // select only the added "B"
    let sel: BTreeSet<_> = [line_idx(&d, 0, LineKind::Added, "B")].into();
    t.run(selection_op(&d, &sel, PatchMode::Stage).unwrap());
    assert_eq!(t.index_content("f.txt") + "\n", BASE.ed("6", "6\nB"));

    // now stage the removal of 5 only (not the A)
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    let sel: BTreeSet<_> = [line_idx(&d, 0, LineKind::Removed, "5")].into();
    t.run(selection_op(&d, &sel, PatchMode::Stage).unwrap());
    assert_eq!(t.index_content("f.txt") + "\n", BASE.ed("5", "").ed("6", "6\nB"));
    assert_eq!(t.read("f.txt"), modified);
}

#[test]
fn unstage_selected_lines() {
    let t = setup();
    let modified = BASE.ed("3", "C").ed("4", "4\nD");
    t.write("f.txt", &modified);
    t.git(&["add", "f.txt"]);
    let d = t.repo.diff_staged("f.txt", 3).unwrap().unwrap();
    // unstage the "D" addition only
    let sel: BTreeSet<_> = [line_idx(&d, 0, LineKind::Added, "D")].into();
    t.run(selection_op(&d, &sel, PatchMode::Unstage).unwrap());
    assert_eq!(t.index_content("f.txt") + "\n", BASE.ed("3", "C"));
    assert_eq!(t.read("f.txt"), modified);

    // unstage the removal of "3" but keep "C" staged
    let d = t.repo.diff_staged("f.txt", 3).unwrap().unwrap();
    let sel: BTreeSet<_> = [line_idx(&d, 0, LineKind::Removed, "3")].into();
    t.run(selection_op(&d, &sel, PatchMode::Unstage).unwrap());
    assert_eq!(t.index_content("f.txt") + "\n", BASE.ed("3", "3\nC"));
}

#[test]
fn discard_selected_lines_in_workdir() {
    let t = setup();
    let modified = BASE.ed("10", "X").ed("11", "11\nY");
    t.write("f.txt", &modified);
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    let sel: BTreeSet<_> = [line_idx(&d, 0, LineKind::Added, "Y")].into();
    t.run(selection_op(&d, &sel, PatchMode::Discard).unwrap());
    assert_eq!(t.read("f.txt"), BASE.ed("10", "X"));
}

#[test]
fn unstage_and_discard_whole_hunk() {
    let t = setup();
    let modified = BASE.ed("1", "one").ed("20", "twenty");
    t.write("f.txt", &modified);
    t.git(&["add", "f.txt"]);
    let d = t.repo.diff_staged("f.txt", 3).unwrap().unwrap();
    t.run(hunk_op(&d, 0, PatchMode::Unstage).unwrap());
    assert_eq!(t.index_content("f.txt") + "\n", BASE.ed("20", "twenty"));

    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    assert_eq!(d.hunks.len(), 1);
    t.run(hunk_op(&d, 0, PatchMode::Discard).unwrap());
    assert_eq!(t.read("f.txt"), BASE.ed("20", "twenty"));
}

#[test]
fn empty_selection_gives_no_op() {
    let t = setup();
    t.write("f.txt", &BASE.ed("1", "one"));
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    assert!(selection_op(&d, &BTreeSet::new(), PatchMode::Stage).is_none());
    // selecting only a context line is also nothing
    let sel: BTreeSet<_> = [line_idx(&d, 0, LineKind::Context, "2")].into();
    assert!(selection_op(&d, &sel, PatchMode::Stage).is_none());
}

#[test]
fn stage_lines_with_missing_newline_at_eof() {
    let t = TestRepo::new();
    t.commit_file("f.txt", "a\nb", "f");
    t.write("f.txt", "a\nb\nc");
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    t.run(hunk_op(&d, 0, PatchMode::Stage).unwrap());
    assert_eq!(t.git(&["show", ":f.txt"]), "a\nb\nc");
    assert!(t.repo.diff_unstaged("f.txt", 3).unwrap().is_none());
}

#[test]
fn stage_lines_in_second_hunk_after_partial_first() {
    let t = setup();
    let modified = BASE.ed("2", "2\nnew-a\nnew-b").ed("17", "17\nnew-c");
    t.write("f.txt", &modified);
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    assert_eq!(d.hunks.len(), 2);
    let sel: BTreeSet<_> =
        [line_idx(&d, 0, LineKind::Added, "new-b"), line_idx(&d, 1, LineKind::Added, "new-c")].into();
    t.run(selection_op(&d, &sel, PatchMode::Stage).unwrap());
    assert_eq!(t.index_content("f.txt") + "\n", BASE.ed("2", "2\nnew-b").ed("17", "17\nnew-c"));
}
