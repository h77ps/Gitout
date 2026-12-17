//! Submodules: listing with state, update --init --recursive, add, remove.

mod common;

use common::*;
use oxigit_core::Op;
use oxigit_core::model::SubmoduleState;

/// Lets git clone submodules from local paths, which it refuses by default.
fn allow_file_protocol(t: &mut TestRepo) {
    t.repo.set_env("GIT_CONFIG_COUNT", "1");
    t.repo.set_env("GIT_CONFIG_KEY_0", "protocol.file.allow");
    t.repo.set_env("GIT_CONFIG_VALUE_0", "always");
}

fn raw(t: &TestRepo, args: &[&str]) -> String {
    let mut all = vec!["-c", "protocol.file.allow=always"];
    all.extend_from_slice(args);
    t.git(&all)
}

/// `lib` has a nested submodule `inner`; returns (outer project, lib, inner).
fn nested() -> (TestRepo, TestRepo, TestRepo) {
    let inner = TestRepo::new();
    inner.commit_file("inner.txt", "inner 1\n", "inner 1");
    let lib = TestRepo::new();
    raw(&lib, &["submodule", "add", "-q", inner.path().to_str().unwrap(), "inner"]);
    lib.git(&["commit", "-q", "-m", "add inner"]);
    let outer = TestRepo::new();
    raw(&outer, &["submodule", "add", "-q", lib.path().to_str().unwrap(), "deps/lib"]);
    outer.git(&["commit", "-q", "-m", "add lib"]);
    (outer, lib, inner)
}

/// A fresh clone of `outer` without submodules checked out.
fn plain_clone(outer: &TestRepo) -> TestRepo {
    let mut t = TestRepo::empty();
    t.git(&["remote", "add", "origin", outer.path().to_str().unwrap()]);
    t.git(&["fetch", "-q", "origin"]);
    t.git(&["checkout", "-q", "-B", "main", "origin/main"]);
    allow_file_protocol(&mut t);
    t
}

#[test]
fn no_submodules_is_an_empty_list() {
    let t = TestRepo::new();
    assert!(t.repo.snapshot().unwrap().submodules.is_empty());
}

#[test]
fn update_inits_and_checks_out_nested_submodules() {
    let (outer, _lib, _inner) = nested();
    let t = plain_clone(&outer);
    let subs = t.repo.snapshot().unwrap().submodules;
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].path, "deps/lib");
    assert_eq!(subs[0].state, SubmoduleState::Uninitialized);
    assert!(!t.exists("deps/lib/README.md"));

    t.run(Op::UpdateSubmodules { paths: vec![], latest: false });
    assert!(t.exists("deps/lib/README.md"));
    assert_eq!(t.read("deps/lib/inner/inner.txt"), "inner 1\n", "recursive");
    let subs = t.repo.snapshot().unwrap().submodules;
    assert_eq!(subs[0].state, SubmoduleState::UpToDate);
    assert!(subs[0].url.as_deref().unwrap().ends_with(_lib.path().file_name().unwrap().to_str().unwrap()));
    assert!(subs[0].head.is_some());
}

#[test]
fn states_show_new_commits_and_local_changes_and_update_restores_the_recorded_commit() {
    let (outer, _lib, _inner) = nested();
    let t = plain_clone(&outer);
    t.run(Op::UpdateSubmodules { paths: vec![], latest: false });
    let recorded = t.repo.snapshot().unwrap().submodules[0].head.clone();

    // a commit inside the submodule that the project does not record
    let sub = t.path().join("deps/lib");
    configure(&sub);
    git_in(&sub, &["checkout", "-q", "-b", "work"]);
    std::fs::write(sub.join("x.txt"), "x\n").unwrap();
    git_in(&sub, &["add", "x.txt"]);
    git_in(&sub, &["commit", "-q", "-m", "x"]);
    assert_eq!(t.repo.snapshot().unwrap().submodules[0].state, SubmoduleState::OutOfDate);

    // uncommitted edits inside it
    std::fs::write(sub.join("README.md"), "edited\n").unwrap();
    assert_eq!(t.repo.snapshot().unwrap().submodules[0].state, SubmoduleState::Modified);
    std::fs::write(sub.join("README.md"), "hello\n").unwrap();

    t.run(Op::UpdateSubmodules { paths: vec!["deps/lib".into()], latest: false });
    let s = &t.repo.snapshot().unwrap().submodules[0];
    assert_eq!(s.state, SubmoduleState::UpToDate);
    assert_eq!(s.head, recorded);
}

