//! Squashing a run of commits on the current branch into one.

mod common;

use common::*;
use oxigit_core::Op;
use oxigit_core::model::PushForce;

/// main: initial, then a feature branch with commits one..four (each adds a file).
fn feature() -> (TestRepo, Vec<String>) {
    let t = TestRepo::new();
    t.git(&["checkout", "-q", "-b", "feature"]);
    let ids = ["one", "two", "three", "four"]
        .iter()
        .map(|n| t.commit_file(&format!("{n}.txt"), &format!("{n}\n"), n))
        .collect();
    (t, ids)
}

fn squash(t: &TestRepo, commits: &[&String], message: &str) -> Op {
    let _ = t;
    Op::Squash { commits: commits.iter().map(|c| c.to_string()).collect(), message: message.into() }
}

fn tree(t: &TestRepo) -> String {
    t.git(&["rev-parse", "HEAD^{tree}"])
}

#[test]
fn squashing_the_newest_commits_makes_one_commit_with_the_same_files() {
    let (t, ids) = feature();
    let before = tree(&t);
    // any order: the op sorts them
    t.run(squash(&t, &[&ids[3], &ids[1], &ids[2]], "two to four\n\nin one go"));
    assert_eq!(t.log_subjects(), ["two to four", "one", "initial"]);
    assert_eq!(tree(&t), before, "same files");
    assert_eq!(t.git(&["log", "-1", "--format=%B"]), "two to four\n\nin one go");
    assert_eq!(t.branch(), "feature");
    assert_eq!(t.git(&["status", "--porcelain"]), "");
}

#[test]
fn squashing_in_the_middle_replays_the_newer_commits_and_keeps_uncommitted_work() {
    let (t, ids) = feature();
    let before = tree(&t);
    t.write("one.txt", "edited, not committed\n");
    t.write("staged.txt", "staged\n");
    t.git(&["add", "staged.txt"]);
    t.run(squash(&t, &[&ids[1], &ids[0]], "one and two"));
    assert_eq!(t.log_subjects(), ["four", "three", "one and two", "initial"]);
    assert_eq!(t.git(&["rev-parse", "HEAD^{tree}"]), before);
    assert_eq!(t.read("one.txt"), "edited, not committed\n");
    assert!(t.git(&["status", "--porcelain"]).contains("staged.txt"));
}

#[test]
fn the_squashed_commit_keeps_the_oldest_commits_author() {
    let (t, ids) = feature();
    let date = t.git(&["log", "-1", "--format=%ad", "--date=raw", &ids[0]]);
    t.run(squash(&t, &[&ids[0], &ids[1]], "both"));
    let squashed = t.git(&["rev-parse", "HEAD~2"]);
    assert_eq!(t.git(&["log", "-1", "--format=%an <%ae>", &squashed]), "Test User <test@example.com>");
    assert_eq!(t.git(&["log", "-1", "--format=%ad", "--date=raw", &squashed]), date);
}

#[test]
fn staged_changes_survive_squashing_the_newest_commits() {
    let (t, ids) = feature();
    t.write("new.txt", "new\n");
    t.git(&["add", "new.txt"]);
    t.run(squash(&t, &[&ids[2], &ids[3]], "three and four"));
    assert_eq!(t.git(&["status", "--porcelain"]), "A  new.txt");
}

#[test]
fn refuses_what_should_not_be_squashed() {
    let (t, ids) = feature();
    let check = |c: &[&String]| t.repo.squash_check(&c.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let err = |c: &[&String]| check(c).expect_err("should refuse");

    assert!(check(&[&ids[0], &ids[1]]).is_ok());
    assert!(err(&[&ids[0]]).contains("at least two"));
    assert!(err(&[&ids[0], &ids[2]]).contains("next to each other"), "{}", err(&[&ids[0], &ids[2]]));
    let initial = t.git(&["rev-parse", "main"]);
    assert!(err(&[&initial, &ids[0]]).contains("main"), "on another branch: {}", err(&[&initial, &ids[0]]));
    assert!(err(&[&"0123456789012345678901234567890123456789".to_string(), &ids[0]]).contains("not on"));

    // someone else's commit
    t.write("x.txt", "x\n");
    t.git(&["add", "x.txt"]);
    t.git(&["-c", "user.name=Other", "-c", "user.email=other@example.com", "commit", "-q", "-m", "theirs"]);
    let theirs = t.git(&["rev-parse", "HEAD"]);
    assert!(err(&[&ids[3], &theirs]).contains("other@example.com"), "{}", err(&[&ids[3], &theirs]));
}

#[test]
fn pushed_commits_can_be_squashed_and_say_where_they_are() {
    let (t, ids) = feature();
    let remote = bare_remote();
    t.run(Op::AddRemote { name: s("origin"), url: remote.path().to_string_lossy().into_owned() });
    t.run(Op::Push { remote: s("origin"), branch: s("feature"), set_upstream: true, force: PushForce::No });
    let plan = t.repo.squash_check(&[ids[2].clone(), ids[3].clone()]).unwrap();
    assert_eq!(plan.pushed_to, ["origin/feature"]);
    let a = t.commit_file("a.txt", "a\n", "a");
    let b = t.commit_file("b.txt", "b\n", "b");
    assert!(t.repo.squash_check(&[a.clone(), b.clone()]).unwrap().pushed_to.is_empty(), "not pushed yet");

    // squashing pushed commits works; the next push then needs force
    t.run(squash(&t, &[&ids[2], &ids[3]], "three and four"));
    assert_eq!(t.log_subjects()[..4], ["b", "a", "three and four", "two"]);
    let err =
        t.run_err(Op::Push { remote: s("origin"), branch: s("feature"), set_upstream: false, force: PushForce::No });
    assert!(err.contains("rejected") || err.contains("non-fast-forward"), "{err}");
    t.run(Op::Push { remote: s("origin"), branch: s("feature"), set_upstream: false, force: PushForce::WithLease });
}

#[test]
fn refuses_merges_and_a_detached_head() {
    let (t, _ids) = feature();
    let a = t.commit_file("a.txt", "a\n", "a");
    let b = t.commit_file("b.txt", "b\n", "b");

    // a merge commit in the run, or after it
    t.git(&["checkout", "-q", "-b", "side", "main"]);
    t.commit_file("side.txt", "s\n", "side");
    t.git(&["checkout", "-q", "feature"]);
    t.git(&["merge", "-q", "--no-ff", "--no-edit", "side"]);
    let merge = t.git(&["rev-parse", "HEAD"]);
    let c = t.commit_file("c.txt", "c\n", "c");
    assert!(t.repo.squash_check(&[merge.clone(), c.clone()]).unwrap_err().contains("merge"));
    assert!(t.repo.squash_check(&[a.clone(), b.clone()]).unwrap_err().contains("merge"));

    t.git(&["checkout", "-q", "--detach"]);
    let d = t.commit_file("d.txt", "d\n", "d");
    assert!(t.repo.squash_check(&[c, d]).unwrap_err().contains("branch"));
}

#[test]
fn the_op_checks_too() {
    let (t, ids) = feature();
    let err = t.run_err(squash(&t, &[&ids[0], &ids[2]], "gap"));
    assert!(err.contains("next to each other"), "{err}");
    assert_eq!(t.log_subjects().len(), 5, "nothing changed");
    let err = t.run_err(squash(&t, &[&ids[0], &ids[1]], "  \n"));
    assert!(err.contains("message"), "{err}");
}
