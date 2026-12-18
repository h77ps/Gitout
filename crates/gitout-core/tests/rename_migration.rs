//! Gitout was called Oxigit: git tool registrations under the old name move to the new one.

mod common;

use common::*;
use gitout_core::GitCli;
use gitout_core::gittools;

/// A CLI whose global git config is a file in a scratch folder.
fn cli_with_global(t: &TestRepo) -> (GitCli, std::path::PathBuf) {
    let global = t.path().join(".git").join("global-config");
    std::fs::write(&global, "").unwrap();
    let mut cli = GitCli::new(t.path());
    cli.set_env("GIT_CONFIG_GLOBAL", global.to_string_lossy());
    (cli, global)
}

fn get(cli: &GitCli, key: &str) -> Option<String> {
    cli.run(&["config", "--global", "--get", key]).ok().map(|o| o.stdout.trim().to_string())
}

#[test]
fn old_registration_is_found_and_replaced_keeping_the_defaults() {
    let t = TestRepo::new();
    let (cli, _) = cli_with_global(&t);
    assert!(!gittools::has_old_registration(&cli), "nothing registered");

    // what Oxigit's Settings → register wrote, as the default tools
    for (k, v) in [
        ("difftool.oxigit.cmd", "\"/old/oxigit\" --difftool \"$LOCAL\" \"$REMOTE\" \"$MERGED\""),
        ("mergetool.oxigit.cmd", "\"/old/oxigit\" --mergetool \"$BASE\" \"$LOCAL\" \"$REMOTE\" \"$MERGED\""),
        ("mergetool.oxigit.trustExitCode", "true"),
        ("diff.tool", "oxigit"),
        ("merge.tool", "oxigit"),
    ] {
        cli.run(&["config", "--global", k, v]).unwrap();
    }
    assert!(gittools::has_old_registration(&cli));

    let exe = std::path::Path::new("/new/gitout");
    gittools::replace_old_registration(&cli, exe).unwrap();
    assert!(!gittools::has_old_registration(&cli));
    assert_eq!(get(&cli, "difftool.oxigit.cmd"), None, "old entries removed");
    assert_eq!(get(&cli, "mergetool.oxigit.trustexitcode"), None);
    let (diff, merge) = gittools::tool_commands(exe);
    assert_eq!(get(&cli, "difftool.gitout.cmd"), Some(diff));
    assert_eq!(get(&cli, "mergetool.gitout.cmd"), Some(merge));
    assert_eq!(get(&cli, "diff.tool").as_deref(), Some("gitout"), "still the default");
    assert_eq!(get(&cli, "merge.tool").as_deref(), Some("gitout"));
}

#[test]
fn other_default_tools_are_left_alone() {
    let t = TestRepo::new();
    let (cli, _) = cli_with_global(&t);
    cli.run(&["config", "--global", "mergetool.oxigit.cmd", "x"]).unwrap();
    cli.run(&["config", "--global", "diff.tool", "meld"]).unwrap();
    gittools::replace_old_registration(&cli, std::path::Path::new("/new/gitout")).unwrap();
    assert_eq!(get(&cli, "diff.tool").as_deref(), Some("meld"));
    assert_eq!(get(&cli, "merge.tool"), None, "was not set before");
    assert!(get(&cli, "difftool.gitout.cmd").is_some());
}
