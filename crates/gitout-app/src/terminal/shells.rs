//! The shells a terminal can run, and the one the user prefers.

use std::path::Path;

/// A shell to run in a terminal: a program and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellChoice {
    /// What the dropdown shows ("bash", "PowerShell", …).
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
}

impl ShellChoice {
    fn new(label: &str, program: &str, args: &[&str]) -> Self {
        ShellChoice { label: label.into(), program: program.into(), args: args.iter().map(|a| a.to_string()).collect() }
    }

    /// A shell from a command line as typed in settings ("fish", "/bin/bash --login",
    /// "\"C:\\Program Files\\Git\\bin\\bash.exe\" -i"). `None` when it is blank.
    pub fn from_command(command: &str) -> Option<Self> {
        let mut words = split_command(command).into_iter();
        let program = words.next()?;
        // the file name without extension, whichever separator the path uses
        let name = program.rsplit(['/', '\\']).next().unwrap_or(&program);
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let label = if stem.is_empty() { program.clone() } else { stem.to_string() };
        Some(ShellChoice { label, program, args: words.collect() })
    }

    /// The command line saved in settings for this shell; `from_command` reads it back.
    pub fn command(&self) -> String {
        std::iter::once(&self.program).chain(&self.args).map(|w| quote(w)).collect::<Vec<_>>().join(" ")
    }
}

/// Words of a command line; double quotes group words with spaces.
fn split_command(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in command.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    words.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        words.push(word);
    }
    words
}

fn quote(word: &str) -> String {
    if word.is_empty() || word.contains(char::is_whitespace) { format!("\"{word}\"") } else { word.to_string() }
}

/// The shells listed in `/etc/shells`, in order, without comments or blank lines.
pub fn parse_etc_shells(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect()
}

/// Shells on a Unix system: the login shell (`$SHELL`) first, then those in `/etc/shells` that exist,
/// one per name (`/bin/bash` and `/usr/bin/bash` are the same shell), with plain `sh` last.
pub fn unix_choices(
    login_shell: Option<&str>,
    etc_shells: &[String],
    exists: impl Fn(&str) -> bool,
) -> Vec<ShellChoice> {
    let mut out: Vec<ShellChoice> = Vec::new();
    let candidates =
        login_shell.filter(|s| !s.trim().is_empty()).into_iter().chain(etc_shells.iter().map(String::as_str));
    for program in candidates {
        let Some(choice) = ShellChoice::from_command(program) else { continue };
        // the login shell is trusted as given; listed shells must be installed
        if (out.is_empty() && Some(program) == login_shell || exists(&choice.program))
            && !out.iter().any(|c| c.label == choice.label)
            && !matches!(choice.label.as_str(), "nologin" | "false")
        {
            out.push(choice);
        }
    }
    if let Some(i) = out.iter().position(|c| c.label == "sh") {
        let sh = out.remove(i);
        out.push(sh);
    }
    if out.is_empty() {
        out.push(ShellChoice::new("sh", "/bin/sh", &[]));
    }
    out
}

/// Shells on Windows, those that are installed: PowerShell 7, Windows PowerShell, Command Prompt,
/// Git Bash and WSL. `program_files` is `%ProgramFiles%`; `on_path` finds a program on `PATH`.
pub fn windows_choices(
    program_files: Option<&str>,
    on_path: impl Fn(&str) -> bool,
    exists: impl Fn(&str) -> bool,
) -> Vec<ShellChoice> {
    let mut out = Vec::new();
    if on_path("pwsh.exe") {
        out.push(ShellChoice::new("PowerShell", "pwsh.exe", &["-NoLogo"]));
    }
    out.push(ShellChoice::new("Windows PowerShell", "powershell.exe", &["-NoLogo"]));
    out.push(ShellChoice::new("Command Prompt", "cmd.exe", &[]));
    if let Some(pf) = program_files {
        let bash = format!("{pf}\\Git\\bin\\bash.exe");
        if exists(&bash) {
            out.push(ShellChoice::new("Git Bash", &bash, &["--login", "-i"]));
        }
    }
    if on_path("wsl.exe") {
        out.push(ShellChoice::new("WSL", "wsl.exe", &[]));
    }
    out
}

