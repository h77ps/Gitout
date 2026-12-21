//! The log file: one `gitout.log` next to the settings, never larger than [`MAX_BYTES`]. When a line would
//! take it past that, the oldest half of it is dropped (at a line boundary) and the newest half kept.
//!
//! Gitout's own messages are kept from Info up (Debug with `GITOUT_LOG=debug`), other crates' (egui, wgpu,
//! winit, …) from Warn up. Panics are logged too.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gitout_core::cli::CommandRecord;

/// The largest the log file gets.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;
pub const FILE_NAME: &str = "gitout.log";
/// How much of git's error output goes into the log for a failed command.
const MAX_STDERR: usize = 2000;

/// A file that drops its oldest half before it would grow past `max` bytes.
struct CappedFile {
    path: PathBuf,
    file: Option<File>,
    len: u64,
    max: u64,
}

impl CappedFile {
    fn open(path: PathBuf, max: u64) -> std::io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let len = file.metadata()?.len();
        Ok(Self { path, file: Some(file), len, max })
    }

    fn write_line(&mut self, line: &str) {
        let mut line = line.trim_end_matches('\n').to_string();
        let max = usize::try_from(self.max).unwrap_or(usize::MAX).saturating_sub(1);
        if line.len() > max {
            let mut cut = max.saturating_sub('…'.len_utf8());
            while !line.is_char_boundary(cut) {
                cut -= 1;
            }
            line.truncate(cut);
            line.push('…');
        }
        line.push('\n');
        let n = line.len() as u64;
        if self.len + n > self.max {
            // another Gitout may have trimmed it already
            let actual = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(self.len);
            if actual + n > self.max {
                self.trim(n);
            } else {
                self.len = actual;
            }
        }
        if let Some(f) = &mut self.file
            && f.write_all(line.as_bytes()).is_ok()
        {
            self.len += n;
        }
    }

    /// Keeps the newest half of the file (less if `room` more bytes would not fit after it), from the start
    /// of a line, rewriting it in place.
    fn trim(&mut self, room: u64) {
        self.file = None;
        let text = std::fs::read(&self.path).unwrap_or_default();
        let budget = (self.max / 2).min(self.max.saturating_sub(room));
        let from = text.len().saturating_sub(usize::try_from(budget).unwrap_or(usize::MAX));
        let keep = match text[from..].iter().position(|&b| b == b'\n') {
            Some(i) if from > 0 => &text[from + i + 1..],
            _ if from == 0 => &text[..],
            _ => &[][..],
        };
        if let Ok(mut f) = OpenOptions::new().create(true).write(true).truncate(true).open(&self.path) {
            let _ = f.write_all(keep);
        }
        self.file = OpenOptions::new().create(true).append(true).open(&self.path).ok();
        self.len = self.file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
    }
}

struct Logger {
    out: Mutex<CappedFile>,
    own_level: log::LevelFilter,
}

/// Whether a message from `target` (a module path) at `level` goes into the log.
fn wanted(target: &str, level: log::Level, own_level: log::LevelFilter) -> bool {
    let own = target == "gitout" || target.starts_with("gitout::") || target.starts_with("gitout_core");
    level <= if own { own_level } else { log::LevelFilter::Warn }
}

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        wanted(m.target(), m.level(), self.own_level)
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line =
            format!("{} {:<5} {}: {}", timestamp(SystemTime::now()), record.level(), record.target(), record.args());
        if let Ok(mut out) = self.out.lock() {
            out.write_line(&line);
        }
    }

    fn flush(&self) {}
}

/// Starts logging to `dir/gitout.log` and logs panics; returns the log file, or `None` when it cannot be
/// opened (Gitout then runs without a log).
pub fn init(dir: &Path) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    let path = dir.join(FILE_NAME);
    let out = CappedFile::open(path.clone(), MAX_BYTES).ok()?;
    let own_level = match std::env::var("GITOUT_LOG").as_deref() {
        Ok("debug") => log::LevelFilter::Debug,
        Ok("trace") => log::LevelFilter::Trace,
        _ => log::LevelFilter::Info,
    };
    log::set_boxed_logger(Box::new(Logger { out: Mutex::new(out), own_level })).ok()?;
    log::set_max_level(own_level.max(log::LevelFilter::Warn));
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let backtrace = std::backtrace::Backtrace::force_capture();
        log::error!("panic in thread {}: {info}\n{backtrace}", thread.name().unwrap_or("unnamed"));
        default_hook(info);
    }));
    Some(path)
}

/// The log file's folder: the one the settings are in.
pub fn dir() -> Option<PathBuf> {
    eframe::storage_dir("Gitout")
}

/// Logs a git command Gitout ran: Info when it worked, Warn with git's error output when it did not.
pub fn log_command(repo: &str, rec: &CommandRecord) {
    let line = command_line(repo, rec);
    if rec.success {
        log::info!(target: "gitout::git", "{line}");
    } else {
        log::warn!(target: "gitout::git", "{line}");
    }
}

fn command_line(repo: &str, rec: &CommandRecord) -> String {
    let ms = rec.duration.as_millis();
    let cmd = hide_passwords(&rec.command_line());
    if rec.success {
        return format!("{repo}: {cmd} (ok, {ms} ms)");
    }
    let mut err = rec.stderr.trim().to_string();
    if err.len() > MAX_STDERR {
        let mut cut = MAX_STDERR;
        while !err.is_char_boundary(cut) {
            cut -= 1;
        }
        err.truncate(cut);
        err.push('…');
    }
    let err = hide_passwords(&err).replace('\n', "\n    ");
    format!("{repo}: {cmd} (failed, {ms} ms)\n    {err}")
}

