//! Thin wrapper around the system `git` executable.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crate::error::{Error, Result};

/// Record of a finished git invocation, passed to the command logger.
#[derive(Debug, Clone)]
pub struct CommandRecord {
    pub args: Vec<String>,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub duration: Duration,
    /// When the command finished.
    pub finished: SystemTime,
}

impl CommandRecord {
    /// The command as it could be pasted into a POSIX shell.
    pub fn command_line(&self) -> String {
        let mut line = String::from("git");
        for a in &self.args {
            line.push(' ');
            line.push_str(&shell_word(a));
        }
        line
    }
}

/// Quotes `arg` for a POSIX shell, leaving plain words alone.
pub fn shell_word(arg: &str) -> String {
    let plain = !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:@%+,^~".contains(c));
    if plain { arg.to_string() } else { format!("'{}'", arg.replace('\'', r"'\''")) }
}

pub type Logger = Arc<dyn Fn(&CommandRecord) + Send + Sync>;

#[derive(Debug, Clone)]
pub struct CmdOutput {
    pub stdout: String,
    pub stderr: String,
    pub success: bool,
}

impl CmdOutput {
    /// Combined human-readable output (stdout then stderr), trimmed.
    pub fn text(&self) -> String {
        let mut s = self.stdout.trim_end().to_string();
        let e = self.stderr.trim_end();
        if !e.is_empty() {
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(e);
        }
        s
    }
}

/// Runs git commands in a working directory with a non-interactive environment.
#[derive(Clone)]
pub struct GitCli {
    workdir: PathBuf,
    env: Vec<(String, String)>,
    logger: Option<Logger>,
}

impl std::fmt::Debug for GitCli {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitCli").field("workdir", &self.workdir).finish()
    }
}

/// Returns `git --version` output, or [`Error::GitMissing`].
pub fn git_version() -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.arg("--version");
    hide_console(&mut cmd);
    match cmd.output() {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Ok(o) => Err(Error::Command {
            command: "--version".into(),
            message: String::from_utf8_lossy(&o.stderr).trim().to_string(),
        }),
        Err(_) => Err(Error::GitMissing),
    }
}

#[cfg(windows)]
fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_cmd: &mut Command) {}

/// Formats a path for use inside a shell command that git runs via `sh -c`
/// (editors, exec lines). Forward slashes work on every platform git supports.
pub fn shell_quote_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    format!("'{}'", s.replace('\'', r"'\''"))
}

impl GitCli {
    pub fn new(workdir: impl Into<PathBuf>) -> Self {
        GitCli { workdir: workdir.into(), env: Vec::new(), logger: None }
    }

    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    pub fn set_logger(&mut self, logger: Option<Logger>) {
        self.logger = logger;
    }

    /// Adds an environment variable to every invocation.
    pub fn set_env(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        self.env.retain(|(k, _)| *k != key);
        self.env.push((key, value.into()));
    }

    /// Clone that does not report its commands to the logger (bookkeeping the user did not ask for).
    pub fn quiet(&self) -> GitCli {
        GitCli { logger: None, ..self.clone() }
    }

