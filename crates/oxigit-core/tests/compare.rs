mod common;

use common::TestRepo;

/// main: README, then "main work" (main.txt). feature: README, "f1" (feature.txt), "f2" (feature.txt edited).
fn diverged() -> TestRepo {
    let t = TestRepo::new();
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("feature.txt", "one\n", "f1");
    t.commit_file("feature.txt", "one\ntwo\n", "f2");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("main.txt", "m\n", "main work");
    t
}

fn summaries(cs: &[oxigit_core::model::CommitInfo]) -> Vec<&str> {
    cs.iter().map(|c| c.summary.as_str()).collect()
}

#[test]
fn compare_lists_ahead_and_behind_commits_newest_first() {
    let t = diverged();
    let c = t.repo.compare("HEAD", "feature", 3).unwrap();
    assert_eq!(summaries(&c.ahead), ["f2", "f1"]);
    assert_eq!(summaries(&c.behind), ["main work"]);
    assert_eq!(c.ahead_count, 2);
    assert_eq!(c.behind_count, 1);
    assert_eq!(c.merge_base.as_deref(), Some(t.git(&["merge-base", "main", "feature"]).as_str()));
}

#[test]
fn compare_diff_is_three_dot_what_other_brings() {
    let t = diverged();
    let c = t.repo.compare("HEAD", "feature", 3).unwrap();
    // Only feature's own changes since the merge base; main.txt (added on main) must not appear.
    let paths: Vec<&str> = c.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["feature.txt"]);
    assert_eq!(c.files[0].added_removed(), (2, 0));
}

#[test]
fn compare_with_self_is_empty() {
    let t = diverged();
    let c = t.repo.compare("HEAD", "main", 3).unwrap();
    assert!(c.ahead.is_empty() && c.behind.is_empty() && c.files.is_empty());
}

#[test]
fn compare_ancestor_is_only_behind() {
    let t = diverged();
    t.git(&["branch", "old", "HEAD~1"]);
    let c = t.repo.compare("HEAD", "old", 3).unwrap();
    assert!(c.ahead.is_empty());
    assert_eq!(summaries(&c.behind), ["main work"]);
    assert!(c.files.is_empty(), "an ancestor brings no changes");
}

#[test]
fn compare_unrelated_histories_diffs_trees_directly() {
    let t = diverged();
    t.git(&["checkout", "-q", "--orphan", "lonely"]);
    t.git(&["rm", "-rfq", "."]);
    t.commit_file("only.txt", "x\n", "lonely root");
    t.git(&["checkout", "-q", "main"]);
    let c = t.repo.compare("HEAD", "lonely", 3).unwrap();
    assert_eq!(c.merge_base, None);
    assert_eq!(summaries(&c.ahead), ["lonely root"]);
    let mut paths: Vec<&str> = c.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, ["README.md", "main.txt", "only.txt"]);
}

#[test]
fn compare_unknown_ref_is_an_error() {
    let t = diverged();
    assert!(t.repo.compare("HEAD", "nope", 3).is_err());
}