#[test]
fn update_to_latest_takes_the_newest_commit_on_the_submodules_remote() {
    let (outer, lib, _inner) = nested();
    let t = plain_clone(&outer);
    t.run(Op::UpdateSubmodules { paths: vec![], latest: false });
    let recorded = t.repo.snapshot().unwrap().submodules[0].head.clone();
    let newest = lib.commit_file("new.txt", "new\n", "newer lib");

    t.run(Op::UpdateSubmodules { paths: vec!["deps/lib".into()], latest: true });
    let s = &t.repo.snapshot().unwrap().submodules[0];
    assert_eq!(s.head.as_deref(), Some(newest.as_str()));
    assert_eq!(s.state, SubmoduleState::OutOfDate, "the project still records the old commit until committed");
    assert!(t.exists("deps/lib/new.txt"));

    // a plain update goes back to what the project records
    t.run(Op::UpdateSubmodules { paths: vec![], latest: false });
    assert_eq!(t.repo.snapshot().unwrap().submodules[0].head, recorded);
    assert_eq!(Op::UpdateSubmodules { paths: vec![], latest: true }.label(), "Update submodules to latest");
}

#[test]
fn add_and_remove_a_submodule() {
    let lib = TestRepo::new();
    let mut t = TestRepo::new();
    allow_file_protocol(&mut t);
    t.run(Op::AddSubmodule { url: lib.path().to_string_lossy().into_owned(), path: "vendor/lib".into() });
    assert!(t.exists("vendor/lib/README.md"));
    assert!(t.read(".gitmodules").contains("vendor/lib"));
    let subs = t.repo.snapshot().unwrap().submodules;
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].name, "vendor/lib");
    t.git(&["commit", "-q", "-m", "add lib"]);

    t.run(Op::RemoveSubmodule { path: "vendor/lib".into() });
    assert!(!t.exists("vendor/lib"));
    assert!(t.repo.snapshot().unwrap().submodules.is_empty());
    assert!(!t.git(&["config", "--list"]).contains("submodule.vendor/lib"), "deinitialised");
    let staged = t.git(&["diff", "--cached", "--name-only"]);
    assert!(staged.contains(".gitmodules") && staged.contains("vendor/lib"), "{staged}");
}

#[test]
fn submodule_ops_are_network_ops_and_paths_are_checked() {
    assert!(Op::UpdateSubmodules { paths: vec![], latest: false }.is_network());
    assert!(Op::AddSubmodule { url: "u".into(), path: "p".into() }.is_network());
    assert_eq!(Op::UpdateSubmodules { paths: vec![], latest: false }.label(), "Update submodules");
    assert_eq!(Op::UpdateSubmodules { paths: vec!["a".into()], latest: false }.label(), "Update submodule a");
    let t = TestRepo::new();
    let e = t.run_err(Op::AddSubmodule { url: "/x".into(), path: "../outside".into() });
    assert!(e.contains("outside the repository"), "{e}");
}

#[test]
fn opening_a_folder_finds_the_root_of_its_own_repository_submodule_or_worktree() {
    let (outer, _lib, _inner) = nested();
    raw(&outer, &["submodule", "update", "-q", "--init", "--recursive"]);
    let canon = |p: &std::path::Path| p.canonicalize().unwrap();
    let root_of = |p: &std::path::Path| canon(oxigit_core::Repo::open(p).unwrap().workdir());

    // a subfolder of the main repository: the repository root
    std::fs::create_dir_all(outer.path().join("src/deep")).unwrap();
    assert_eq!(root_of(&outer.path().join("src/deep")), canon(outer.path()));

    // inside a submodule (and a nested one): that submodule's root
    let lib = outer.path().join("deps/lib");
    std::fs::create_dir_all(lib.join("sub")).unwrap();
    assert_eq!(root_of(&lib.join("sub")), canon(&lib));
    assert_eq!(root_of(&lib.join("inner")), canon(&lib.join("inner")));

    // inside a linked worktree: the worktree's root, not the main repository's
    let wt = outer.path().parent().unwrap().join(format!("wt-{}", std::process::id()));
    outer.git(&["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()]);
    std::fs::create_dir_all(wt.join("a/b")).unwrap();
    assert_eq!(root_of(&wt.join("a/b")), canon(&wt));
    outer.git(&["worktree", "remove", "--force", wt.to_str().unwrap()]);
}
