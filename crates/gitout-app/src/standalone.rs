//! Running as git's difftool or mergetool: one window showing only that tool.
//!
//! `gitout --difftool LOCAL REMOTE [PATH]` and `gitout --mergetool BASE LOCAL REMOTE MERGED`, as
//! registered by `gitout_core::gittools`. The merge tool exits with 0 after "Save and mark
//! resolved" and 1 otherwise, so git (with `trustExitCode`) knows whether the file was resolved.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use egui::Ui;
use gitout_core::model::{ConflictVersions, DiffTarget, FileVersions};
use gitout_core::{MAX_TOOL_FILE_BYTES, Op};

use crate::settings::Settings;
use crate::tab::{Action, DiffToolState, MergeToolState, View};
use crate::views::{difftool, merge};
use crate::worker::{FileToolData, MergeToolData, Options};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolArgs {
    Diff { local: PathBuf, remote: PathBuf, path: Option<String> },
    Merge { base: PathBuf, local: PathBuf, remote: PathBuf, merged: PathBuf },
}

/// The tool mode asked for on the command line, if any.
pub fn parse(args: &[String]) -> Option<Result<ToolArgs, String>> {
    let rest = |n: usize| -> Vec<PathBuf> { args.iter().skip(2).take(n).map(PathBuf::from).collect() };
    match args.get(1).map(String::as_str)? {
        "--difftool" => Some(match args.len() {
            4 | 5 => {
                let p = rest(2);
                Ok(ToolArgs::Diff { local: p[0].clone(), remote: p[1].clone(), path: args.get(4).cloned() })
            }
            _ => Err("usage: gitout --difftool LOCAL REMOTE [PATH]".into()),
        }),
        "--mergetool" => Some(match args.len() {
            6 => {
                let p = rest(4);
                Ok(ToolArgs::Merge {
                    base: p[0].clone(),
                    local: p[1].clone(),
                    remote: p[2].clone(),
                    merged: p[3].clone(),
                })
            }
            _ => Err("usage: gitout --mergetool BASE LOCAL REMOTE MERGED".into()),
        }),
        _ => None,
    }
}

