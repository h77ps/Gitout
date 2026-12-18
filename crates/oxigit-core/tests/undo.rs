//! Undo: ops run through the journal can be reversed, back to exactly the state before them.

mod common;

use common::*;
use oxigit_core::Op;
use oxigit_core::model::{MergeMode, PushForce, ResetMode};
use oxigit_core::undo::UndoJournal;

/// Everything undo should restore: refs, HEAD, the index, and the files (staged, unstaged, untracked).
fn snap(t: &TestRepo) -> String {
    let head =
        std::process::Command::new("git").args(["symbolic-ref", "-q", "HEAD"]).current_dir(t.path()).output().unwrap();
    let head = if head.status.success() { String::from_utf8_lossy(&head.stdout).trim().to_string() } else { t.head() };
    [
        format!("HEAD {head}"),
        t.git(&["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads", "refs/tags"]),
        format!("HEAD commit {}", t.head()),
        format!("index {}", t.git(&["write-tree"])),
        t.git(&["status", "--porcelain", "-uall"]),
        t.git(&["diff"]),
    ]
    .join("\n")
}

fn run(t: &TestRepo, j: &mut UndoJournal, op: Op) -> String {
    let label = op.label();
    j.run(&t.repo, &op, &mut |_| {}).unwrap_or_else(|e| panic!("op {label} failed: {e}"))
}

/// Undoes the newest entry, checking first as the app does.
fn undo(t: &TestRepo, j: &mut UndoJournal) {
    let entry = j.top().cloned().expect("something to undo");
    t.repo.undo_check(&entry).unwrap_or_else(|e| panic!("undo of {} refused: {e}", entry.label));
    run(t, j, Op::Undo { entry: Box::new(entry) });
}

/// Why undoing the newest entry is refused.
fn refusal(t: &TestRepo, j: &UndoJournal) -> String {
    t.repo.undo_check(j.top().expect("something to undo")).expect_err("should refuse")
}

fn commit_op(message: &str, amend: bool) -> Op {
    Op::Commit { message: message.into(), amend, signoff: false, allow_empty: false }
}

/// main: initial, a; feature (from initial): f1, f2. Checked out: main.
fn two_branches() -> TestRepo {
    let t = TestRepo::new();
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("f1.txt", "f1\n", "f1");
    t.commit_file("f2.txt", "f2\n", "f2");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("a.txt", "a\n", "a");
    t
}

#[test]
fn undo_commit_puts_the_changes_back_staged() {
    let t = TestRepo::new();
    let mut j = UndoJournal::default();
    t.write("new.txt", "new\n");
    t.git(&["add", "new.txt"]);
    t.write("README.md", "unstaged edit\n");
    let before = snap(&t);
    run(&t, &mut j, commit_op("add new", false));
    assert_eq!(j.top().unwrap().label, "Commit");
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
    assert!(j.top().is_none(), "the undone entry is gone");
}

#[test]
fn undo_amend_brings_back_the_original_commit() {
    let t = TestRepo::new();
    let mut j = UndoJournal::default();
    t.commit_file("a.txt", "a\n", "a");
    t.write("a.txt", "a amended\n");
    t.git(&["add", "a.txt"]);
    let before = snap(&t);
    run(&t, &mut j, commit_op("a, amended", true));
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
    assert_eq!(t.log_subjects()[0], "a");
}

#[test]
fn undo_uncommit_commits_again() {
    let t = TestRepo::new();
    let mut j = UndoJournal::default();
    let a = t.commit_file("a.txt", "a\n", "a");
    let before = snap(&t);
    run(&t, &mut j, Op::Uncommit { commit: a });
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
}

#[test]
fn undo_merge_commit_and_fast_forward_keeping_unrelated_local_changes() {
    let t = two_branches();
    let mut j = UndoJournal::default();
    t.write("README.md", "local edit\n");
    let before = snap(&t);
    run(&t, &mut j, Op::Merge { target: s("feature"), mode: MergeMode::NoFastForward });
    assert!(t.exists("f1.txt"));
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
    assert!(!t.exists("f1.txt"), "merged files are gone again");

    t.git(&["checkout", "-q", "-b", "behind", "HEAD~1"]);
    let before = snap(&t);
    run(&t, &mut j, Op::Merge { target: s("feature"), mode: MergeMode::FastForwardOnly });
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
}

