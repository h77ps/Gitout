//! `git difftool` / `git mergetool` run the command Gitout registers, with the right files.
#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;

use common::*;
use gitout_core::model::MergeMode;
use gitout_core::{GitCli, Op, gittools};

/// Registers a stand-in "gitout" that records its arguments and, as a mergetool, writes a
/// resolution and exits with `exit`.
fn register_fake(t: &mut TestRepo, exit: i32) -> std::path::PathBuf {
    let dir = t.path().join(".git").join("fake tool"); // a space, to check quoting
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("args.log");
    let exe = dir.join("gitout");
    std::fs::write(
        &exe,
        format!(
            "#!/bin/sh\nfor a in \"$@\"; do echo \"$a\" >> '{}'; done\n\
             if [ \"$1\" = --mergetool ]; then cat \"$2\" > '{}'; echo resolved > \"$5\"; fi\nexit {exit}\n",
            log.display(),
            dir.join("base.copy").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let global = t.path().join(".git").join("global-config");
    std::fs::write(&global, "").unwrap();
    let mut cli = GitCli::new(t.path());
    cli.set_env("GIT_CONFIG_GLOBAL", global.to_string_lossy());
    gittools::register(&cli, &exe, true).unwrap();
    t.repo.set_env("GIT_CONFIG_GLOBAL", global.to_string_lossy().into_owned());
    t.repo.set_env("GIT_CONFIG_NOSYSTEM", "1");
    log
}

fn git_with_global(t: &TestRepo, args: &[&str]) -> std::process::Output {
    std::process::Command::new("git")
        .args(args)
        .current_dir(t.path())
        .env("GIT_CONFIG_GLOBAL", t.path().join(".git").join("global-config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap()
}

#[test]
fn difftool_passes_both_versions_and_the_path() {
    let mut t = TestRepo::new();
    let log = register_fake(&mut t, 0);
    t.write("README.md", "changed\n");
    let out = git_with_global(&t, &["difftool", "--no-prompt", "--", "README.md"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let args = std::fs::read_to_string(&log).unwrap();
    let args: Vec<&str> = args.lines().collect();
    assert_eq!(args[0], "--difftool");
    assert_eq!(args.len(), 4);
    assert_eq!(args[3], "README.md");
}

#[test]
fn mergetool_resolves_when_the_tool_succeeds_and_not_when_it_fails() {
    for (exit, resolved) in [(0, true), (1, false)] {
        let mut t = TestRepo::new();
        t.git(&["checkout", "-q", "-b", "feature"]);
        t.commit_file("README.md", "theirs\n", "theirs");
        t.git(&["checkout", "-q", "main"]);
        t.commit_file("README.md", "ours\n", "ours");
        t.run_err(Op::Merge { target: s("feature"), mode: MergeMode::Default });
        let log = register_fake(&mut t, exit);
        let out = git_with_global(&t, &["mergetool", "--no-prompt"]);
        let args = std::fs::read_to_string(&log).unwrap();
        let args: Vec<&str> = args.lines().collect();
        assert_eq!(args[0], "--mergetool");
        assert_eq!(args.len(), 5, "{args:?}");
        assert_eq!(args[4], "README.md");
        // git deletes its temporary BASE file afterwards, so the tool kept a copy
        let base = std::fs::read_to_string(log.with_file_name("base.copy")).unwrap();
        assert_eq!(base, "hello\n");
        assert_eq!(out.status.success(), resolved);
        assert_eq!(t.repo.status().unwrap().conflicted.is_empty(), resolved);
        if resolved {
            assert_eq!(t.read("README.md"), "resolved\n");
        }
    }
}
