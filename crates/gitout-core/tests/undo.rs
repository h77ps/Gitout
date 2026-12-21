//! Undo: ops run through the journal can be reversed, back to exactly the state before them.

mod common;

use common::*;
use gitout_core::Op;
use gitout_core::model::{MergeMode, PushForce, ResetMode};
use gitout_core::undo::UndoJournal;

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
    Op::Commit { message: message.into(), amend, signoff: false, allow_empty: false, only: Vec::new() }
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
    assert!(j.top().is_none(), "staging is not recorded");
    run(&t, &mut j, Op::Discard { paths: vec![s("README.md")] });
    assert!(j.top().is_none(), "a discard that changed nothing is not recorded");
    run(&t, &mut j, Op::CreateBranch { name: s("b"), start: None, checkout: false });
    assert_eq!(j.top().unwrap().label, "Create branch b");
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

// --- step 8.2: branches, tags, checkout, stash ---

/// `snap` plus the stash list and upstream config.
fn snap_all(t: &TestRepo) -> String {
    let stash = std::process::Command::new("git")
        .args(["stash", "list", "--format=%H %gs"])
        .current_dir(t.path())
        .output()
        .unwrap();
    let config = std::process::Command::new("git")
        .args(["config", "--get-regexp", "^branch\\."])
        .current_dir(t.path())
        .output()
        .unwrap();
    format!(
        "{}\nstash:\n{}\nconfig:\n{}",
        snap(t),
        String::from_utf8_lossy(&stash.stdout),
        String::from_utf8_lossy(&config.stdout)
    )
}

/// Runs `op`, undoes it and checks the state is back; then redoes it and checks the state is as
/// the op left it; then undoes again.
fn round_trip(t: &TestRepo, op: Op) {
    let mut j = UndoJournal::default();
    let before = snap_all(t);
    run(t, &mut j, op.clone());
    let after = snap_all(t);
    assert_ne!(before, after, "{} changed nothing", op.label());
    undo(t, &mut j);
    assert_eq!(snap_all(t), before, "undo {}", op.label());
    redo(t, &mut j);
    assert_eq!(snap_all(t), after, "redo {}", op.label());
    undo(t, &mut j);
    assert_eq!(snap_all(t), before, "undo again {}", op.label());
}

fn redo(t: &TestRepo, j: &mut UndoJournal) {
    let entry = j.redo_top().cloned().expect("something to redo");
    assert!(entry.redo);
    t.repo.undo_check(&entry).unwrap_or_else(|e| panic!("redo of {} refused: {e}", entry.label));
    run(t, j, Op::Undo { entry: Box::new(entry) });
}

#[test]
fn branches_tags_and_checkout_round_trip() {
    let t = two_branches();
    let remote = bare_remote();
    t.run(Op::AddRemote { name: s("origin"), url: remote.path().to_string_lossy().into_owned() });
    t.run(Op::Push { remote: s("origin"), branch: s("feature"), set_upstream: true, force: PushForce::No });
    t.write("README.md", "local edit carried along\n");

    round_trip(&t, Op::CreateBranch { name: s("new"), start: None, checkout: false });
    round_trip(&t, Op::CreateBranch { name: s("new"), start: Some(s("feature")), checkout: true });
    round_trip(&t, Op::Checkout { target: s("feature") });
    round_trip(&t, Op::Checkout { target: t.git(&["rev-parse", "feature~1"]) });
    round_trip(&t, Op::RenameBranch { old: s("feature"), new: s("renamed") });
    round_trip(&t, Op::RenameBranch { old: s("main"), new: s("trunk") });
    round_trip(&t, Op::DeleteBranch { name: s("feature"), force: true });
    round_trip(&t, Op::SetUpstream { branch: s("feature"), upstream: None });
    round_trip(&t, Op::CreateTag { name: s("v1"), target: s("HEAD"), message: None });
    round_trip(&t, Op::CreateTag { name: s("v2"), target: s("feature"), message: Some(s("annotated")) });
    t.run(Op::CreateTag { name: s("v3"), target: s("HEAD"), message: Some(s("annotated")) });
    round_trip(&t, Op::DeleteTag { name: s("v3") });
    t.git(&["checkout", "-q", "README.md"]);
    round_trip(&t, Op::CheckoutRemote { remote_branch: s("origin/feature"), local_name: s("tracking") });
}

