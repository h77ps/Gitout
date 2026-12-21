mod common;

use common::*;
use gitout_core::Op;
use gitout_core::model::{ConflictSide, MergeMode, RepoState, ResetMode, TodoAction};

// ---------- branches ----------

#[test]
fn branch_create_checkout_rename_delete() {
    let t = TestRepo::new();
    t.run(Op::CreateBranch { name: s("feature"), start: None, checkout: true });
    assert_eq!(t.branch(), "feature");
    t.commit_file("f.txt", "f\n", "feat");

    t.run(Op::Checkout { target: s("main") });
    assert_eq!(t.branch(), "main");

    t.run(Op::RenameBranch { old: s("feature"), new: s("feat2") });
    let names: Vec<_> = t.repo.branches().unwrap().into_iter().map(|b| b.name).collect();
    assert!(names.contains(&s("feat2")) && !names.contains(&s("feature")));

    // unmerged: non-force delete fails, force works
    t.run_err(Op::DeleteBranch { name: s("feat2"), force: false });
    t.run(Op::DeleteBranch { name: s("feat2"), force: true });
    assert_eq!(t.repo.branches().unwrap().len(), 1);
}

#[test]
fn create_branch_from_commit_without_checkout() {
    let t = TestRepo::new();
    let first = t.head();
    t.commit_file("a.txt", "a\n", "a");
    t.run(Op::CreateBranch { name: s("old"), start: Some(first.clone()), checkout: false });
    assert_eq!(t.branch(), "main");
    let b = t.repo.branches().unwrap().into_iter().find(|b| b.name == "old").unwrap();
    assert_eq!(b.target, first);
    assert!(!b.is_head);
}

#[test]
fn checkout_detached_commit() {
    let t = TestRepo::new();
    let first = t.head();
    t.commit_file("a.txt", "a\n", "a");
    t.run(Op::Checkout { target: first.clone() });
    let h = t.repo.head().unwrap();
    assert!(h.detached);
    assert_eq!(h.commit.as_deref(), Some(first.as_str()));
}

#[test]
fn stash_and_checkout_carries_dirty_tree_safely() {
    let t = TestRepo::new();
    t.git(&["branch", "other"]);
    t.commit_file("README.md", "main change\n", "main change");
    t.write("README.md", "dirty\n");
    // plain checkout fails because the change would be overwritten
    t.run_err(Op::Checkout { target: s("other") });
    t.run(Op::StashAndCheckout { target: s("other") });
    assert_eq!(t.branch(), "other");
    assert_eq!(t.read("README.md"), "hello\n");
    assert_eq!(t.repo.stashes().unwrap().len(), 1);
}

// ---------- merge ----------

fn diverged() -> TestRepo {
    let t = TestRepo::new();
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("feature.txt", "f\n", "feature work");
    t.git(&["checkout", "-q", "main"]);
    t
}

#[test]
fn merge_fast_forward_and_no_ff() {
    let t = diverged();
    let feature = t.git(&["rev-parse", "feature"]);
    t.run(Op::Merge { target: s("feature"), mode: MergeMode::FastForwardOnly });
    assert_eq!(t.head(), feature);

    t.git(&["reset", "-q", "--hard", "HEAD~1"]);
    t.run(Op::Merge { target: s("feature"), mode: MergeMode::NoFastForward });
    let info = t.repo.commit_info("HEAD").unwrap();
    assert_eq!(info.parents.len(), 2);
}

#[test]
fn merge_squash_stages_changes() {
    let t = diverged();
    let before = t.head();
    t.run(Op::Merge { target: s("feature"), mode: MergeMode::Squash });
    assert_eq!(t.head(), before);
    let st = t.repo.status().unwrap();
    assert_eq!(st.staged.len(), 1);
}

fn conflicting() -> TestRepo {
    let t = TestRepo::new();
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("README.md", "theirs\n", "feature edit");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("README.md", "ours\n", "main edit");
    t
}

