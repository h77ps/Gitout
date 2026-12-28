mod common;

use common::*;
use gitout_core::model::{LogData, PushForce, RefKind, WorktreeKind};
use gitout_core::{Op, Repo, ops};

fn with_remote() -> (TestRepo, tempfile::TempDir) {
    let t = TestRepo::new();
    let remote = bare_remote();
    t.run(Op::AddRemote { name: s("origin"), url: remote.path().to_string_lossy().into_owned() });
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: true, force: PushForce::No });
    (t, remote)
}

fn clone_of(remote: &tempfile::TempDir) -> (tempfile::TempDir, Repo) {
    let dir = tempfile::TempDir::new().unwrap();
    let dest = dir.path().join("clone");
    let mut lines = Vec::new();
    ops::clone(&remote.path().to_string_lossy(), &dest, &mut |l: &str| lines.push(l.to_string())).unwrap();
    configure(&dest);
    (dir, Repo::open(&dest).unwrap())
}

#[test]
fn remotes_add_rename_remove() {
    let (t, _r) = with_remote();
    let remotes = t.repo.remotes().unwrap();
    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].name, "origin");
    assert!(remotes[0].branches.iter().any(|b| b.name == "origin/main"));
    t.run(Op::RenameRemote { old: s("origin"), new: s("upstream") });
    assert_eq!(t.repo.remotes().unwrap()[0].name, "upstream");
    t.run(Op::RemoveRemote { name: s("upstream") });
    assert!(t.repo.remotes().unwrap().is_empty());
}

#[test]
fn push_sets_upstream_and_tracks_ahead_behind() {
    let (t, _r) = with_remote();
    let b = &t.repo.branches().unwrap()[0];
    assert_eq!(b.upstream.as_deref(), Some("origin/main"));
    assert_eq!((b.ahead, b.behind), (0, 0));
    t.commit_file("a.txt", "a\n", "a");
    let b = &t.repo.branches().unwrap()[0];
    assert_eq!((b.ahead, b.behind), (1, 0));
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: false, force: PushForce::No });
    let b = &t.repo.branches().unwrap()[0];
    assert_eq!((b.ahead, b.behind), (0, 0));
}

#[test]
fn clone_fetch_pull() {
    let (t, remote) = with_remote();
    let (_d, other) = clone_of(&remote);
    assert_eq!(other.head().unwrap().branch.as_deref(), Some("main"));

    t.commit_file("new.txt", "n\n", "upstream change");
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: false, force: PushForce::No });

    other.execute(&Op::Fetch { remote: None, prune: true }).unwrap();
    let b = &other.branches().unwrap()[0];
    assert_eq!(b.behind, 1);
    other.execute(&Op::Pull { rebase: false }).unwrap();
    assert!(other.workdir().join("new.txt").exists());
    assert_eq!(other.branches().unwrap()[0].behind, 0);
}

#[test]
fn pull_with_rebase_on_diverged() {
    let (t, remote) = with_remote();
    let (_d, other) = clone_of(&remote);
    t.commit_file("up.txt", "u\n", "upstream");
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: false, force: PushForce::No });
    std::fs::write(other.workdir().join("local.txt"), "l\n").unwrap();
    other.execute(&Op::StageAll).unwrap();
    other
        .execute(&Op::Commit {
            message: s("local"),
            amend: false,
            signoff: false,
            allow_empty: false,
            only: Vec::new(),
        })
        .unwrap();
    other.execute(&Op::Pull { rebase: true }).unwrap();
    let log = other.log(100).unwrap();
    let subjects: Vec<_> = log.commits.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(subjects, vec!["local", "upstream", "initial"]);
}

#[test]
fn force_with_lease_push_and_remote_branch_delete() {
    let (t, _r) = with_remote();
    t.commit_file("a.txt", "a\n", "a");
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: false, force: PushForce::No });
    t.git(&["reset", "-q", "--hard", "HEAD~1"]);
    t.run_err(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: false, force: PushForce::No });
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: false, force: PushForce::WithLease });

    // someone else pushes; without a fetch the lease refuses, plain force overwrites
    let (_d, other) = clone_of(&_r);
    std::fs::write(other.workdir().join("theirs.txt"), "t\n").unwrap();
    git_in(other.workdir(), &["add", "theirs.txt"]);
    git_in(other.workdir(), &["commit", "-q", "-m", "theirs"]);
    git_in(other.workdir(), &["push", "-q", "origin", "main"]);
    t.commit_file("mine.txt", "m\n", "mine");
    let e = t.run_err(Op::Push {
        remote: s("origin"),
        branch: s("main"),
        set_upstream: false,
        force: PushForce::WithLease,
    });
    assert!(e.contains("stale info"), "{e}");
    t.run(Op::Push { remote: s("origin"), branch: s("main"), set_upstream: false, force: PushForce::Force });
    assert_eq!(git_in(_r.path(), &["log", "-1", "--format=%s", "main"]), "mine");

    t.git(&["branch", "topic"]);
    t.run(Op::Push { remote: s("origin"), branch: s("topic"), set_upstream: true, force: PushForce::No });
    assert!(t.repo.remotes().unwrap()[0].branches.iter().any(|b| b.name == "origin/topic"));
    t.run(Op::DeleteRemoteBranch { remote: s("origin"), branch: s("topic") });
    assert!(!t.repo.remotes().unwrap()[0].branches.iter().any(|b| b.name == "origin/topic"));
}