    /// Clone with extra environment variables (for a single operation).
    pub fn with_env(&self, vars: &[(&str, String)]) -> GitCli {
        let mut c = self.clone();
        for (k, v) in vars {
            c.set_env(*k, v.clone());
        }
        c
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new("git");
        cmd.args(args)
            .current_dir(&self.workdir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", ":")
            .env("GIT_MERGE_AUTOEDIT", "no")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE");
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        hide_console(&mut cmd);
        cmd
    }

    fn log(&self, args: &[&str], out: &CmdOutput, start: Instant) {
        if let Some(l) = &self.logger {
            l(&CommandRecord {
                args: args.iter().map(|s| s.to_string()).collect(),
                success: out.success,
                stdout: out.stdout.clone(),
                stderr: out.stderr.clone(),
                duration: start.elapsed(),
                finished: SystemTime::now(),
            });
        }
    }

    fn check(args: &[&str], out: CmdOutput) -> Result<CmdOutput> {
        if out.success {
            Ok(out)
        } else {
            let msg = out.text();
            Err(Error::Command {
                command: args.first().copied().unwrap_or("").to_string(),
                message: if msg.is_empty() { "unknown error".into() } else { msg },
            })
        }
    }

    /// Runs git, returning output regardless of exit status.
    pub fn run_unchecked(&self, args: &[&str], stdin: Option<&[u8]>) -> Result<CmdOutput> {
        let start = Instant::now();
        let mut cmd = self.command(args);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut child = cmd
            .spawn()
            .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Error::GitMissing } else { Error::Io(e) })?;
        if let Some(data) = stdin {
            let mut si = child.stdin.take().expect("stdin piped");
            let data = data.to_vec();
            // write on a thread so large inputs cannot deadlock against output
            std::thread::spawn(move || {
                let _ = si.write_all(&data);
            });
        }
        let o = child.wait_with_output()?;
        let out = CmdOutput {
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
            success: o.status.success(),
        };
        self.log(args, &out, start);
        Ok(out)
    }

    /// Runs git and fails on a non-zero exit status.
    pub fn run(&self, args: &[&str]) -> Result<CmdOutput> {
        Self::check(args, self.run_unchecked(args, None)?)
    }

    pub fn run_with_stdin(&self, args: &[&str], stdin: &[u8]) -> Result<CmdOutput> {
        Self::check(args, self.run_unchecked(args, Some(stdin))?)
    }

    /// Runs git, streaming stderr (progress) line by line to `progress`.
    /// Carriage returns are treated as line breaks so progress meters update.
    pub fn run_streaming(&self, args: &[&str], progress: &mut dyn FnMut(&str)) -> Result<CmdOutput> {
        let start = Instant::now();
        let mut cmd = self.command(args);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Error::GitMissing } else { Error::Io(e) })?;
        let mut so = child.stdout.take().expect("stdout piped");
        let out_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = so.read_to_end(&mut buf);
            buf
        });
        let mut se = child.stderr.take().expect("stderr piped");
        let mut stderr_all = Vec::new();
        let mut line = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = se.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            for &b in &chunk[..n] {
                stderr_all.push(b);
                if b == b'\n' || b == b'\r' {
                    if !line.is_empty() {
                        progress(&String::from_utf8_lossy(&line));
                        line.clear();
                    }
                } else {
                    line.push(b);
                }
            }
        }
        if !line.is_empty() {
            progress(&String::from_utf8_lossy(&line));
        }
        let status = child.wait()?;
        let stdout = out_thread.join().unwrap_or_default();
        // Keep only final states of progress lines in the stored stderr.
        let stderr = String::from_utf8_lossy(&stderr_all)
            .split('\n')
            .map(|l| l.rsplit('\r').next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        let out =
            CmdOutput { stdout: String::from_utf8_lossy(&stdout).into_owned(), stderr, success: status.success() };
        self.log(args, &out, start);
        Self::check(args, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_path_escapes() {
        assert_eq!(shell_quote_path(Path::new("/a b/c")), "'/a b/c'");
        assert_eq!(shell_quote_path(Path::new("/it's")), r"'/it'\''s'");
        assert_eq!(shell_quote_path(Path::new(r"C:\x\y")), "'C:/x/y'");
    }

    #[test]
    fn command_lines_are_shell_quoted() {
        let rec = |args: &[&str]| CommandRecord {
            args: args.iter().map(|s| s.to_string()).collect(),
            success: true,
            stdout: String::new(),
            stderr: String::new(),
            duration: Duration::ZERO,
            finished: SystemTime::UNIX_EPOCH,
        };
        assert_eq!(rec(&["status", "--porcelain=v2", "-z"]).command_line(), "git status --porcelain=v2 -z");
        assert_eq!(
            rec(&["stash", "push", "-m", "wip: it's done"]).command_line(),
            r"git stash push -m 'wip: it'\''s done'"
        );
        assert_eq!(rec(&["checkout", "stash@{0}", ""]).command_line(), "git checkout 'stash@{0}' ''");
        assert_eq!(rec(&["add", "--", "a b.txt", "$HOME"]).command_line(), "git add -- 'a b.txt' '$HOME'");
    }

    #[test]
    fn output_text_combines() {
        let o = CmdOutput { stdout: "a\n".into(), stderr: "b\n".into(), success: true };
        assert_eq!(o.text(), "a\nb");
    }

    #[test]
    fn failing_command_is_error() {
        let d = std::env::temp_dir();
        let cli = GitCli::new(&d);
        assert!(cli.run(&["definitely-not-a-command"]).is_err());
    }

    #[test]
    fn streaming_reports_progress_lines() {
        let d = std::env::temp_dir();
        let cli = GitCli::new(&d);
        let mut lines = Vec::new();
        let r = cli.run_streaming(&["--version"], &mut |l| lines.push(l.to_string()));
        assert!(r.unwrap().stdout.starts_with("git version"));
    }
}