#[test]
fn merge_conflict_resolve_and_continue() {
    let t = conflicting();
    let err = t.run_err(Op::Merge { target: s("feature"), mode: MergeMode::Default });
    assert!(!err.is_empty());
    let snap = t.repo.snapshot().unwrap();
    assert_eq!(snap.state, RepoState::Merging);
    assert_eq!(snap.status.conflicted.len(), 1);
    assert_eq!(snap.status.conflicted[0].path, "README.md");

    t.run(Op::ResolveConflict { path: s("README.md"), side: ConflictSide::Theirs });
    assert_eq!(t.read("README.md"), "theirs\n");
    assert!(t.repo.status().unwrap().conflicted.is_empty());

    t.run(Op::Continue);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
    assert_eq!(t.repo.commit_info("HEAD").unwrap().parents.len(), 2);
}

#[test]
fn merge_conflict_manual_edit_then_mark_resolved() {
    let t = conflicting();
    t.run_err(Op::Merge { target: s("feature"), mode: MergeMode::Default });
    t.write("README.md", "both\n");
    t.run(Op::MarkResolved { paths: vec![s("README.md")] });
    t.run(Op::Continue);
    assert_eq!(t.read("README.md"), "both\n");
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
}

#[test]
fn merge_conflict_abort() {
    let t = conflicting();
    let before = t.head();
    t.run_err(Op::Merge { target: s("feature"), mode: MergeMode::Default });
    t.run(Op::Abort);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
    assert_eq!(t.head(), before);
    assert_eq!(t.read("README.md"), "ours\n");
}

#[test]
fn resolve_ours_when_theirs_deleted() {
    let t = TestRepo::new();
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.git(&["rm", "-q", "README.md"]);
    t.git(&["commit", "-q", "-m", "delete"]);
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("README.md", "edited\n", "edit");
    t.run_err(Op::Merge { target: s("feature"), mode: MergeMode::Default });
    assert_eq!(t.repo.status().unwrap().conflicted.len(), 1);
    // taking theirs (deleted) removes the file
    t.run(Op::ResolveConflict { path: s("README.md"), side: ConflictSide::Theirs });
    assert!(!t.exists("README.md"));
    t.run(Op::Continue);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
}

// ---------- rebase ----------

#[test]
fn rebase_onto_branch() {
    let t = diverged();
    t.commit_file("main.txt", "m\n", "main work");
    t.git(&["checkout", "-q", "feature"]);
    t.run(Op::Rebase { onto: s("main"), autostash: false });
    assert_eq!(t.log_subjects(), vec!["feature work", "main work", "initial"]);
}

#[test]
fn rebase_with_autostash_keeps_changes() {
    let t = diverged();
    t.commit_file("main.txt", "m\n", "main work");
    t.git(&["checkout", "-q", "feature"]);
    t.write("feature.txt", "dirty\n");
    t.run(Op::Rebase { onto: s("main"), autostash: true });
    assert_eq!(t.read("feature.txt"), "dirty\n");
    assert_eq!(t.log_subjects()[1], "main work");
}

#[test]
fn rebase_conflict_continue_and_abort() {
    let t = conflicting();
    t.git(&["checkout", "-q", "feature"]);
    t.run_err(Op::Rebase { onto: s("main"), autostash: false });
    assert!(matches!(t.repo.state().unwrap(), RepoState::Rebasing { .. }));
    t.run(Op::Abort);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
    assert_eq!(t.branch(), "feature");

    t.run_err(Op::Rebase { onto: s("main"), autostash: false });
    t.write("README.md", "merged\n");
    t.run(Op::MarkResolved { paths: vec![s("README.md")] });
    t.run(Op::Continue);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
    assert_eq!(t.log_subjects(), vec!["feature edit", "main edit", "initial"]);
    assert_eq!(t.branch(), "feature");
}

#[test]
fn rebase_skip() {
    let t = conflicting();
    t.git(&["checkout", "-q", "feature"]);
    t.run_err(Op::Rebase { onto: s("main"), autostash: false });
    t.run(Op::Skip);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
    assert_eq!(t.log_subjects(), vec!["main edit", "initial"]);
}

fn four_commits() -> TestRepo {
    let t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "A");
    t.commit_file("b.txt", "b\n", "B");
    t.commit_file("c.txt", "c\n", "C");
    t.commit_file("d.txt", "d\n", "D");
    t
}

