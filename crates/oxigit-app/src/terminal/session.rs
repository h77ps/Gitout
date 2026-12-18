//! One running shell: its process, terminal state and the thread reading its output.

use std::borrow::Cow;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::tty;

use super::shells::ShellChoice;

/// Lines kept above the screen.
pub const SCROLLBACK: usize = 10_000;

/// A grid size in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub lines: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines as usize
    }
    fn screen_lines(&self) -> usize {
        self.lines as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

/// What the shell told us outside the screen contents.
#[derive(Default)]
struct Shared {
    title: Mutex<Option<String>>,
    /// `Some` once the shell has ended, with its exit code when it has one.
    exit: Mutex<Option<Option<i32>>>,
}

/// Receives the terminal's events on the reader thread.
#[derive(Clone)]
pub struct Listener {
    shared: Arc<Shared>,
    sender: Arc<OnceLock<EventLoopSender>>,
    repaint: Arc<dyn Fn() + Send + Sync>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup | Event::Bell | Event::CursorBlinkingChange | Event::MouseCursorDirty => {}
            Event::Title(t) => *self.shared.title.lock().unwrap() = Some(t),
            Event::ResetTitle => *self.shared.title.lock().unwrap() = None,
            Event::ChildExit(status) => *self.shared.exit.lock().unwrap() = Some(status.code()),
            Event::Exit => {
                let mut exit = self.shared.exit.lock().unwrap();
                if exit.is_none() {
                    *exit = Some(None);
                }
            }
            // answers to queries the shell makes (cursor position, device attributes)
            Event::PtyWrite(text) => {
                if let Some(s) = self.sender.get() {
                    let _ = s.send(Msg::Input(Cow::Owned(text.into_bytes())));
                }
            }
            _ => {}
        }
        (self.repaint)();
    }
}

/// A shell running in a terminal.
pub struct Session {
    pub term: Arc<FairMutex<Term<Listener>>>,
    sender: EventLoopSender,
    shared: Arc<Shared>,
    size: Size,
    cell: (u16, u16),
    pub shell: ShellChoice,
}

impl Session {
    /// Starts `shell` in `cwd` on a grid of `size`; `repaint` is called whenever there is something
    /// new to draw.
    pub fn spawn(
        shell: &ShellChoice,
        cwd: &Path,
        size: Size,
        repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<Session> {
        // on Windows the options have more fields (escape_args)
        #[allow(clippy::needless_update)]
        let options = tty::Options {
            shell: Some(tty::Shell::new(shell.program.clone(), shell.args.clone())),
            working_directory: Some(cwd.to_path_buf()),
            drain_on_exit: true,
            env: [("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "Oxigit")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Default::default()
        };
        let cell = (8, 16);
        let pty = tty::new(&options, window_size(size, cell), 0)?;
        let shared = Arc::new(Shared::default());
        let sender = Arc::new(OnceLock::new());
        let listener = Listener { shared: shared.clone(), sender: sender.clone(), repaint };
        let config = Config { scrolling_history: SCROLLBACK, ..Config::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let channel = event_loop.channel();
        let _ = sender.set(channel.clone());
        event_loop.spawn();
        Ok(Session { term, sender: channel, shared, size, cell, shell: shell.clone() })
    }

    /// Sends input to the shell, scrolling back down to the prompt.
    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return;
        }
        self.term.lock().scroll_display(Scroll::Bottom);
        let _ = self.sender.send(Msg::Input(Cow::Owned(bytes)));
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Fits the grid to `size` cells of `cell` pixels; does nothing when unchanged.
    pub fn resize(&mut self, size: Size, cell: (u16, u16)) {
        let size = Size { cols: size.cols.max(2), lines: size.lines.max(1) };
        if size == self.size && cell == self.cell {
            return;
        }
        self.size = size;
        self.cell = cell;
        self.term.lock().resize(size);
        let _ = self.sender.send(Msg::Resize(window_size(size, cell)));
    }

    /// Scrolls through the history: positive goes back (up).
    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }

    /// The title the shell set, if any.
    pub fn title(&self) -> Option<String> {
        self.shared.title.lock().unwrap().clone().filter(|t| !t.trim().is_empty())
    }

    /// `Some` once the shell has ended, with its exit code when it has one.
    pub fn exited(&self) -> Option<Option<i32>> {
        *self.shared.exit.lock().unwrap()
    }

    /// The selected text, if any.
    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|s| !s.is_empty())
    }

    /// The text on screen, one line per row, trailing blanks removed (for the Unix-only tests).
    #[cfg(all(test, unix))]
    pub fn screen_text(&self) -> String {
        use alacritty_terminal::index::{Column, Line};
        let term = self.term.lock();
        let grid = term.grid();
        let mut lines: Vec<String> = (0..grid.screen_lines() as i32)
            .map(|l| {
                let row = &grid[Line(l)];
                (0..grid.columns()).map(|c| row[Column(c)].c).collect::<String>().trim_end().to_string()
            })
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }
}

impl Drop for Session {
    /// Stops the reader thread, which ends the shell (it gets SIGHUP, as when a terminal closes).
    fn drop(&mut self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}

fn window_size(size: Size, cell: (u16, u16)) -> WindowSize {
    WindowSize { num_lines: size.lines, num_cols: size.cols, cell_width: cell.0, cell_height: cell.1 }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn sh(script: &str) -> ShellChoice {
        ShellChoice { label: "sh".into(), program: "/bin/sh".into(), args: vec!["-c".into(), script.into()] }
    }

    fn wait_for_exit(s: &Session) -> Option<i32> {
        let start = Instant::now();
        loop {
            if let Some(code) = s.exited() {
                return code;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "the shell did not exit");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn runs_a_shell_shows_its_output_and_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        let size = Size { cols: 40, lines: 5 };
        let s = Session::spawn(&sh("printf 'hello\\n'; exit 3"), dir.path(), size, Arc::new(|| {})).unwrap();
        assert_eq!(wait_for_exit(&s), Some(3));
        assert_eq!(s.screen_text(), "hello");
    }

    #[test]
    fn starts_in_the_given_folder_and_takes_input() {
        let dir = tempfile::tempdir().unwrap();
        let s = Session::spawn(
            &sh("read x; pwd; echo \"got $x\""),
            dir.path(),
            Size { cols: 120, lines: 6 },
            Arc::new(|| {}),
        )
        .unwrap();
        s.write(*b"typed\r");
        assert_eq!(wait_for_exit(&s), Some(0));
        let canonical = dir.path().canonicalize().unwrap();
        let text = s.screen_text();
        assert!(text.contains(&canonical.display().to_string()), "{text}");
        assert!(text.contains("got typed"), "{text}");
    }

    #[test]
    fn resizing_changes_the_grid() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::spawn(&sh("sleep 5"), dir.path(), Size { cols: 20, lines: 4 }, Arc::new(|| {})).unwrap();
        s.resize(Size { cols: 50, lines: 9 }, (9, 18));
        let t = s.term.lock();
        assert_eq!((t.columns(), t.screen_lines()), (50, 9));
    }
}