/// Replaces the user and password in URLs (`https://user:token@host` → `https://***@host`).
pub fn hide_passwords(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let (before, after) = rest.split_at(i + 3);
        out.push_str(before);
        // the authority ends at the first character that cannot be in it
        let end = after.find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"').unwrap_or(after.len());
        match after[..end].rfind('@') {
            Some(at) => {
                out.push_str("***");
                rest = &after[at..];
            }
            None => rest = after,
        }
    }
    out.push_str(rest);
    out
}

/// `2026-12-23T04:26:40.250Z`.
fn timestamp(t: SystemTime) -> String {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let secs = d.as_secs() as i64;
    let (days, day_secs) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // days to a civil date (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        day_secs / 3600,
        day_secs % 3600 / 60,
        day_secs % 60,
        d.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(p: &Path) -> u64 {
        std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
    }

    #[test]
    fn the_file_never_grows_past_the_limit_and_keeps_its_newest_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut f = CappedFile::open(path.clone(), 100).unwrap();
        for i in 0..20 {
            f.write_line(&format!("line {i:02} xxxxxxxxxxxxxxxxxxxx")); // 29 bytes with the newline
            assert!(size(&path) <= 100, "after line {i}: {}", size(&path));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("line "), "whole lines only: {text}");
        assert!(text.ends_with("line 18 xxxxxxxxxxxxxxxxxxxx\nline 19 xxxxxxxxxxxxxxxxxxxx\n"), "{text}");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1, "one file");
    }

    #[test]
    fn reopening_appends_and_counts_what_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut f = CappedFile::open(path.clone(), 100).unwrap();
        for i in 0..8 {
            f.write_line(&format!("old {i}")); // 6 bytes each
        }
        drop(f);
        let mut f = CappedFile::open(path.clone(), 100).unwrap();
        f.write_line(&"n".repeat(59));
        assert!(size(&path) <= 100, "{}", size(&path));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("old 0") && text.contains("old 7\n"), "oldest dropped, newest kept: {text}");
        assert!(text.ends_with(&format!("{}\n", "n".repeat(59))));
    }

    #[test]
    fn a_line_longer_than_the_limit_is_cut() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut f = CappedFile::open(path.clone(), 50).unwrap();
        f.write_line(&"é".repeat(100));
        assert!(size(&path) <= 50, "{}", size(&path));
        assert!(std::fs::read_to_string(&path).unwrap().ends_with("…\n"));
    }

    #[test]
    fn passwords_in_urls_are_hidden() {
        assert_eq!(
            hide_passwords("git push https://me:ghp_secret@github.com/o/r.git main"),
            "git push https://***@github.com/o/r.git main"
        );
        assert_eq!(hide_passwords("fatal: 'https://tok@host/x' not found"), "fatal: 'https://***@host/x' not found");
        assert_eq!(hide_passwords("git clone git@github.com:o/r.git"), "git clone git@github.com:o/r.git");
        assert_eq!(hide_passwords("ssh://host/a@b https://h/x"), "ssh://host/a@b https://h/x");
        assert_eq!(hide_passwords("no urls"), "no urls");
    }

    #[test]
    fn only_warnings_from_other_crates_are_kept() {
        let info = log::LevelFilter::Info;
        assert!(wanted("gitout", log::Level::Info, info));
        assert!(wanted("gitout::git", log::Level::Info, info));
        assert!(wanted("gitout_core::ops", log::Level::Info, info));
        assert!(!wanted("gitout::tab", log::Level::Debug, info));
        assert!(wanted("gitout::tab", log::Level::Debug, log::LevelFilter::Debug));
        assert!(!wanted("wgpu_core::device", log::Level::Info, info));
        assert!(wanted("wgpu_core::device", log::Level::Warn, info));
        assert!(!wanted("gitoutish", log::Level::Info, info));
    }

    #[test]
    fn commands_are_logged_with_the_result_and_errors() {
        let rec = |success, stderr: &str| CommandRecord {
            args: vec!["push".into(), "https://u:p@h/r".into()],
            success,
            stdout: "lots of output".into(),
            stderr: stderr.into(),
            duration: Duration::from_millis(1234),
            finished: SystemTime::now(),
        };
        assert_eq!(command_line("shop", &rec(true, "")), "shop: git push https://***@h/r (ok, 1234 ms)");
        assert_eq!(
            command_line("shop", &rec(false, "error: rejected\nhint: pull first\n")),
            "shop: git push https://***@h/r (failed, 1234 ms)\n    error: rejected\n    hint: pull first"
        );
        let long = command_line("shop", &rec(false, &"x".repeat(5000)));
        assert!(long.len() < MAX_STDERR + 100 && long.ends_with('…'));
    }

    #[test]
    fn timestamps_are_utc() {
        let at = |s: f64| timestamp(UNIX_EPOCH + Duration::from_secs_f64(s));
        assert_eq!(at(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(at(951_782_400.0), "2000-02-29T00:00:00.000Z");
        assert_eq!(at(1_798_000_000.25), "2026-12-23T04:26:40.250Z");
        assert_eq!(at(4_102_444_799.0), "2099-12-31T23:59:59.000Z");
    }
}
