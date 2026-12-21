//! Committing only some files (a change group): `Op::Commit { only }` commits every change in those
//! files, staged or not, and leaves everything else as it was.

mod common;

use common::*;
use gitout_core::Op;
use gitout_core::undo::UndoJournal;

fn commit_only(message: &str, amend: bool, only: &[&str]) -> Op {
    Op::Commit {
        message: message.into(),
        amend,
        signoff: false,
        allow_empty: false,
        only: only.iter().map(|p| p.to_string()).collect(),
    }
}

/// Committed files of HEAD, as `git show --name-status` lists them.
fn head_files(t: &TestRepo) -> String {
    t.git(&["show", "--name-status", "--format=", "-M", "HEAD"])
}

/// A repo with every kind of change: `mod.txt` modified, `new.txt` untracked, `del.txt` deleted,
/// `part.txt` partly staged, `a.txt` renamed to `b.txt` (staged), and `other.txt` staged but outside
/// the group, plus `loose.txt` modified and unstaged, also outside.
fn mixed() -> TestRepo {
    let t = TestRepo::new();
    for f in ["mod.txt", "del.txt", "part.txt", "other.txt", "loose.txt"] {
        t.commit_file(f, &format!("{f}\n"), f);
    }
    t.commit_file("a.txt", "line1\nline2\nline3\nline4\n", "a");
    t.write("mod.txt", "mod changed\n");
    t.write("new.txt", "new\n");
    std::fs::remove_file(t.path().join("del.txt")).unwrap();
    t.write("part.txt", "part staged\n");
    t.git(&["add", "part.txt"]);
    t.write("part.txt", "part staged and more\n");
    t.git(&["mv", "a.txt", "b.txt"]);
    t.write("other.txt", "other staged\n");
    t.git(&["add", "other.txt"]);
    t.write("loose.txt", "loose\n");
    t
}

const GROUP: &[&str] = &["mod.txt", "new.txt", "del.txt", "part.txt", "b.txt", "a.txt"];

#[test]
fn commits_all_changes_of_the_group_and_nothing_else() {
    let t = mixed();
    t.run(commit_only("group", false, GROUP));
    assert_eq!(t.log_subjects()[0], "group");
    let files = head_files(&t);
    let mut lines: Vec<&str> = files.lines().collect();
    lines.sort();
    let mut want = ["D\tdel.txt", "M\tmod.txt", "M\tpart.txt", "A\tnew.txt", "R100\ta.txt\tb.txt"];
    want.sort();
    assert_eq!(lines, want);
    // the unstaged part of part.txt went in too
    assert_eq!(t.git(&["show", "HEAD:part.txt"]), "part staged and more");
    // outside the group nothing changed: other.txt still staged, loose.txt still unstaged
    assert_eq!(t.git(&["status", "--porcelain"]), "M loose.txt\nM  other.txt");
}

#[test]
fn amend_with_only_adds_the_group_to_the_last_commit() {
    let t = mixed();
    t.run(commit_only("first part", false, &["mod.txt"]));
    t.run(commit_only("first part, amended", true, &["new.txt"]));
    assert_eq!(t.log_subjects()[0], "first part, amended");
    let files = head_files(&t);
    assert!(files.contains("M\tmod.txt") && files.contains("A\tnew.txt"), "{files}");
    assert!(!files.contains("other.txt"), "{files}");
}

#[test]
fn refused_during_a_merge() {
    let t = TestRepo::new();
    t.commit_file("f.txt", "base\n", "base");
    t.git(&["checkout", "-q", "-b", "side"]);
    t.commit_file("f.txt", "side\n", "side");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("f.txt", "main\n", "main");
    let _ = std::process::Command::new("git").args(["merge", "side"]).current_dir(t.path()).output();
    t.write("f.txt", "resolved\n");
    t.git(&["add", "f.txt"]);
    let err = t.run_err(commit_only("merge", false, &["f.txt"]));
    assert!(err.contains("merge"), "{err}");
}

#[test]
fn undo_puts_everything_back_as_it_was() {
    let t = mixed();
    let before = [t.git(&["status", "--porcelain", "-uall"]), t.git(&["write-tree"]), t.git(&["diff"])];
    let mut j = UndoJournal::default();
    j.run(&t.repo, &commit_only("group", false, GROUP), &mut |_| {}).unwrap();
    let entry = j.top().cloned().unwrap();
    t.repo.undo_check(&entry).unwrap();
    j.run(&t.repo, &Op::Undo { entry: Box::new(entry) }, &mut |_| {}).unwrap();
    let after = [t.git(&["status", "--porcelain", "-uall"]), t.git(&["write-tree"]), t.git(&["diff"])];
    assert_eq!(after, before);
    assert_eq!(t.log_subjects()[0], "a");
}

#[test]
fn snapshot_carries_the_group_rules_file() {
    let t = TestRepo::new();
    assert_eq!(t.repo.snapshot().unwrap().group_rules, None);
    t.write(gitout_core::model::GROUP_RULES_FILE, "[Web]\nweb/\n");
    assert_eq!(t.repo.snapshot().unwrap().group_rules.as_deref(), Some("[Web]\nweb/\n"));
}
