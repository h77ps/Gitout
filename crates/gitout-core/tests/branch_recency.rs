//! When each local branch was last used: checked out, left, or moved.

mod common;

use common::*;

/// Reflog times in this test are seconds after this.
const T0: i64 = 1_700_000_000;

/// Runs git with the reflog's clock set to `T0 + secs`.
fn git_at(t: &TestRepo, secs: i64, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(t.path())
        .env("GIT_COMMITTER_DATE", format!("{} +0000", T0 + secs))
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn branches_know_when_they_were_last_used() {
    let t = TestRepo::new();
    for b in ["a", "b", "c"] {
        git_at(&t, 1000, &["branch", b]);
    }
    git_at(&t, 2000, &["checkout", "-q", "c"]);
    git_at(&t, 3000, &["checkout", "-q", "b"]);
    git_at(&t, 4000, &["checkout", "-q", "main"]);
    git_at(&t, 4500, &["commit", "-q", "--allow-empty", "-m", "on main"]);
    git_at(&t, 5000, &["branch", "-f", "a", "HEAD"]);
    // a branch with no reflog at all (made with update-ref without one): its newest commit's date
    git_at(&t, 6000, &["update-ref", "--no-create-reflog", "refs/heads/plain", "HEAD"]);
    let _ = std::fs::remove_file(t.path().join(".git/logs/refs/heads/plain"));

    let used = |name: &str| t.repo.branches().unwrap().into_iter().find(|b| b.name == name).unwrap().last_used;
    assert_eq!(used("a"), T0 + 5000, "moved last");
    assert_eq!(used("b"), T0 + 4000, "left when main was checked out");
    assert_eq!(used("c"), T0 + 3000, "left for b");
    assert_eq!(used("main"), T0 + 4500, "a commit on it");
    let commit_time: i64 = t.git(&["log", "-1", "--format=%ct"]).parse().unwrap();
    assert_eq!(used("plain"), commit_time, "no reflog: the tip commit's date");
}