#[test]
fn a_merge_finished_after_conflicts_undoes_as_one_step() {
    let t = TestRepo::new();
    let mut j = UndoJournal::default();
    t.git(&["checkout", "-q", "-b", "other"]);
    t.commit_file("README.md", "theirs\n", "theirs");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("README.md", "ours\n", "ours");
    let before = snap(&t);

    let merge = Op::Merge { target: s("other"), mode: MergeMode::Default };
    assert!(j.run(&t.repo, &merge, &mut |_| {}).is_err(), "stops on the conflict");
    assert!(j.top().is_none(), "nothing to undo while it is in progress");
    t.write("README.md", "both\n");
    run(&t, &mut j, Op::MarkResolved { paths: vec![s("README.md")] });
    // the Changes view commits a merge with Op::Commit
    run(&t, &mut j, commit_op("Merge other", false));
    assert_eq!(j.top().unwrap().label, merge.label());
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
    assert!(j.top().is_none(), "the resolve and the commit were part of the merge");

    // aborted: nothing recorded
    assert!(j.run(&t.repo, &merge, &mut |_| {}).is_err());
    run(&t, &mut j, Op::Abort);
    assert!(j.top().is_none());
    assert_eq!(snap(&t), before);
}

#[test]
fn undo_rebase_squash_and_revert() {
    let t = two_branches();
    let mut j = UndoJournal::default();
    t.git(&["checkout", "-q", "feature"]);
    let before = snap(&t);
    run(&t, &mut j, Op::Rebase { onto: s("main"), autostash: true });
    let rebased = snap(&t);
    let tip = t.head();
    let ids = [t.git(&["rev-parse", "HEAD~1"]), tip.clone()];
    run(&t, &mut j, Op::Squash { commits: ids.to_vec(), message: s("f1 and f2") });
    run(&t, &mut j, Op::Revert { commit: t.head() });

    // newest first
    undo(&t, &mut j);
    undo(&t, &mut j);
    assert_eq!(snap(&t), rebased);
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
}

#[test]
fn undo_cherry_pick() {
    let t = two_branches();
    let mut j = UndoJournal::default();
    let f1 = t.git(&["rev-parse", "feature~1"]);
    let before = snap(&t);
    run(&t, &mut j, Op::CherryPick { commits: vec![f1] });
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
}

#[test]
fn undo_soft_and_mixed_reset() {
    let t = two_branches();
    let mut j = UndoJournal::default();
    t.write("staged.txt", "staged\n");
    t.git(&["add", "staged.txt"]);
    t.write("README.md", "unstaged\n");
    let before = snap(&t);
    run(&t, &mut j, Op::Reset { target: s("HEAD~1"), mode: ResetMode::Soft });
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
    run(&t, &mut j, Op::Reset { target: s("HEAD~1"), mode: ResetMode::Mixed });
    assert!(!t.git(&["status", "--porcelain"]).contains("A  staged.txt"), "mixed unstages");
    undo(&t, &mut j);
    assert_eq!(snap(&t), before, "the index comes back too");
}

#[test]
fn undo_pull() {
    let t = TestRepo::new();
    let mut j = UndoJournal::default();
    let remote = bare_remote();
    let url = remote.path().to_string_lossy().into_owned();
    t.run(Op::AddRemote { name: s("origin"), url: url.clone() });
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: true, force: PushForce::No });
    let other = tempfile::TempDir::new().unwrap();
    git_in(other.path(), &["clone", "-q", &url, "."]);
    configure(other.path());
    std::fs::write(other.path().join("theirs.txt"), "theirs\n").unwrap();
    git_in(other.path(), &["add", "."]);
    git_in(other.path(), &["commit", "-q", "-m", "theirs"]);
    git_in(other.path(), &["push", "-q"]);

    let before = snap(&t);
    run(&t, &mut j, Op::Pull { rebase: false });
    assert!(t.exists("theirs.txt"));
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
}