/// The shells installed on this machine, the system's default first.
pub fn available() -> Vec<ShellChoice> {
    if cfg!(windows) {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let on_path = |exe: &str| std::env::split_paths(&path).any(|d| d.join(exe).is_file());
        let pf = std::env::var("ProgramFiles").ok();
        windows_choices(pf.as_deref(), on_path, |p| Path::new(p).is_file())
    } else {
        let login = std::env::var("SHELL").ok();
        let etc = std::fs::read_to_string("/etc/shells").map(|t| parse_etc_shells(&t)).unwrap_or_default();
        unix_choices(login.as_deref(), &etc, |p| Path::new(p).is_file())
    }
}

/// The shell to start: the saved command line, or the first available shell when none is saved.
pub fn preferred(setting: &str, available: &[ShellChoice]) -> ShellChoice {
    ShellChoice::from_command(setting)
        .map(|custom| available.iter().find(|c| c.command() == setting.trim()).cloned().unwrap_or(custom))
        .or_else(|| available.first().cloned())
        .unwrap_or_else(|| {
            if cfg!(windows) {
                ShellChoice::new("Command Prompt", "cmd.exe", &[])
            } else {
                ShellChoice::new("sh", "/bin/sh", &[])
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ETC: &str = "# /etc/shells: valid login shells\n/bin/sh\n/bin/bash\n/usr/bin/bash\n\n/usr/bin/zsh\n/usr/bin/fish\n/usr/sbin/nologin\n";

    fn labels(v: &[ShellChoice]) -> Vec<&str> {
        v.iter().map(|c| c.label.as_str()).collect()
    }

    #[test]
    fn reads_etc_shells() {
        assert_eq!(
            parse_etc_shells(ETC),
            ["/bin/sh", "/bin/bash", "/usr/bin/bash", "/usr/bin/zsh", "/usr/bin/fish", "/usr/sbin/nologin"]
        );
    }

    #[test]
    fn unix_lists_the_login_shell_first_once_per_name_and_sh_last() {
        let etc = parse_etc_shells(ETC);
        let installed = |p: &str| p != "/usr/bin/fish";
        let v = unix_choices(Some("/usr/bin/zsh"), &etc, installed);
        assert_eq!(labels(&v), ["zsh", "bash", "sh"]);
        assert_eq!(v[1].program, "/bin/bash");
        // no $SHELL: the listed order, sh still last
        assert_eq!(labels(&unix_choices(None, &etc, |_| true)), ["bash", "zsh", "fish", "sh"]);
        // nothing usable: plain sh
        assert_eq!(unix_choices(Some(""), &[], |_| false), vec![ShellChoice::new("sh", "/bin/sh", &[])]);
    }

    #[test]
    fn windows_lists_what_is_installed() {
        let v = windows_choices(Some("C:\\Program Files"), |exe| exe == "pwsh.exe", |p| p.ends_with("bash.exe"));
        assert_eq!(labels(&v), ["PowerShell", "Windows PowerShell", "Command Prompt", "Git Bash"]);
        assert_eq!(v[3].program, "C:\\Program Files\\Git\\bin\\bash.exe");
        assert_eq!(v[3].command(), "\"C:\\Program Files\\Git\\bin\\bash.exe\" --login -i");
        let v = windows_choices(None, |exe| exe == "wsl.exe", |_| false);
        assert_eq!(labels(&v), ["Windows PowerShell", "Command Prompt", "WSL"]);
    }

    #[test]
    fn commands_round_trip_and_custom_ones_are_used_as_typed() {
        let git_bash = ShellChoice::new("Git Bash", "C:\\Program Files\\Git\\bin\\bash.exe", &["--login", "-i"]);
        let back = ShellChoice::from_command(&git_bash.command()).unwrap();
        assert_eq!((back.program.as_str(), back.args.clone()), (git_bash.program.as_str(), git_bash.args.clone()));
        assert_eq!(back.label, "bash");

        let available = vec![ShellChoice::new("zsh", "/usr/bin/zsh", &[]), git_bash.clone()];
        assert_eq!(preferred("", &available).label, "zsh", "nothing saved: the first one");
        assert_eq!(preferred("  ", &available).label, "zsh");
        assert_eq!(preferred(&git_bash.command(), &available).label, "Git Bash", "a listed one keeps its name");
        let custom = preferred("nu --login", &available);
        assert_eq!(
            (custom.label.as_str(), custom.program.as_str(), custom.args.as_slice()),
            ("nu", "nu", &["--login".to_string()][..])
        );
    }
}
