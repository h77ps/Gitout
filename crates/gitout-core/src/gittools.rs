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