#[test]
fn ops_that_change_no_refs_are_not_recorded() {
    let t = TestRepo::new();
    let mut j = UndoJournal::default();
    t.write("x.txt", "x\n");
    run(&t, &mut j, Op::Stage { paths: vec![s("x.txt")] });
    run(&t, &mut j, Op::CreateBranch { name: s("b"), start: None, checkout: false });
    assert!(j.top().is_none(), "staging is not undone by this; branches come in step 8.2");
}

#[test]
fn undo_refuses_when_things_moved_since() {
    let t = two_branches();
    let mut j = UndoJournal::default();
    run(&t, &mut j, Op::Merge { target: s("feature"), mode: MergeMode::NoFastForward });

    let later = t.commit_file("later.txt", "later\n", "later");
    assert!(refusal(&t, &j).contains("main has 1 new commit since"), "{}", refusal(&t, &j));
    t.git(&["reset", "-q", "--hard", "HEAD~1"]);

    t.git(&["checkout", "-q", "feature"]);
    assert!(refusal(&t, &j).contains("checked out feature"), "{}", refusal(&t, &j));
    t.git(&["checkout", "-q", "main"]);

    t.git(&["checkout", "-q", "-b", "c", "feature"]);
    t.commit_file("README.md", "c\n", "c");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("README.md", "main\n", "main edit");
    let _ = std::process::Command::new("git").args(["merge", "-q", "c"]).current_dir(t.path()).output();
    assert!(refusal(&t, &j).contains("Merge in progress"), "{}", refusal(&t, &j));
    t.git(&["merge", "--abort"]);
    let _ = later;
}

#[test]
fn undo_of_mixed_reset_refuses_when_staged_changes_would_be_lost() {
    let t = two_branches();
    let mut j = UndoJournal::default();
    run(&t, &mut j, Op::Reset { target: s("HEAD~1"), mode: ResetMode::Mixed });
    t.write("new.txt", "new\n");
    t.git(&["add", "new.txt"]);
    assert!(refusal(&t, &j).contains("staged"), "{}", refusal(&t, &j));
}

#[test]
fn undo_says_which_remote_branches_already_have_the_commits() {
    let t = TestRepo::new();
    let mut j = UndoJournal::default();
    let remote = bare_remote();
    t.run(Op::AddRemote { name: s("origin"), url: remote.path().to_string_lossy().into_owned() });
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: true, force: PushForce::No });
    let a = t.commit_file("a.txt", "a\n", "a");
    let b = t.commit_file("b.txt", "b\n", "b");
    run(&t, &mut j, Op::Squash { commits: vec![a, b], message: s("a and b") });
    let plan = t.repo.undo_check(j.top().unwrap()).unwrap();
    assert!(plan.pushed_to.is_empty(), "not pushed yet");
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: false, force: PushForce::No });
    let plan = t.repo.undo_check(j.top().unwrap()).unwrap();
    assert_eq!(plan.pushed_to, ["origin/main"]);
    assert_eq!(plan.changes.len(), 1, "{:?}", plan.changes);
    assert!(plan.changes[0].starts_with("main: back to "), "{:?}", plan.changes);
}

#[test]
fn undo_never_overwrites_local_changes_to_files_it_would_put_back() {
    let t = two_branches();
    let mut j = UndoJournal::default();
    run(&t, &mut j, Op::Merge { target: s("feature"), mode: MergeMode::NoFastForward });
    t.write("f1.txt", "edited after the merge\n");
    let entry = j.top().cloned().unwrap();
    let after_edit = snap(&t);
    assert!(j.run(&t.repo, &Op::Undo { entry: Box::new(entry) }, &mut |_| {}).is_err());
    assert_eq!(snap(&t), after_edit, "nothing changed");
    assert_eq!(t.read("f1.txt"), "edited after the merge\n");
    assert!(j.top().is_some(), "still there to undo once the edit is out of the way");
}
