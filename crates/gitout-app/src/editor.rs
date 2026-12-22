//! Opening a repository, or a file in it, in an external editor or IDE.

use std::path::Path;
use std::process::{Command, Stdio};

/// Editor command used when the setting is empty.
pub const DEFAULT: &str = if cfg!(target_os = "macos") { "open -a \"Visual Studio Code\"" } else { "code" };

/// The configured editor command, or the default.
pub fn command(setting: &str) -> &str {
    let s = setting.trim();
    if s.is_empty() { DEFAULT } else { s }
}

/// Splits a command into words. Double or single quotes group words; there are no escapes,
/// so Windows paths keep their backslashes.
fn split(cmd: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote = None;
    let mut in_word = false;
    for c in cmd.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                in_word = true;
            }
            None if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            None => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    words
}

/// Program and arguments for opening `path`: `{path}` is replaced, or the path is appended.
pub fn command_line(cmd: &str, path: &Path) -> Result<Vec<String>, String> {
    let path = path.to_string_lossy();
    let mut words = split(cmd);
    if words.is_empty() {
        return Err("no editor command is set".into());
    }
    if words.iter().any(|w| w.contains("{path}")) {
        for w in &mut words {
            *w = w.replace("{path}", &path);
        }
    } else {
        words.push(path.into_owned());
    }
    Ok(words)
}

/// Short name for the toolbar button.
pub fn display_name(cmd: &str) -> &'static str {
    let words = split(cmd);
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let has = |name: &str| lower.iter().any(|w| w.contains(name));
    // file name without extension, splitting on both separators so Windows paths work anywhere
    let program = lower.first().map(|w| w.rsplit(['/', '\\']).next().unwrap_or(w)).unwrap_or("");
    let program = program.strip_suffix(".exe").or_else(|| program.strip_suffix(".cmd")).unwrap_or(program);
    match program {
        "code" | "code-insiders" => "VS Code",
        "codium" | "vscodium" => "VSCodium",
        "cursor" => "Cursor",
        "zed" | "zeditor" => "Zed",
        "subl" | "sublime_text" => "Sublime Text",
        "idea" | "idea64" => "IntelliJ IDEA",
        "rustrover" | "rustrover64" => "RustRover",
        "fleet" => "Fleet",
        "open" if has("visual studio code") => "VS Code",
        _ => "Editor",
    }
}

/// Starts the editor on `path` (a folder or a file), run in `dir`, without waiting for it.
pub fn launch(cmd: &str, path: &Path, dir: &Path) -> Result<(), String> {
    let words = command_line(cmd, path)?;
    let mut c = if cfg!(windows) {
        // editor launchers such as code.cmd are batch files, which only cmd can run
        let mut c = Command::new("cmd");
        c.arg("/C").args(&words);
        c
    } else {
        let mut c = Command::new(&words[0]);
        c.args(&words[1..]);
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c.current_dir(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = c.spawn().map_err(|e| format!("could not start {}: {e}", words[0]))?;
    // reap it so it does not linger as a zombie
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(cmd: &str) -> Vec<String> {
        command_line(cmd, Path::new("/my repo")).unwrap()
    }

    #[test]
    fn path_is_appended_or_substituted() {
        assert_eq!(line("code"), ["code", "/my repo"]);
        assert_eq!(line("  code   -n "), ["code", "-n", "/my repo"]);
        assert_eq!(line("idea --project={path} --wait"), ["idea", "--project=/my repo", "--wait"]);
        assert_eq!(line(r#"open -a "Visual Studio Code""#), ["open", "-a", "Visual Studio Code", "/my repo"]);
        assert_eq!(line(r"'C:\Program Files\Zed\zed.exe' {path}"), [r"C:\Program Files\Zed\zed.exe", "/my repo"]);
        assert_eq!(line(r#"x """#), ["x", "", "/my repo"]);
        assert!(command_line("   ", Path::new("/r")).is_err());
    }

    #[test]
    fn empty_setting_uses_the_default() {
        assert_eq!(command(""), DEFAULT);
        assert_eq!(command(" zed "), "zed");
        assert_eq!(display_name(DEFAULT), "VS Code");
    }

    #[test]
    fn known_editors_get_names() {
        assert_eq!(display_name("code"), "VS Code");
        assert_eq!(display_name("/usr/bin/codium"), "VSCodium");
        assert_eq!(display_name(r"'C:\Program Files\Zed\zed.exe'"), "Zed");
        assert_eq!(display_name("idea64.exe"), "IntelliJ IDEA");
        assert_eq!(display_name("open -a 'Visual Studio Code'"), "VS Code");
        assert_eq!(display_name("open -a Xcode"), "Editor");
        assert_eq!(display_name("nvim-qt"), "Editor");
    }

    #[cfg(unix)]
    #[test]
    fn launch_runs_the_command_in_the_repo() {
        let dir = tempfile::TempDir::new().unwrap();
        let out = dir.path().join("out");
        let cmd = format!("sh -c 'pwd > \"{}\"; echo \"$0\" >> \"{}\"' {{path}}", out.display(), out.display());
        launch(&cmd, dir.path(), dir.path()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::fs::read_to_string(&out).map(|s| s.lines().count() < 2).unwrap_or(true) {
            assert!(std::time::Instant::now() < deadline, "editor command did not run");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let got = std::fs::read_to_string(&out).unwrap();
        let lines: Vec<&str> = got.lines().collect();
        let canon = |p: &str| Path::new(p).canonicalize().unwrap();
        assert_eq!(canon(lines[0]), canon(&dir.path().to_string_lossy()), "runs in the repo");
        assert_eq!(lines[1], dir.path().to_string_lossy(), "gets the repo path");
        assert!(launch("gitout-no-such-editor-xyz", dir.path(), dir.path()).unwrap_err().contains("could not start"));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_opens_with_the_repo_as_working_folder() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("src").join("a b.rs");
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(&file, "").unwrap();
        let out = dir.path().join("out");
        let cmd = format!("sh -c 'pwd > \"{}\"; echo \"$0\" >> \"{}\"'", out.display(), out.display());
        launch(&cmd, &file, dir.path()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::fs::read_to_string(&out).map(|s| s.lines().count() < 2).unwrap_or(true) {
            assert!(std::time::Instant::now() < deadline, "editor command did not run");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let got = std::fs::read_to_string(&out).unwrap();
        let lines: Vec<&str> = got.lines().collect();
        let canon = |p: &str| Path::new(p).canonicalize().unwrap();
        assert_eq!(canon(lines[0]), canon(&dir.path().to_string_lossy()), "runs in the repo");
        assert_eq!(lines[1], file.to_string_lossy(), "gets the file, spaces and all");
    }
}