#[test]
fn rebase_todo_lists_commits_oldest_first() {
    let t = four_commits();
    let base = t.git(&["rev-parse", "HEAD~3"]);
    let todo = t.repo.rebase_todo(Some(&base)).unwrap();
    let subjects: Vec<_> = todo.iter().map(|i| i.summary.as_str()).collect();
    assert_eq!(subjects, vec!["B", "C", "D"]);
    assert!(todo.iter().all(|i| i.action == TodoAction::Pick));
}

#[test]
fn interactive_rebase_reorder_squash_reword_drop() {
    let t = four_commits();
    let base = t.git(&["rev-parse", "HEAD~4"]); // "initial"
    let mut todo = t.repo.rebase_todo(Some(&base)).unwrap(); // A B C D
    assert_eq!(todo.len(), 4);
    // New order: D(reword) , A, B(squash into A, new msg), drop C
    let a = todo[0].clone();
    let mut b = todo[1].clone();
    let mut c = todo[2].clone();
    let mut d = todo[3].clone();
    d.action = TodoAction::Reword;
    d.message = Some(s("D reworded"));
    b.action = TodoAction::Squash;
    b.message = Some(s("A+B"));
    c.action = TodoAction::Drop;
    todo = vec![d, a, b, c];
    t.run(Op::InteractiveRebase { base: Some(base), todo, autostash: false });
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
    assert_eq!(t.log_subjects(), vec!["A+B", "D reworded", "initial"]);
    assert!(t.exists("a.txt") && t.exists("b.txt") && t.exists("d.txt"));
    assert!(!t.exists("c.txt"));
}

#[test]
fn interactive_rebase_fixup_and_squash_without_message() {
    let t = four_commits();
    let base = t.git(&["rev-parse", "HEAD~3"]); // A
    let mut todo = t.repo.rebase_todo(Some(&base)).unwrap(); // B C D
    todo[1].action = TodoAction::Fixup; // C into B
    todo[2].action = TodoAction::Squash; // D into B, combined message
    t.run(Op::InteractiveRebase { base: Some(base), todo, autostash: false });
    let subjects = t.log_subjects();
    assert_eq!(subjects, vec!["B", "A", "initial"]);
    let msg = t.git(&["log", "-1", "--format=%B"]);
    assert!(msg.contains("D"), "squash keeps message: {msg}");
    assert!(!msg.contains('#'), "comments stripped: {msg}");
}

#[test]
fn interactive_rebase_edit_stops() {
    let t = four_commits();
    let base = t.git(&["rev-parse", "HEAD~2"]);
    let mut todo = t.repo.rebase_todo(Some(&base)).unwrap(); // C D
    todo[0].action = TodoAction::Edit;
    t.run(Op::InteractiveRebase { base: Some(base), todo, autostash: false });
    assert!(matches!(t.repo.state().unwrap(), RepoState::Rebasing { interactive: true }));
    t.write("c.txt", "c edited\n");
    t.run(Op::StageAll);
    t.run(Op::Commit { message: s("C edited"), amend: true, signoff: false, allow_empty: false, only: Vec::new() });
    t.run(Op::Continue);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
    assert_eq!(t.log_subjects(), vec!["D", "C edited", "B", "A", "initial"]);
}

#[test]
fn interactive_rebase_from_root() {
    let t = four_commits();
    let mut todo = t.repo.rebase_todo(None).unwrap();
    assert_eq!(todo.len(), 5);
    todo[0].action = TodoAction::Reword;
    todo[0].message = Some(s("root"));
    t.run(Op::InteractiveRebase { base: None, todo, autostash: false });
    assert_eq!(t.log_subjects().last().unwrap(), "root");
}

// ---------- reset / revert / cherry-pick ----------

#[test]
fn reset_modes() {
    let t = TestRepo::new();
    let first = t.head();
    t.commit_file("a.txt", "a\n", "a");

    t.run(Op::Reset { target: first.clone(), mode: ResetMode::Soft });
    assert_eq!(t.head(), first);
    assert_eq!(t.repo.status().unwrap().staged.len(), 1);

    t.git(&["commit", "-q", "-m", "a again"]);
    t.run(Op::Reset { target: first.clone(), mode: ResetMode::Mixed });
    let st = t.repo.status().unwrap();
    assert!(st.staged.is_empty());
    assert_eq!(st.unstaged.len(), 1);

    t.git(&["add", "a.txt"]);
    t.git(&["commit", "-q", "-m", "a third"]);
    t.run(Op::Reset { target: first, mode: ResetMode::Hard });
    assert!(!t.exists("a.txt"));
    assert!(t.repo.status().unwrap().is_clean());
}