#[test]
fn checkout_remote_branch_creates_tracking_branch() {
    let (t, remote) = with_remote();
    t.git(&["branch", "topic"]);
    t.run(Op::Push { remote: s("origin"), branch: s("topic"), set_upstream: false, force: PushForce::No });
    let (_d, other) = clone_of(&remote);
    other.execute(&Op::CheckoutRemote { remote_branch: s("origin/topic"), local_name: s("topic") }).unwrap();
    let h = other.head().unwrap();
    assert_eq!(h.branch.as_deref(), Some("topic"));
    let b = other.branches().unwrap().into_iter().find(|b| b.name == "topic").unwrap();
    assert_eq!(b.upstream.as_deref(), Some("origin/topic"));
}

#[test]
fn set_and_unset_upstream() {
    let (t, _r) = with_remote();
    t.run(Op::SetUpstream { branch: s("main"), upstream: None });
    assert!(t.repo.branches().unwrap()[0].upstream.is_none());
    t.run(Op::SetUpstream { branch: s("main"), upstream: Some(s("origin/main")) });
    assert_eq!(t.repo.branches().unwrap()[0].upstream.as_deref(), Some("origin/main"));
}

#[test]
fn push_tag() {
    let (t, remote) = with_remote();
    t.run(Op::CreateTag { name: s("v1"), target: s("HEAD"), message: None });
    t.run(Op::PushTag { remote: s("origin"), name: s("v1") });
    assert_eq!(git_in(remote.path(), &["tag"]), "v1");
}

#[test]
fn init_new_repository() {
    let d = tempfile::TempDir::new().unwrap();
    let p = d.path().join("fresh");
    let r = ops::init(&p).unwrap();
    assert!(r.head().unwrap().unborn);
}

// ---------- worktrees ----------

#[test]
fn worktree_lifecycle() {
    let t = TestRepo::new();
    let wt_root = tempfile::TempDir::new().unwrap();
    let p1 = wt_root.path().join("wt-new");
    let p2 = wt_root.path().join("wt-existing");
    let p3 = wt_root.path().join("wt-detached");
    t.git(&["branch", "existing"]);

    t.run(Op::AddWorktree { path: p1.clone(), kind: WorktreeKind::NewBranch { name: s("wt-branch"), start: None } });
    t.run(Op::AddWorktree { path: p2.clone(), kind: WorktreeKind::Existing { branch: s("existing") } });
    t.run(Op::AddWorktree { path: p3.clone(), kind: WorktreeKind::Detached { commit: s("HEAD") } });

    let wts = t.repo.worktrees().unwrap();
    assert_eq!(wts.len(), 4);
    assert!(wts[0].is_main && wts[0].is_current);
    let find = |p: &std::path::Path| {
        let canon = p.canonicalize().unwrap();
        t.repo.worktrees().unwrap().into_iter().find(|w| w.path.canonicalize().ok().as_ref() == Some(&canon)).unwrap()
    };
    assert_eq!(find(&p1).branch.as_deref(), Some("wt-branch"));
    assert_eq!(find(&p2).branch.as_deref(), Some("existing"));
    assert!(find(&p3).detached);

    // a worktree opens as its own repo
    let wr = Repo::open(&p1).unwrap();
    assert_eq!(wr.head().unwrap().branch.as_deref(), Some("wt-branch"));
    assert!(wr.worktrees().unwrap().iter().any(|w| w.is_current && !w.is_main));

    t.run(Op::LockWorktree { path: p2.clone(), reason: Some(s("keep")) });
    assert_eq!(find(&p2).locked.as_deref(), Some("keep"));
    t.run(Op::UnlockWorktree { path: p2.clone() });
    assert!(find(&p2).locked.is_none());

    // dirty worktree needs force
    std::fs::write(p1.join("dirty.txt"), "x").unwrap();
    t.run_err(Op::RemoveWorktree { path: p1.clone(), force: false });
    t.run(Op::RemoveWorktree { path: p1.clone(), force: true });
    assert!(!p1.exists());

    // prune a manually deleted worktree
    std::fs::remove_dir_all(&p3).unwrap();
    assert!(t.repo.worktrees().unwrap().iter().any(|w| w.prunable.is_some()));
    t.run(Op::PruneWorktrees);
    assert_eq!(t.repo.worktrees().unwrap().len(), 2);
}

