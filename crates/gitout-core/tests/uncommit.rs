//! Uncommitting the newest commit: the branch moves back one commit and its changes are staged.

mod common;

use common::*;
use gitout_core::Op;
use gitout_core::model::PushForce;

fn uncommit(commit: &str) -> Op {
    Op::Uncommit { commit: commit.into() }
}

#[test]
fn uncommit_moves_the_branch_back_and_stages_the_changes() {
    let t = TestRepo::new();
    let first = t.head();
    t.write("README.md", "hello\nchanged\n");
    t.write("new.txt", "new\n");
    t.git(&["add", "-A"]);
    t.git(&["commit", "-q", "-m", "change things"]);
    let commit = t.head();

    t.run(uncommit(&commit));
    assert_eq!(t.head(), first);
    assert_eq!(t.branch(), "main");
    assert_eq!(t.git(&["status", "--porcelain"]), "M  README.md\nA  new.txt");
    assert_eq!(t.read("README.md"), "hello\nchanged\n");
}

#[test]
fn uncommit_keeps_what_was_staged_and_unstaged_before() {
    let t = TestRepo::new();
    let commit = t.commit_file("a.txt", "a\n", "add a");
    t.write("b.txt", "b\n");
    t.git(&["add", "b.txt"]);
    t.write("README.md", "edited, not staged\n");

    t.run(uncommit(&commit));
    assert_eq!(t.git(&["status", "--porcelain"]), "M README.md\nA  a.txt\nA  b.txt", "README.md stays unstaged");
}

#[test]
fn the_plan_has_the_commit_and_where_it_was_pushed() {
    let t = TestRepo::new();
    let remote = bare_remote();
    t.run(Op::AddRemote { name: s("origin"), url: remote.path().to_string_lossy().into_owned() });
    let a = t.commit_file("a.txt", "a\n", "add a\n\nwith a body");
    let plan = t.repo.uncommit_check(&a).unwrap();
    assert_eq!(plan.commit, a);
    assert_eq!(plan.summary, "add a");
    assert_eq!(plan.message, "add a\n\nwith a body");
    assert!(plan.pushed_to.is_empty(), "not pushed yet");

    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: true, force: PushForce::No });
    assert_eq!(t.repo.uncommit_check(&a).unwrap().pushed_to, ["origin/main"]);
    t.run(uncommit(&a));
    assert_eq!(t.log_subjects(), ["initial"]);
}

#[test]
fn refuses_what_cannot_be_uncommitted() {
    let t = TestRepo::new();
    let err = |c: &str| t.repo.uncommit_check(c).expect_err("should refuse");

    let root = t.head();
    assert!(err(&root).contains("first commit"), "{}", err(&root));

    let older = t.commit_file("a.txt", "a\n", "a");
    let newest = t.commit_file("b.txt", "b\n", "b");
    assert!(err(&older).contains("newest commit"), "{}", err(&older));
    // the op checks too: the commit shown may be out of date
    assert!(t.run_err(uncommit(&older)).contains("newest commit"));
    assert_eq!(t.head(), newest, "nothing moved");

    t.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
    t.commit_file("c.txt", "c\n", "c");
    t.git(&["checkout", "-q", "main"]);
    t.git(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    let merge = t.head();
    assert!(err(&merge).contains("merge commit"), "{}", err(&merge));

    t.git(&["checkout", "-q", "side"]);
    t.write("b.txt", "other\n");
    t.git(&["add", "b.txt"]);
    t.git(&["commit", "-q", "-m", "conflicting b"]);
    let merged =
        std::process::Command::new("git").args(["merge", "-q", "main"]).current_dir(t.path()).output().unwrap();
    assert!(!merged.status.success(), "the merge should stop on a conflict");
    let head = t.head();
    assert!(err(&head).contains("Merge in progress"), "{}", err(&head));
}