#[test]
fn a_deleted_branch_comes_back_with_its_upstream() {
    let t = two_branches();
    let remote = bare_remote();
    t.run(Op::AddRemote { name: s("origin"), url: remote.path().to_string_lossy().into_owned() });
    t.run(Op::Push { remote: s("origin"), branch: s("feature"), set_upstream: true, force: PushForce::No });
    let mut j = UndoJournal::default();
    run(&t, &mut j, Op::DeleteBranch { name: s("feature"), force: true });
    undo(&t, &mut j);
    assert_eq!(t.git(&["rev-parse", "--abbrev-ref", "feature@{upstream}"]), "origin/feature");
}

/// Three stash entries (newest first: three, two, one) and a clean working tree.
fn stashes(t: &TestRepo) {
    for n in ["one", "two", "three"] {
        t.write("README.md", &format!("{n}\n"));
        t.git(&["stash", "push", "-q", "-m", n]);
    }
}

#[test]
fn stash_round_trips() {
    let t = TestRepo::new();
    stashes(&t);
    round_trip(&t, Op::StashDrop { index: 1 });
    round_trip(&t, Op::StashDrop { index: 0 });
    round_trip(&t, Op::StashPop { index: 1 });
    round_trip(&t, Op::StashApply { index: 2 });
    t.write("README.md", "edited\n");
    t.write("staged.txt", "staged\n");
    t.git(&["add", "staged.txt"]);
    t.write("untracked.txt", "untracked\n");
    round_trip(&t, Op::StashPush { message: Some(s("wip")), include_untracked: true, keep_index: false });
    round_trip(&t, Op::StashPush { message: None, include_untracked: false, keep_index: true });
}

#[test]
fn stash_and_checkout_round_trips() {
    let t = two_branches();
    t.write("a.txt", "edited a\n");
    round_trip(&t, Op::StashAndCheckout { target: s("feature") });
}

// --- step 8.3: snapshots for ops that throw work away ---

#[test]
fn discarded_changes_come_back() {
    let t = TestRepo::new();
    t.commit_file("dir/tracked.txt", "tracked\n", "tracked");
    t.write("README.md", "edited\n");
    t.write("dir/tracked.txt", "edited too\n");
    t.write("new/untracked.txt", "untracked\n");
    t.write("staged.txt", "staged\n");
    t.git(&["add", "staged.txt"]);
    round_trip(&t, Op::Discard { paths: vec![s("README.md"), s("new/untracked.txt")] });
    round_trip(&t, Op::Discard { paths: vec![s("dir/tracked.txt")] });
    let mut j = UndoJournal::default();
    run(&t, &mut j, Op::Discard { paths: vec![s("new/untracked.txt")] });
    assert!(!t.exists("new/untracked.txt"));
    undo(&t, &mut j);
    assert_eq!(t.read("new/untracked.txt"), "untracked\n");
}

#[test]
fn hard_reset_and_checkout_file_at_round_trip() {
    let t = two_branches();
    t.write("README.md", "edited\n");
    t.write("untracked.txt", "kept by reset --hard\n");
    t.write("staged.txt", "staged\n");
    t.git(&["add", "staged.txt"]);
    round_trip(&t, Op::Reset { target: s("HEAD~1"), mode: ResetMode::Hard });
    round_trip(&t, Op::CheckoutFileAt { rev: s("HEAD~1"), path: s("README.md") });
}

#[test]
fn squash_merge_round_trips() {
    let t = two_branches();
    round_trip(&t, Op::Merge { target: s("feature"), mode: MergeMode::Squash });
}

