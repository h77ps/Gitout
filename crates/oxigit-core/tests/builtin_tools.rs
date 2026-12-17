//! Data for the built-in diff and merge tools, against real repositories.

mod common;

use common::*;
use oxigit_core::Op;
use oxigit_core::merge::{ChunkKind, Merge3};
use oxigit_core::model::{DiffTarget, MergeMode, RepoState};

const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

/// `main` and `feature` both change line two; main also changes four, feature six.
fn conflicted_merge() -> TestRepo {
    let t = TestRepo::new();
    t.commit_file("f.txt", BASE, "base");
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("f.txt", "one\nTWO-feature\nthree\nfour\nfive\nSIX\nseven\n", "feature edit");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("f.txt", "one\nTWO-main\nthree\nFOUR\nfive\nsix\nseven\n", "main edit");
    t.run_err(Op::Merge { target: s("feature"), mode: MergeMode::Default });
    t
}

#[test]
fn conflict_versions_feed_the_merge_and_saving_resolves_it() {
    let t = conflicted_merge();
    let v = t.repo.conflict_versions("f.txt").unwrap();
    assert_eq!(v.base.as_deref(), Some(BASE));
    assert!(v.ours.as_deref().unwrap().contains("TWO-main"));
    assert!(v.theirs.as_deref().unwrap().contains("TWO-feature"));
    assert_eq!((v.ours_label.as_str(), v.theirs_label.as_str()), ("main", "feature"));

    let m = Merge3::new(v.base.unwrap(), v.ours.unwrap(), v.theirs.unwrap());
    let kinds: Vec<ChunkKind> = m.chunks.iter().map(|c| c.kind).filter(|k| *k != ChunkKind::Unchanged).collect();
    assert_eq!(kinds, [ChunkKind::Conflict, ChunkKind::Ours, ChunkKind::Theirs]);
    assert_eq!(m.auto_merge(), "one\ntwo\nthree\nFOUR\nfive\nSIX\nseven\n");

    let result = "one\nTWO-both\nthree\nFOUR\nfive\nSIX\nseven\n";
    t.run(Op::SaveMergeResult { path: s("f.txt"), content: s(result), mark_resolved: false });
    assert_eq!(t.read("f.txt"), result);
    assert_eq!(t.repo.status().unwrap().conflicted.len(), 1, "saving alone keeps the conflict");

    t.run(Op::SaveMergeResult { path: s("f.txt"), content: s(result), mark_resolved: true });
    assert!(t.repo.status().unwrap().conflicted.is_empty());
    assert_eq!(t.index_content("f.txt"), result.trim_end());
    t.run(Op::Continue);
    assert_eq!(t.repo.state().unwrap(), RepoState::Clean);
    assert!(t.repo.conflict_versions("f.txt").is_err());
}

#[test]
fn save_refuses_paths_outside_the_repository() {
    let t = conflicted_merge();
    let err = t.repo.execute(&Op::SaveMergeResult { path: s("../x.txt"), content: s("x"), mark_resolved: false });
    assert!(err.unwrap_err().to_string().contains("outside"));
}

#[test]
fn rebase_conflicts_name_the_sides_the_way_git_swaps_them() {
    let t = TestRepo::new();
    t.commit_file("f.txt", BASE, "base");
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("f.txt", "one\nmine\n", "my change");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("f.txt", "one\nupstream\n", "upstream change");
    t.git(&["checkout", "-q", "feature"]);
    t.run_err(Op::Rebase { onto: s("main"), autostash: false });
    let v = t.repo.conflict_versions("f.txt").unwrap();
    assert!(v.ours.unwrap().contains("upstream"));
    assert!(v.theirs.unwrap().contains("mine"));
    assert!(v.ours_label.contains("main"), "{}", v.ours_label);
    assert!(v.theirs_label.contains("my change") && v.theirs_label.contains("your commit"), "{}", v.theirs_label);
}

#[test]
fn file_versions_for_each_diff_target() {
    let t = TestRepo::new();
    t.commit_file("f.txt", "v1\n", "one");
    let c2 = t.commit_file("f.txt", "v2\n", "two");
    t.write("f.txt", "v3\n");
    t.git(&["add", "f.txt"]);
    t.write("f.txt", "v4\n");

    let get = |target: DiffTarget| {
        let v = t.repo.file_versions(&target, "f.txt").unwrap();
        (v.old.unwrap_or_default(), v.new.unwrap_or_default())
    };
    assert_eq!(get(DiffTarget::Unstaged), (s("v3\n"), s("v4\n")));
    assert_eq!(get(DiffTarget::Staged), (s("v2\n"), s("v3\n")));
    assert_eq!(get(DiffTarget::Commit(c2.clone())), (s("v1\n"), s("v2\n")));
    assert_eq!(get(DiffTarget::Range { from: s("HEAD~1"), to: s("HEAD") }), (s("v1\n"), s("v2\n")));

    // added and untracked files have no old side
    t.write("new.txt", "fresh\n");
    let v = t.repo.file_versions(&DiffTarget::Unstaged, "new.txt").unwrap();
    assert_eq!((v.old, v.new.as_deref()), (None, Some("fresh\n")));
    // the very first commit has no parent
    let first = t.git(&["rev-list", "--max-parents=0", "HEAD"]);
    let v = t.repo.file_versions(&DiffTarget::Commit(first), "README.md").unwrap();
    assert_eq!((v.old, v.new.as_deref()), (None, Some("hello\n")));

    // binary files and missing files are errors
    std::fs::write(t.path().join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
    assert!(t.repo.file_versions(&DiffTarget::Unstaged, "bin.dat").unwrap_err().to_string().contains("binary"));
    assert!(t.repo.file_versions(&DiffTarget::Unstaged, "nope.txt").is_err());
}