#[test]
fn revert_commit_and_merge_commit() {
    let t = TestRepo::new();
    let c = t.commit_file("a.txt", "a\n", "add a");
    t.run(Op::Revert { commit: c });
    assert!(!t.exists("a.txt"));
    assert!(t.log_subjects()[0].starts_with("Revert"));

    // merge commit revert uses mainline 1
    let t = diverged();
    t.git(&["merge", "-q", "--no-ff", "--no-edit", "feature"]);
    let m = t.head();
    t.run(Op::Revert { commit: m });
    assert!(!t.exists("feature.txt"));
}

#[test]
fn cherry_pick_commits() {
    let t = diverged();
    t.git(&["checkout", "-q", "feature"]);
    let c2 = t.commit_file("f2.txt", "f2\n", "feature 2");
    let c1 = t.git(&["rev-parse", "HEAD~1"]);
    t.git(&["checkout", "-q", "main"]);
    t.run(Op::CherryPick { commits: vec![c1, c2] });
    assert_eq!(t.log_subjects(), vec!["feature 2", "feature work", "initial"]);
}

#[test]
fn cherry_pick_conflict_abort() {
    let t = conflicting();
    let c = t.git(&["rev-parse", "feature"]);
    t.run_err(Op::CherryPick { commits: vec![c] });
    assert_eq!(t.repo.state().unwrap(), RepoState::CherryPicking);
    t.run(Op::Abort);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
}

// ---------- stash ----------

#[test]
fn stash_round_trip() {
    let t = TestRepo::new();
    t.write("README.md", "changed\n");
    t.write("untracked.txt", "u\n");
    t.run(Op::StashPush { message: Some(s("wip one")), include_untracked: true, keep_index: false });
    assert!(t.repo.status().unwrap().is_clean());
    let stashes = t.repo.stashes().unwrap();
    assert_eq!(stashes.len(), 1);
    assert!(stashes[0].message.contains("wip one"));

    t.run(Op::StashApply { index: 0 });
    assert_eq!(t.read("README.md"), "changed\n");
    assert!(t.exists("untracked.txt"));
    assert_eq!(t.repo.stashes().unwrap().len(), 1);

    t.git(&["checkout", "--", "README.md"]);
    std::fs::remove_file(t.path().join("untracked.txt")).unwrap();
    t.run(Op::StashPop { index: 0 });
    assert_eq!(t.read("README.md"), "changed\n");
    assert!(t.repo.stashes().unwrap().is_empty());

    t.run(Op::StashPush { message: None, include_untracked: false, keep_index: false });
    t.run(Op::StashDrop { index: 0 });
    assert!(t.repo.stashes().unwrap().is_empty());
    assert_eq!(t.read("README.md"), "hello\n");
}

#[test]
fn stash_keep_index() {
    let t = TestRepo::new();
    t.write("README.md", "staged\n");
    t.git(&["add", "README.md"]);
    t.run(Op::StashPush { message: None, include_untracked: false, keep_index: true });
    assert_eq!(t.index_content("README.md"), "staged");
    assert_eq!(t.repo.stashes().unwrap().len(), 1);
}

// ---------- tags ----------

#[test]
fn tags_create_and_delete() {
    let t = TestRepo::new();
    let first = t.head();
    t.commit_file("a.txt", "a\n", "a");
    t.run(Op::CreateTag { name: s("v1"), target: first.clone(), message: None });
    t.run(Op::CreateTag { name: s("v2"), target: s("HEAD"), message: Some(s("release 2")) });
    let tags = t.repo.tags().unwrap();
    let v1 = tags.iter().find(|x| x.name == "v1").unwrap();
    let v2 = tags.iter().find(|x| x.name == "v2").unwrap();
    assert_eq!(v1.target, first);
    assert!(!v1.annotated);
    assert!(v2.annotated);
    assert_eq!(v2.message.as_deref(), Some("release 2"));
    t.run(Op::DeleteTag { name: s("v1") });
    assert_eq!(t.repo.tags().unwrap().len(), 1);
}