// ---------- log ----------

#[test]
fn log_with_labels_and_graph() {
    let t = TestRepo::new();
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("f.txt", "f\n", "feature");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("m.txt", "m\n", "main");
    t.git(&["merge", "-q", "--no-ff", "--no-edit", "feature"]);
    t.git(&["tag", "v1"]);

    let log = t.repo.log(100).unwrap();
    assert_eq!(log.commits.len(), 4);
    assert_eq!(log.graph.len(), 4);
    assert!(!log.truncated);
    let head = &log.commits[0];
    assert_eq!(head.parents.len(), 2);
    let labels = &log.labels[&head.id];
    assert!(labels.iter().any(|l| l.kind == RefKind::LocalBranch && l.name == "main" && l.is_head));
    assert!(labels.iter().any(|l| l.kind == RefKind::Tag && l.name == "v1"));
    assert!(log.commits.last().unwrap().summary == "initial");
    // merge produces two lanes somewhere
    assert!(log.graph.iter().any(|r| r.width() >= 2));

    let small = t.repo.log(2).unwrap();
    assert_eq!(small.commits.len(), 2);
    assert!(small.truncated);
}

#[test]
fn log_can_leave_out_remote_branches() {
    let (t, _r) = with_remote();
    t.git(&["checkout", "-q", "-b", "elsewhere"]);
    t.commit_file("e.txt", "e\n", "only on the remote");
    t.git(&["push", "-q", "origin", "elsewhere"]);
    t.git(&["checkout", "-q", "main"]);
    t.git(&["branch", "-q", "-D", "elsewhere"]);
    let subjects = |l: &LogData| l.commits.iter().map(|c| c.summary.clone()).collect::<Vec<_>>();
    let remote_labels = |l: &LogData| l.labels.values().flatten().filter(|r| r.kind == RefKind::RemoteBranch).count();

    let all = t.repo.log(100).unwrap();
    assert!(subjects(&all).contains(&s("only on the remote")));
    assert!(remote_labels(&all) >= 2, "origin/main and origin/elsewhere");
    assert_eq!(subjects(&all), subjects(&t.repo.log_with(100, true, None).unwrap()));

    let local = t.repo.log_with(100, false, None).unwrap();
    assert!(!subjects(&local).contains(&s("only on the remote")));
    assert_eq!(remote_labels(&local), 0);
    assert_eq!(local.graph.len(), local.commits.len());
    assert!(local.labels.values().flatten().any(|r| r.kind == RefKind::LocalBranch && r.name == "main"));
}

#[test]
fn log_can_show_only_the_history_of_head() {
    let (t, _r) = with_remote();
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("f.txt", "f\n", "only on feature");
    t.git(&["tag", "t-feature"]);
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("m.txt", "m\n", "on main");
    let subjects = |l: &LogData| l.commits.iter().map(|c| c.summary.clone()).collect::<Vec<_>>();
    let label_names = |l: &LogData| l.labels.values().flatten().map(|r| r.name.clone()).collect::<Vec<_>>();

    let all = t.repo.log_with(100, true, None).unwrap();
    assert!(subjects(&all).contains(&s("only on feature")));

    let head = t.repo.log_with(100, true, Some("HEAD")).unwrap();
    assert_eq!(subjects(&head)[0], "on main");
    assert!(!subjects(&head).contains(&s("only on feature")), "other branches' commits are left out");
    assert_eq!(head.graph.len(), head.commits.len());
    let names = label_names(&head);
    assert!(
        names.contains(&s("main")) && names.contains(&s("origin/main")),
        "labels on HEAD's history stay: {names:?}"
    );
    assert!(
        !names.contains(&s("feature")) && !names.contains(&s("t-feature")),
        "no labels for left-out commits: {names:?}"
    );

    // detached HEAD: its own history
    t.git(&["checkout", "-q", "--detach", "feature"]);
    let detached = t.repo.log_with(100, false, Some("HEAD")).unwrap();
    assert_eq!(subjects(&detached)[0], "only on feature");
    assert!(!subjects(&detached).contains(&s("on main")));
}

