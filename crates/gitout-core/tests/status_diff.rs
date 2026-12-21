mod common;

use common::*;
use gitout_core::model::{ChangeKind, LineKind, RepoState};
use gitout_core::{Op, git_version};

#[test]
fn git_is_available() {
    let v = git_version().unwrap();
    assert!(v.starts_with("git version"), "{v}");
}

#[test]
fn open_discovers_from_subdir() {
    let t = TestRepo::new();
    t.write("sub/dir/f.txt", "x");
    let r = gitout_core::Repo::open(&t.path().join("sub/dir")).unwrap();
    assert_eq!(r.workdir().canonicalize().unwrap(), t.path().canonicalize().unwrap());
}

#[test]
fn open_fails_outside_repo() {
    let d = tempfile::TempDir::new().unwrap();
    assert!(gitout_core::Repo::open(d.path()).is_err());
}

#[test]
fn status_reports_all_kinds() {
    let t = TestRepo::new();
    t.commit_file("del.txt", "d\n", "add del");
    t.commit_file("mod.txt", "m\n", "add mod");
    t.write("new.txt", "n\n");
    t.write("mod.txt", "m2\n");
    std::fs::remove_file(t.path().join("del.txt")).unwrap();
    t.write("staged.txt", "s\n");
    t.git(&["add", "staged.txt"]);

    let st = t.repo.status().unwrap();
    let find = |v: &Vec<gitout_core::model::StatusEntry>, p: &str| v.iter().find(|e| e.path == p).map(|e| e.kind);
    assert_eq!(find(&st.unstaged, "new.txt"), Some(ChangeKind::Untracked));
    assert_eq!(find(&st.unstaged, "mod.txt"), Some(ChangeKind::Modified));
    assert_eq!(find(&st.unstaged, "del.txt"), Some(ChangeKind::Deleted));
    assert_eq!(find(&st.staged, "staged.txt"), Some(ChangeKind::Added));
    assert!(st.conflicted.is_empty());
    assert!(!st.is_clean());
}

#[test]
fn status_staged_rename() {
    let t = TestRepo::new();
    t.commit_file("a.txt", "line1\nline2\nline3\nline4\n", "a");
    t.git(&["mv", "a.txt", "b.txt"]);
    let st = t.repo.status().unwrap();
    let e = st.staged.iter().find(|e| e.path == "b.txt").unwrap();
    assert_eq!(e.kind, ChangeKind::Renamed);
    assert_eq!(e.old_path.as_deref(), Some("a.txt"));
}

#[test]
fn status_untracked_in_subdirectories_is_recursive() {
    let t = TestRepo::new();
    t.write("dir/a.txt", "a");
    t.write("dir/b.txt", "b");
    let st = t.repo.status().unwrap();
    let paths: Vec<_> = st.unstaged.iter().map(|e| e.path.as_str()).collect();
    assert!(paths.contains(&"dir/a.txt") && paths.contains(&"dir/b.txt"), "{paths:?}");
}

#[test]
fn stage_unstage_discard_files() {
    let t = TestRepo::new();
    t.write("README.md", "changed\n");
    t.write("new.txt", "new\n");
    t.run(Op::Stage { paths: vec![s("README.md"), s("new.txt")] });
    let st = t.repo.status().unwrap();
    assert_eq!(st.staged.len(), 2);
    assert!(st.unstaged.is_empty());

    t.run(Op::Unstage { paths: vec![s("README.md")] });
    let st = t.repo.status().unwrap();
    assert_eq!(st.staged.len(), 1);
    assert_eq!(st.unstaged.len(), 1);

    t.run(Op::Discard { paths: vec![s("README.md")] });
    assert_eq!(t.read("README.md"), "hello\n");

    t.run(Op::UnstageAll);
    t.run(Op::Discard { paths: vec![s("new.txt")] });
    assert!(!t.exists("new.txt"));
    assert!(t.repo.status().unwrap().is_clean());
}

#[test]
fn stage_deleted_file_and_stage_all() {
    let t = TestRepo::new();
    t.commit_file("x.txt", "x\n", "x");
    std::fs::remove_file(t.path().join("x.txt")).unwrap();
    t.write("y.txt", "y\n");
    t.run(Op::StageAll);
    let st = t.repo.status().unwrap();
    assert!(st.unstaged.is_empty());
    assert_eq!(st.staged.len(), 2);
}

#[test]
fn unstage_works_on_unborn_head() {
    let t = TestRepo::empty();
    t.write("a.txt", "a\n");
    t.run(Op::Stage { paths: vec![s("a.txt")] });
    assert_eq!(t.repo.status().unwrap().staged.len(), 1);
    t.run(Op::Unstage { paths: vec![s("a.txt")] });
    let st = t.repo.status().unwrap();
    assert!(st.staged.is_empty());
    assert_eq!(st.unstaged[0].kind, ChangeKind::Untracked);
}

#[test]
fn unstaged_and_staged_diffs() {
    let t = TestRepo::new();
    t.commit_file("f.txt", "a\nb\nc\n", "f");
    t.write("f.txt", "a\nB\nc\n");
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    assert_eq!(d.hunks.len(), 1);
    let kinds: Vec<_> = d.hunks[0].lines.iter().map(|l| (l.kind, l.content.as_str())).collect();
    assert_eq!(
        kinds,
        vec![(LineKind::Context, "a"), (LineKind::Removed, "b"), (LineKind::Added, "B"), (LineKind::Context, "c"),]
    );
    assert_eq!(d.hunks[0].lines[1].old_lineno, Some(2));
    assert_eq!(d.hunks[0].lines[2].new_lineno, Some(2));
    assert!(t.repo.diff_staged("f.txt", 3).unwrap().is_none());

    t.git(&["add", "f.txt"]);
    let d = t.repo.diff_staged("f.txt", 3).unwrap().unwrap();
    assert_eq!(d.hunks.len(), 1);
    assert!(t.repo.diff_unstaged("f.txt", 3).unwrap().is_none());
}