/// A file's text; a missing file (or /dev/null) reads as empty.
fn read(path: &Path) -> Result<String, String> {
    match std::fs::read(path) {
        Ok(b) if b.len() > MAX_TOOL_FILE_BYTES => Err(format!("{} is too large to show here", path.display())),
        Ok(b) if b[..b.len().min(8000)].contains(&0) => Err(format!("{} is a binary file", path.display())),
        Ok(b) => String::from_utf8(b).map_err(|_| format!("{} is not UTF-8 text", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

// one of these exists per window, so the size of the larger variant does not matter
#[allow(clippy::large_enum_variant)]
enum Mode {
    Diff { state: Option<DiffToolState>, old: String, new: String, path: String },
    Merge { state: Option<MergeToolState>, merged: PathBuf },
}

pub struct ToolApp {
    mode: Mode,
    options: Options,
    exit: Arc<AtomicI32>,
    error: Option<String>,
}

impl ToolApp {
    fn new(args: ToolArgs, options: Options, exit: Arc<AtomicI32>) -> ToolApp {
        let mode = match args {
            ToolArgs::Diff { local, remote, path } => {
                let path = path.unwrap_or_else(|| remote.to_string_lossy().into_owned());
                let mut state = DiffToolState::new(DiffTarget::Unstaged, path.clone(), View::Changes);
                state.external = false;
                let (old, new) = match (read(&local), read(&remote)) {
                    (Ok(o), Ok(n)) => (o, n),
                    (Err(e), _) | (_, Err(e)) => {
                        state.accept(Err(e));
                        (String::new(), String::new())
                    }
                };
                let mut mode = Mode::Diff { state: Some(state), old, new, path };
                if let Mode::Diff { state: Some(s), .. } = &mode
                    && s.data.is_none()
                {
                    reload_diff(&mut mode, &options);
                }
                mode
            }
            ToolArgs::Merge { base, local, remote, merged } => {
                let path = merged.to_string_lossy().into_owned();
                let mut state = MergeToolState::new(path.clone(), View::Changes);
                state.external = false;
                let (ours_label, theirs_label) =
                    repo_labels(&merged).unwrap_or_else(|| ("Local".into(), "Remote".into()));
                let data = (|| -> Result<Box<MergeToolData>, String> {
                    let v = ConflictVersions {
                        path: path.clone(),
                        base: Some(read(&base)?),
                        ours: Some(read(&local)?),
                        theirs: Some(read(&remote)?),
                        ours_label,
                        theirs_label,
                    };
                    MergeToolData::build(v, &options).map(Box::new)
                })();
                state.accept(data);
                Mode::Merge { state: Some(state), merged }
            }
        };
        ToolApp { mode, options, exit, error: None }
    }

    pub fn title(args: &ToolArgs) -> String {
        match args {
            ToolArgs::Diff { path: Some(p), .. } => format!("Gitout — diff {p}"),
            ToolArgs::Diff { remote, .. } => format!("Gitout — diff {}", remote.display()),
            ToolArgs::Merge { merged, .. } => format!("Gitout — merge {}", merged.display()),
        }
    }

    /// Handles what the tool view asked for. Returns whether the window should close.
    fn handle(&mut self, actions: Vec<Action>) -> bool {
        let mut close = false;
        for a in actions {
            match (a, &mut self.mode) {
                (Action::CloseDiffTool | Action::CloseMergeTool, _) => close = true,
                (Action::ReloadDiffTool, mode @ Mode::Diff { .. }) => reload_diff(mode, &self.options),
                (Action::Run(Op::SaveMergeResult { content, mark_resolved, .. }), Mode::Merge { merged, .. }) => {
                    match std::fs::write(&*merged, content) {
                        Ok(()) if mark_resolved => {
                            self.exit.store(0, Ordering::SeqCst);
                            close = true;
                        }
                        Ok(()) => {}
                        Err(e) => self.error = Some(format!("Could not save {}: {e}", merged.display())),
                    }
                }
                _ => {}
            }
        }
        close
    }

    fn unsaved(&self) -> bool {
        match &self.mode {
            Mode::Merge { state: Some(s), .. } => matches!(&s.tool, Some(Ok(t)) if t.state.unsaved()),
            _ => false,
        }
    }
}

/// Branch names for the two sides when `merged` is a conflicted file in a repository, as the
/// tool inside Gitout shows them.
fn repo_labels(merged: &Path) -> Option<(String, String)> {
    let abs = std::env::current_dir().ok()?.join(merged);
    let repo = gitout_core::Repo::open(abs.parent()?).ok()?;
    let workdir = repo.workdir().canonicalize().ok()?;
    let abs = abs.parent()?.canonicalize().ok()?.join(abs.file_name()?);
    let rel = abs.strip_prefix(workdir).ok()?.to_string_lossy().replace('\\', "/");
    let v = repo.conflict_versions(&rel).ok()?;
    Some((v.ours_label, v.theirs_label))
}

fn reload_diff(mode: &mut Mode, options: &Options) {
    if let Mode::Diff { state: Some(s), old, new, path } = mode {
        let v = FileVersions {
            path: path.clone(),
            old: Some(old.clone()),
            new: Some(new.clone()),
            old_label: "Local".into(),
            new_label: "Remote".into(),
        };
        s.accept(Ok(Box::new(FileToolData::build(v, s.ignore_whitespace, options))));
    }
}

impl eframe::App for ToolApp {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // closing the window with unsaved merge changes asks first
        if ctx.input(|i| i.viewport().close_requested())
            && self.unsaved()
            && let Mode::Merge { state: Some(s), .. } = &mut self.mode
            && let Some(Ok(t)) = &mut s.tool
            && !t.confirm_close
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            t.confirm_close = true;
        }
        let mut actions = Vec::new();
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if let Some(e) = &self.error {
                ui.colored_label(crate::theme::ERROR, e);
            }
            match &mut self.mode {
                Mode::Diff { state, .. } => difftool::show(ui, state, &mut actions),
                Mode::Merge { state, .. } => merge::show(ui, state, &mut actions),
            }
        });
        if self.handle(actions) {
            // the confirmation was already given in the view; do not ask again
            if let Mode::Merge { state: Some(s), .. } = &mut self.mode
                && let Some(Ok(t)) = &mut s.tool
            {
                t.state.mark_saved();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Runs the tool window and returns the process exit code.
pub fn run(args: ToolArgs) -> i32 {
    let exit = Arc::new(AtomicI32::new(match args {
        ToolArgs::Diff { .. } => 0,
        ToolArgs::Merge { .. } => 1,
    }));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(ToolApp::title(&args))
            .with_app_id("gitout")
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([800.0, 500.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("bundled icon is a valid PNG"),
            ),
        ..Default::default()
    };
    let code = exit.clone();
    let result = eframe::run_native(
        "Gitout",
        options,
        Box::new(move |cc| {
            let settings: Settings =
                cc.storage.and_then(|s| eframe::get_value(s, crate::app::SETTINGS_KEY)).unwrap_or_default();
            crate::theme::install(&cc.egui_ctx);
            cc.egui_ctx.set_theme(if settings.dark { egui::Theme::Dark } else { egui::Theme::Light });
            cc.egui_ctx.set_zoom_factor(settings.zoom.clamp(0.5, 3.0));
            Ok(Box::new(ToolApp::new(args, settings.worker_options(), code)))
        }),
    );
    if let Err(e) = result {
        eprintln!("gitout: {e}");
        return 2;
    }
    exit.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_tool_modes() {
        assert_eq!(parse(&args(&["gitout"])), None);
        assert_eq!(parse(&args(&["gitout", "/repo"])), None);
        assert_eq!(
            parse(&args(&["gitout", "--difftool", "a", "b", "src/x.rs"])),
            Some(Ok(ToolArgs::Diff { local: "a".into(), remote: "b".into(), path: Some("src/x.rs".into()) }))
        );
        assert!(matches!(
            parse(&args(&["gitout", "--difftool", "a", "b"])),
            Some(Ok(ToolArgs::Diff { path: None, .. }))
        ));
        assert_eq!(
            parse(&args(&["gitout", "--mergetool", "b", "l", "r", "m"])),
            Some(Ok(ToolArgs::Merge { base: "b".into(), local: "l".into(), remote: "r".into(), merged: "m".into() }))
        );
        assert!(matches!(parse(&args(&["gitout", "--mergetool", "b", "l"])), Some(Err(_))));
        assert!(matches!(parse(&args(&["gitout", "--difftool"])), Some(Err(_))));
    }

    fn files(dir: &Path, contents: &[(&str, &str)]) -> Vec<PathBuf> {
        contents
            .iter()
            .map(|(name, text)| {
                let p = dir.join(name);
                std::fs::write(&p, text).unwrap();
                p
            })
            .collect()
    }

    #[test]
    fn merge_mode_saves_to_merged_and_exits_zero_only_when_resolved() {
        let dir = tempfile::TempDir::new().unwrap();
        let p = files(dir.path(), &[("base", "a\nb\n"), ("local", "a\nL\n"), ("remote", "a\nR\n"), ("merged", "x")]);
        let exit = Arc::new(AtomicI32::new(1));
        let a = ToolArgs::Merge { base: p[0].clone(), local: p[1].clone(), remote: p[2].clone(), merged: p[3].clone() };
        let mut app = ToolApp::new(a, Options::default(), exit.clone());
        let save = |resolved| {
            vec![Action::Run(Op::SaveMergeResult {
                path: String::new(),
                content: "a\nL\nR\n".into(),
                mark_resolved: resolved,
            })]
        };
        assert!(!app.handle(save(false)), "plain save keeps the window open");
        assert_eq!(std::fs::read_to_string(&p[3]).unwrap(), "a\nL\nR\n");
        assert_eq!(exit.load(Ordering::SeqCst), 1);
        assert!(app.handle(save(true)));
        assert_eq!(exit.load(Ordering::SeqCst), 0);
        assert!(app.handle(vec![Action::CloseMergeTool]));
    }

    #[test]
    fn diff_mode_loads_both_files_and_reloads_for_whitespace() {
        let dir = tempfile::TempDir::new().unwrap();
        let p = files(dir.path(), &[("l", "f(a, b)\n"), ("r", "f(a,  b)\n")]);
        let a = ToolArgs::Diff { local: p[0].clone(), remote: dir.path().join("missing"), path: Some("x.rs".into()) };
        let app = ToolApp::new(a, Options::default(), Arc::new(AtomicI32::new(0)));
        let Mode::Diff { state: Some(s), .. } = &app.mode else { panic!() };
        let Some(Ok(d)) = &s.data else { panic!() };
        assert!(d.new_lines.is_empty(), "a missing side (like /dev/null) is empty");

        let a = ToolArgs::Diff { local: p[0].clone(), remote: p[1].clone(), path: None };
        let mut app = ToolApp::new(a, Options::default(), Arc::new(AtomicI32::new(0)));
        let changes = |app: &ToolApp| match &app.mode {
            Mode::Diff { state: Some(s), .. } => match &s.data {
                Some(Ok(d)) => d.rows.changes.len(),
                _ => 99,
            },
            _ => 99,
        };
        assert_eq!(changes(&app), 1);
        if let Mode::Diff { state: Some(s), .. } = &mut app.mode {
            s.ignore_whitespace = true;
        }
        app.handle(vec![Action::ReloadDiffTool]);
        assert_eq!(changes(&app), 0);
    }
}