#[test]
fn log_can_show_only_the_history_of_another_branch() {
    let (t, _r) = with_remote();
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("f.txt", "f\n", "only on feature");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("m.txt", "m\n", "on main");
    t.git(&["push", "-q", "origin", "feature"]);
    let subjects = |l: &LogData| l.commits.iter().map(|c| c.summary.clone()).collect::<Vec<_>>();

    for start in ["refs/heads/feature", "refs/remotes/origin/feature"] {
        let feature = t.repo.log_with(100, true, Some(start)).unwrap();
        assert_eq!(subjects(&feature)[0], "only on feature", "{start}");
        assert!(!subjects(&feature).contains(&s("on main")), "{start}: HEAD's own commits are left out");
        assert_eq!(feature.graph.len(), feature.commits.len());
        let names: Vec<String> = feature.labels.values().flatten().map(|r| r.name.clone()).collect();
        assert!(names.contains(&s("feature")) && !names.contains(&s("main")), "{start}: {names:?}");
    }
    assert!(t.repo.log_with(100, true, Some("refs/heads/gone")).is_err(), "a branch that is gone");
}

#[test]
fn one_branchs_history_includes_its_upstream() {
    let (t, remote) = with_remote();
    // someone else pushes two commits to main, and a branch of their own
    let (_d, other) = clone_of(&remote);
    let o = other.workdir().to_path_buf();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git").args(args).current_dir(&o).status().unwrap().success())
    };
    for n in ["upstream one", "upstream two"] {
        std::fs::write(o.join(format!("{n}.txt")), n).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", n]);
    }
    git(&["push", "-q", "origin", "main"]);
    git(&["checkout", "-q", "-b", "theirs"]);
    std::fs::write(o.join("theirs.txt"), "t").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "only on theirs"]);
    git(&["push", "-q", "origin", "theirs"]);
    // and here a local branch of our own
    t.git(&["branch", "mine"]);
    t.git(&["checkout", "-q", "mine"]);
    t.commit_file("mine.txt", "m\n", "only on mine");
    t.git(&["checkout", "-q", "main"]);
    t.run(Op::Fetch { remote: None, prune: false });
    let subjects = |l: &LogData| l.commits.iter().map(|c| c.summary.clone()).collect::<Vec<_>>();

    for only in ["HEAD", "refs/heads/main"] {
        let log = t.repo.log_with(100, true, Some(only)).unwrap();
        let got = subjects(&log);
        assert_eq!(got[..2], [s("upstream two"), s("upstream one")], "{only}: origin/main's new commits: {got:?}");
        assert!(!got.contains(&s("only on theirs")) && !got.contains(&s("only on mine")), "{only}: {got:?}");
        assert_eq!(log.graph.len(), log.commits.len());
        let names: Vec<String> = log.labels.values().flatten().map(|r| r.name.clone()).collect();
        assert!(names.contains(&s("origin/main")) && names.contains(&s("main")), "{only}: {names:?}");
    }
    // with remote branches hidden, the upstream is too
    let local = subjects(&t.repo.log_with(100, false, Some("HEAD")).unwrap());
    assert!(!local.contains(&s("upstream one")), "{local:?}");
    // a branch without an upstream: only its own history
    let mine = subjects(&t.repo.log_with(100, true, Some("refs/heads/mine")).unwrap());
    assert_eq!(mine[0], "only on mine");
    assert!(!mine.contains(&s("upstream one")), "{mine:?}");
}

#[test]
fn log_of_unborn_is_empty() {
    let t = TestRepo::empty();
    assert!(t.repo.log(10).unwrap().commits.is_empty());
}

#[test]
fn worktree_from_remote_branch_tracks_it_and_fetches_when_missing() {
    let (t, remote) = with_remote();
    t.git(&["branch", "fetched"]);
    t.run(Op::Push { remote: s("origin"), branch: s("fetched"), set_upstream: false, force: PushForce::No });
    let (_d, other) = clone_of(&remote);
    // pushed after the clone, so `other` has never fetched them
    t.git(&["branch", "later"]);
    t.git(&["branch", "feature/later2"]);
    t.run(Op::Push { remote: s("origin"), branch: s("later"), set_upstream: false, force: PushForce::No });
    t.run(Op::Push { remote: s("origin"), branch: s("feature/later2"), set_upstream: false, force: PushForce::No });

    let root = tempfile::TempDir::new().unwrap();
    let add = |dir: &str, branch: &str| {
        other
            .execute(&Op::AddWorktree {
                path: root.path().join(dir),
                kind: WorktreeKind::Existing { branch: s(branch) },
            })
            .map(|_| ())
    };
    let upstream = |name: &str| other.branches().unwrap().into_iter().find(|b| b.name == name).and_then(|b| b.upstream);

    add("a", "origin/fetched").unwrap();
    assert_eq!(upstream("fetched").as_deref(), Some("origin/fetched"));
    add("b", "later").unwrap();
    assert_eq!(upstream("later").as_deref(), Some("origin/later"));
    add("c", " origin/feature/later2 ").unwrap();
    assert_eq!(upstream("feature/later2").as_deref(), Some("origin/feature/later2"));
    assert!(add("d", "origin/nope").is_err());
    assert!(add("e", "nope").is_err());
}