#[test]
fn untracked_file_diff_shows_content() {
    let t = TestRepo::new();
    t.write("n.txt", "one\ntwo\n");
    let d = t.repo.diff_unstaged("n.txt", 3).unwrap().unwrap();
    assert_eq!(d.kind, ChangeKind::Untracked);
    assert_eq!(d.hunks[0].lines.len(), 2);
    assert!(d.hunks[0].lines.iter().all(|l| l.kind == LineKind::Added));
}

#[test]
fn staged_diff_on_unborn_head() {
    let t = TestRepo::empty();
    t.write("a.txt", "a\n");
    t.git(&["add", "a.txt"]);
    let d = t.repo.diff_staged("a.txt", 3).unwrap().unwrap();
    assert_eq!(d.kind, ChangeKind::Added);
}

#[test]
fn binary_diff_is_flagged() {
    let t = TestRepo::new();
    std::fs::write(t.path().join("b.bin"), [0u8, 1, 2, 0, 255]).unwrap();
    let d = t.repo.diff_unstaged("b.bin", 3).unwrap().unwrap();
    assert!(d.binary);
}

#[test]
fn no_newline_at_eof_is_tracked() {
    let t = TestRepo::new();
    t.commit_file("f.txt", "a\nb", "f");
    t.write("f.txt", "a\nc");
    let d = t.repo.diff_unstaged("f.txt", 3).unwrap().unwrap();
    let removed = d.hunks[0].lines.iter().find(|l| l.kind == LineKind::Removed).unwrap();
    assert!(removed.no_newline);
    assert_eq!(removed.content, "b");
}

#[test]
fn commit_and_amend() {
    let t = TestRepo::new();
    t.write("a.txt", "a\n");
    t.run(Op::Stage { paths: vec![s("a.txt")] });
    t.run(Op::Commit {
        message: s("add a\n\nbody"),
        amend: false,
        signoff: false,
        allow_empty: false,
        only: Vec::new(),
    });
    assert_eq!(t.log_subjects(), vec!["add a", "initial"]);
    let info = t.repo.commit_info("HEAD").unwrap();
    assert_eq!(info.summary, "add a");
    assert!(info.message.contains("body"));

    t.run(Op::Commit {
        message: s("add a (amended)"),
        amend: true,
        signoff: true,
        allow_empty: false,
        only: Vec::new(),
    });
    assert_eq!(t.log_subjects(), vec!["add a (amended)", "initial"]);
    assert!(t.git(&["log", "-1", "--format=%B"]).contains("Signed-off-by: Test User"));
}

#[test]
fn commit_with_nothing_staged_fails() {
    let t = TestRepo::new();
    let err =
        t.run_err(Op::Commit { message: s("x"), amend: false, signoff: false, allow_empty: false, only: Vec::new() });
    assert!(!err.is_empty());
}

#[test]
fn first_commit_on_unborn() {
    let t = TestRepo::empty();
    assert!(t.repo.head().unwrap().unborn);
    t.write("a.txt", "a\n");
    t.run(Op::Stage { paths: vec![s("a.txt")] });
    t.run(Op::Commit { message: s("first"), amend: false, signoff: false, allow_empty: false, only: Vec::new() });
    let h = t.repo.head().unwrap();
    assert!(!h.unborn);
    assert_eq!(h.branch.as_deref(), Some("main"));
}

#[test]
fn commit_files_lists_changes() {
    let t = TestRepo::new();
    t.write("a.txt", "a\n");
    t.write("README.md", "hello\nworld\n");
    t.git(&["add", "-A"]);
    t.git(&["commit", "-q", "-m", "two files"]);
    let files = t.repo.commit_diff("HEAD", 3).unwrap();
    let mut names: Vec<_> = files.iter().map(|f| (f.path.clone(), f.kind)).collect();
    names.sort();
    assert_eq!(names, vec![(s("README.md"), ChangeKind::Modified), (s("a.txt"), ChangeKind::Added)]);
    // root commit has a diff too
    let root = t.git(&["rev-list", "--max-parents=0", "HEAD"]);
    let files = t.repo.commit_diff(&root, 3).unwrap();
    assert_eq!(files.len(), 1);
}

#[test]
fn checkout_file_at_revision() {
    let t = TestRepo::new();
    let first = t.head();
    t.commit_file("README.md", "changed\n", "change");
    t.run(Op::CheckoutFileAt { rev: first, path: s("README.md") });
    assert_eq!(t.read("README.md"), "hello\n");
}

#[test]
fn snapshot_is_consistent() {
    let t = TestRepo::new();
    let snap = t.repo.snapshot().unwrap();
    assert_eq!(snap.head.branch.as_deref(), Some("main"));
    assert_eq!(snap.state, RepoState::Clean);
    assert_eq!(snap.branches.len(), 1);
    assert!(snap.branches[0].is_head);
    assert_eq!(snap.worktrees.len(), 1);
    assert!(snap.worktrees[0].is_current);
}