#[test]
fn discard_selection_round_trips() {
    let t = TestRepo::new();
    t.commit_file("f.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n", "f");
    t.write("f.txt", "one\n2\n3\n4\n5\n6\n7\n8\n9\nten\n");
    let patch = t.git(&["diff", "-U1", "f.txt"]);
    let first_hunk: String = {
        let mut lines = patch.lines();
        let mut out: Vec<&str> = lines.by_ref().take_while(|l| !l.starts_with("@@")).collect();
        let hunk = patch.lines().find(|l| l.starts_with("@@")).unwrap();
        out.push(hunk);
        out.extend(patch.lines().skip_while(|l| *l != hunk).skip(1).take_while(|l| !l.starts_with("@@")));
        out.join("\n") + "\n"
    };
    round_trip(&t, Op::ApplyPatch { patch: first_hunk, cached: false, reverse: true });
}

#[test]
fn undo_refuses_to_overwrite_files_changed_after_a_discard() {
    let t = TestRepo::new();
    let mut j = UndoJournal::default();
    t.write("README.md", "edited\n");
    run(&t, &mut j, Op::Discard { paths: vec![s("README.md")] });
    t.write("other.txt", "new work\n");
    assert!(refusal(&t, &j).contains("changed files since"), "{}", refusal(&t, &j));
    std::fs::remove_file(t.path().join("other.txt")).unwrap();
    undo(&t, &mut j);
    assert_eq!(t.read("README.md"), "edited\n");
}

// --- step 8.5: redo ---

#[test]
fn redo_reapplies_and_a_new_op_clears_it() {
    let t = two_branches();
    let mut j = UndoJournal::default();
    let before = snap(&t);
    run(&t, &mut j, Op::Merge { target: s("feature"), mode: MergeMode::NoFastForward });
    let merged = snap(&t);
    undo(&t, &mut j);
    assert_eq!(snap(&t), before);
    assert_eq!(j.redo_top().unwrap().label, "Merge feature");
    assert_eq!(Op::Undo { entry: Box::new(j.redo_top().unwrap().clone()) }.label(), "Redo Merge feature");
    redo(&t, &mut j);
    assert_eq!(snap(&t), merged);
    assert!(j.redo_top().is_none());
    assert_eq!(Op::Undo { entry: Box::new(j.top().unwrap().clone()) }.label(), "Undo Merge feature");

    undo(&t, &mut j);
    t.write("x.txt", "x\n");
    t.git(&["add", "x.txt"]);
    run(&t, &mut j, commit_op("x", false));
    assert!(j.redo_top().is_none(), "a new op clears redo");
}

#[test]
fn deleting_several_branches_at_once_and_undoing_it() {
    let t = two_branches();
    t.git(&["branch", "merged1", "main~1"]);
    t.git(&["branch", "merged2", "main"]);
    // feature has commits main lacks: -d refuses it but still deletes the others
    let mut j = UndoJournal::default();
    let before = snap_all(&t);
    let op = Op::DeleteBranches { names: vec![s("merged1"), s("feature"), s("merged2")], force: false };
    let err = j.run(&t.repo, &op, &mut |_| {}).expect_err("feature is not merged").to_string();
    assert!(err.contains("feature"), "{err}");
    let left = t.git(&["branch", "--format=%(refname:short)"]);
    assert_eq!(left, "feature\nmain");
    // it failed, but it did delete two: that can be undone
    assert_eq!(j.top().map(|e| e.label.as_str()), Some("Delete 3 branches"));
    undo(&t, &mut j);
    assert_eq!(snap_all(&t), before);

    round_trip(&t, Op::DeleteBranches { names: vec![s("merged1"), s("feature"), s("merged2")], force: true });
    assert_eq!(Op::DeleteBranches { names: vec![s("a"), s("b")], force: false }.label(), "Delete 2 branches");
}
