//! Registering Gitout as git's own difftool and mergetool.

use std::path::Path;

use crate::cli::GitCli;
use crate::error::Result;

/// Name the tools are registered under (`git difftool --tool=gitout`).
pub const TOOL_NAME: &str = "gitout";

/// The program path as git's shell should see it: forward slashes, so a Windows path survives
/// the `sh` that Git for Windows runs tool commands in.
fn shell_path(exe: &Path) -> String {
    exe.to_string_lossy().replace('\\', "/")
}

/// The `difftool.gitout.cmd` and `mergetool.gitout.cmd` values.
pub fn tool_commands(exe: &Path) -> (String, String) {
    let exe = shell_path(exe).replace('"', "\\\"");
    (
        format!("\"{exe}\" --difftool \"$LOCAL\" \"$REMOTE\" \"$MERGED\""),
        format!("\"{exe}\" --mergetool \"$BASE\" \"$LOCAL\" \"$REMOTE\" \"$MERGED\""),
    )
}

/// The `git config` argument lists that register the tools globally, optionally as the default.
pub fn register_args(exe: &Path, make_default: bool) -> Vec<Vec<String>> {
    let (diff, merge) = tool_commands(exe);
    let set = |k: &str, v: &str| vec!["config".to_string(), "--global".into(), k.into(), v.into()];
    let mut v = vec![
        set(&format!("difftool.{TOOL_NAME}.cmd"), &diff),
        set(&format!("mergetool.{TOOL_NAME}.cmd"), &merge),
        set(&format!("mergetool.{TOOL_NAME}.trustExitCode"), "true"),
    ];
    if make_default {
        v.push(set("diff.tool", TOOL_NAME));
        v.push(set("merge.tool", TOOL_NAME));
    }
    v
}

/// The name the tools were registered under before Gitout was renamed (it was Oxigit).
pub const OLD_TOOL_NAME: &str = "oxigit";

/// The global git config still registers the tools under the old name.
pub fn has_old_registration(cli: &GitCli) -> bool {
    let quiet = cli.quiet();
    ["difftool", "mergetool"].iter().any(|kind| {
        let key = format!("{kind}.{OLD_TOOL_NAME}.cmd");
        quiet.run(&["config", "--global", "--get", &key]).is_ok()
    })
}

/// Registers the tools under the new name with `exe`, makes them the default where the old name
/// was (`diff.tool`, `merge.tool`), and removes the old entries.
pub fn replace_old_registration(cli: &GitCli, exe: &Path) -> Result<()> {
    let was_default = |key: &str| {
        cli.quiet().run(&["config", "--global", "--get", key]).is_ok_and(|o| o.stdout.trim() == OLD_TOOL_NAME)
    };
    let (diff_default, merge_default) = (was_default("diff.tool"), was_default("merge.tool"));
    register(cli, exe, false)?;
    for (default, key) in [(diff_default, "diff.tool"), (merge_default, "merge.tool")] {
        if default {
            cli.run(&["config", "--global", key, TOOL_NAME])?;
        }
    }
    for kind in ["difftool", "mergetool"] {
        // fails when the section is not there, which is fine
        let _ = cli.run(&["config", "--global", "--remove-section", &format!("{kind}.{OLD_TOOL_NAME}")]);
    }
    Ok(())
}

/// Runs [`register_args`].
pub fn register(cli: &GitCli, exe: &Path, make_default: bool) -> Result<()> {
    for args in register_args(exe, make_default) {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        cli.run(&refs)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_quote_the_program_and_git_variables() {
        let (d, m) = tool_commands(Path::new(r"C:\Program Files\Gitout\gitout.exe"));
        assert_eq!(d, r#""C:/Program Files/Gitout/gitout.exe" --difftool "$LOCAL" "$REMOTE" "$MERGED""#);
        assert_eq!(m, r#""C:/Program Files/Gitout/gitout.exe" --mergetool "$BASE" "$LOCAL" "$REMOTE" "$MERGED""#);
        assert_eq!(register_args(Path::new("/x"), false).len(), 3);
        let all = register_args(Path::new("/x"), true);
        assert_eq!(all[4], ["config", "--global", "merge.tool", "gitout"]);
    }
}
