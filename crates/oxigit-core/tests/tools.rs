//! External diff/merge tools, driven by fake tools defined in git config.
#![cfg(unix)]

mod common;

use common::{TestRepo, s};
use oxigit_core::Op;
use oxigit_core::model::DiffTarget;

/// Hide the user's global and system git config so "no tool configured" is deterministic.
fn isolate(t: &mut TestRepo) {
    let empty = t.path().join(".git").join("empty-global-config");
    std::fs::write(&empty, "").unwrap();
    t.repo.set_env("GIT_CONFIG_GLOBAL", empty.to_string_lossy().into_owned());
    t.repo.set_env("GIT_CONFIG_NOSYSTEM", "1");
}

fn conflicting() -> TestRepo {
    let mut t = TestRepo::new();
    isolate(&mut t);
    t.git(&["checkout", "-q", "-b", "feature"]);
    t.commit_file("README.md", "theirs\n", "feature edit");
    t.git(&["checkout", "-q", "main"]);
    t.commit_file("README.md", "ours\n", "main edit");
    t.run_err(Op::Merge { target: s("feature"), mode: Default::default() });
    t
}

/// A merge tool that resolves by taking "theirs".
fn fake_merge_tool(t: &TestRepo, name: &str) {
    t.git(&["config", &format!("mergetool.{name}.cmd"), "cp \"$REMOTE\" \"$MERGED\""]);
    t.git(&["config", &format!("mergetool.{name}.trustExitCode"), "true"]);
}

/// A diff tool that writes "<old>|<new>" into `out`.
fn fake_diff_tool(t: &TestRepo, name: &str) -> std::path::PathBuf {
    let out = t.path().join(".git").join(format!("{name}.out"));
    let cmd = format!("printf '%s|%s' \"$(cat \"$LOCAL\")\" \"$(cat \"$REMOTE\")\" > '{}'", out.display());
    t.git(&["config", &format!("difftool.{name}.cmd"), &cmd]);
    out
}

#[test]
fn merge_tool_from_settings_resolves_conflict() {
    let t = conflicting();
    fake_merge_tool(&t, "fake");
    t.run(Op::MergeTool { path: s("README.md"), tool: Some(s("fake")) });
    assert_eq!(t.read("README.md"), "theirs\n");
    assert!(t.repo.status().unwrap().conflicted.is_empty());
}

#[test]
fn merge_tool_falls_back_to_git_config() {
    let t = conflicting();
    fake_merge_tool(&t, "cfg");
    t.git(&["config", "merge.tool", "cfg"]);
    t.run(Op::MergeTool { path: s("README.md"), tool: None });
    assert_eq!(t.read("README.md"), "theirs\n");
}

#[test]
fn merge_tool_without_any_configured_tool_fails_fast() {
    let t = conflicting();
    let err = t.run_err(Op::MergeTool { path: s("README.md"), tool: None });
    assert!(err.contains("No merge tool configured"), "{err}");
    assert!(!t.repo.status().unwrap().conflicted.is_empty(), "nothing was touched");
}

#[test]
fn diff_tool_for_unstaged_staged_and_commit() {
    let mut t = TestRepo::new();
    isolate(&mut t);
    let out = fake_diff_tool(&t, "fake");
    let tool = Some("fake");

    t.write("README.md", "staged\n");
    t.git(&["add", "README.md"]);
    t.write("README.md", "worktree\n");
    t.repo.launch_difftool(&DiffTarget::Unstaged, "README.md", tool).unwrap().join().unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "staged|worktree");

    t.repo.launch_difftool(&DiffTarget::Staged, "README.md", tool).unwrap().join().unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "hello|staged");

    t.git(&["commit", "-qm", "edit"]);
    let target = DiffTarget::Commit(t.head());
    t.repo.launch_difftool(&target, "README.md", tool).unwrap().join().unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "hello|staged");

    let range = DiffTarget::Range { from: t.git(&["rev-parse", "HEAD~1"]), to: t.head() };
    t.repo.launch_difftool(&range, "README.md", tool).unwrap().join().unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "hello|staged");
}

#[test]
fn diff_tool_falls_back_to_git_config_and_fails_fast_without_one() {
    let mut t = TestRepo::new();
    isolate(&mut t);
    t.write("README.md", "changed\n");
    let err = t.repo.launch_difftool(&DiffTarget::Unstaged, "README.md", None).unwrap_err().to_string();
    assert!(err.contains("No diff tool configured"), "{err}");

    let out = fake_diff_tool(&t, "cfg");
    t.git(&["config", "diff.tool", "cfg"]);
    t.repo.launch_difftool(&DiffTarget::Unstaged, "README.md", None).unwrap().join().unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "hello|changed");
}
