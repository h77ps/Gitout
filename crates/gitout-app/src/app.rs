//! Top-level application: menu, repository tabs, global dialogs, toasts.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, unbounded};
use egui::{Key, KeyboardShortcut, Modifiers, RichText, Ui};
use egui_phosphor::regular as icon;
use gitout_core::{Op, gittools};

use crate::dialogs::{self, DialogOutcome};
use crate::settings::Settings;
use crate::tab::{Action, RepoTab, Toast, ToastKind, View, clean_error};
use crate::theme;
use crate::views::{self, rebase::EditorOutcome};
use crate::worker::Request;

pub const SETTINGS_KEY: &str = "gitout_settings";

enum GlobalDialog {
    Clone {
        url: String,
        dest: String,
    },
    Init {
        path: String,
    },
    /// Registering Gitout as git's difftool and mergetool, shown before anything runs.
    RegisterTools {
        make_default: bool,
    },
}

enum CloneMsg {
    Progress(String),
    Done(Result<PathBuf, String>),
}

struct CloneJob {
    rx: Receiver<CloneMsg>,
    progress: String,
}

pub struct GitoutApp {
    settings: Settings,
    tabs: Vec<RepoTab>,
    active: usize,
    git_version: Result<String, String>,
    toasts: Vec<(Toast, Instant)>,
    global: Option<GlobalDialog>,
    clone_job: Option<CloneJob>,
    show_settings: bool,
    show_about: bool,
    /// Asking whether to move git's difftool/mergetool registration from Oxigit to Gitout.
    old_tools_prompt: bool,
    applied: Option<(bool, f32)>,
    /// Full text of the most recent error that has details.
    last_error: Option<String>,
    /// Error text shown in the details window.
    error_window: Option<String>,
    /// Asking whether to remove the worktree whose tab is being closed.
    close_prompt: Option<crate::close_worktree::Prompt>,
    /// Worktrees being removed in the background.
    removals: Vec<crate::close_worktree::Removal>,
    /// Tabs still to close (Close other tabs), each once no question is open.
    close_queue: Vec<PathBuf>,
}

impl GitoutApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Vec<PathBuf>, migrated: bool) -> Self {
        let settings = crate::migrate::load_settings(cc.storage, SETTINGS_KEY);
        crate::theme::install(&cc.egui_ctx);
        let mut app = GitoutApp {
            git_version: gitout_core::git_version().map_err(|e| e.to_string()),
            settings,
            tabs: Vec::new(),
            active: 0,
            toasts: Vec::new(),
            global: None,
            clone_job: None,
            show_settings: false,
            show_about: false,
            old_tools_prompt: false,
            close_prompt: None,
            removals: Vec::new(),
            close_queue: Vec::new(),
            applied: None,
            last_error: None,
            error_window: None,
        };
        if app.git_version.is_ok() {
            let mut paths = app.settings.open_tabs.clone();
            // pinned tabs always come back
            for p in &app.settings.pinned_tabs {
                if !paths.contains(p) {
                    paths.push(p.clone());
                }
            }
            paths.extend(open.iter().cloned());
            for p in paths {
                app.open_repo(&p, &cc.egui_ctx, false);
            }
            let pinned = app.settings.pinned_tabs.clone();
            crate::tab_order::group_pinned(&mut app.tabs, |t| pinned.contains(&t.path));
            if open.is_empty() {
                app.active = app.settings.active_tab.min(app.tabs.len().saturating_sub(1));
            }
        }
        if migrated {
            app.toast(Toast::info("Oxigit is now Gitout: your settings came along"));
        }
        if !app.settings.old_tools_offered && app.git_version.is_ok() {
            let cli = gitout_core::GitCli::new(std::env::temp_dir());
            app.old_tools_prompt = gitout_core::gittools::has_old_registration(&cli);
        }
        app
    }

    /// Offers once to move git's difftool/mergetool from the old name to Gitout.
    fn old_tools_ui(&mut self, ctx: &egui::Context) {
        if !self.old_tools_prompt {
            return;
        }
        let mut answer = None;
        theme::modal(ctx, egui::Id::unique("old_tools_prompt"), 460.0, |ui| {
            ui.heading("Oxigit is now Gitout");
            ui.add_space(4.0);
            theme::dialog_body(ui, |ui| {
                ui.label(
                    "Git is still set up to use Oxigit as its diff and merge tool (git difftool, git mergetool). \
                     Switch it to Gitout? Where Oxigit was the default tool, Gitout becomes the default.",
                )
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary_button(ui, "Switch to Gitout")).clicked() {
                    answer = Some(true);
                }
                if ui.button("Not now").on_hover_text("You can register it later in Settings").clicked() {
                    answer = Some(false);
                }
            });
        });
        let Some(switch) = answer else { return };
        self.old_tools_prompt = false;
        self.settings.old_tools_offered = true;
        if !switch {
            return;
        }
        let cli = gitout_core::GitCli::new(std::env::temp_dir());
        let result = std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| gitout_core::gittools::replace_old_registration(&cli, &exe).map_err(|e| e.to_string()));
        match result {
            Ok(()) => self.toast(Toast::success("Gitout is now git's diff and merge tool")),
            Err(e) => self.toast(Toast::error(format!("Could not change git's tool settings: {e}"))),
        }
    }

    fn open_repo(&mut self, path: &Path, ctx: &egui::Context, report: bool) {
        let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if let Some(i) =
            self.tabs.iter().position(|t| t.path.canonicalize().ok().as_ref() == Some(&canon) || t.path == path)
        {
            self.active = i;
            return;
        }
        match RepoTab::open(path.to_path_buf(), &self.settings, ctx) {
            Ok(tab) => {
                self.settings.add_recent(&tab.path);
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
            }
            Err(e) => {
                if report {
                    self.toast(Toast::error(format!("Cannot open {}:\n{}", path.display(), clean_error(&e))));
                }
                self.settings.recent.retain(|p| p != path);
            }
        }
    }

    fn toast(&mut self, t: Toast) {
        if let Some(d) = &t.details {
            self.last_error = Some(d.clone());
        }
        self.toasts.push((t, Instant::now()));
    }

    fn close_tab(&mut self, i: usize) {
        use crate::close_worktree::{Plan, Prompt, plan};
        if self.is_pinned(i) {
            self.toast(Toast::info("This tab is pinned: unpin it to close it"));
            return;
        }
        let Some(tab) = self.tabs.get(i) else { return };
        match plan(self.settings.close_worktree, tab.snapshot.as_ref()) {
            Plan::Close => self.drop_tab(i),
            Plan::Remove(wt) => {
                self.drop_tab(i);
                self.removals.push(crate::close_worktree::remove(&wt.main, &wt.path, false));
            }
            Plan::Ask(wt) => {
                self.active = i;
                self.close_prompt = Some(Prompt { tab: tab.path.clone(), wt, remember: false });
            }
        }
    }

    /// Closes the queued tabs while nothing is being asked.
    fn close_queued(&mut self) {
        while self.close_prompt.is_none()
            && let Some(p) = self.close_queue.pop()
        {
            let active = self.tabs.get(self.active).map(|t| t.path.clone());
            if let Some(i) = self.tabs.iter().position(|t| t.path == p) {
                self.close_tab(i);
            }
            if self.close_prompt.is_none() {
                self.follow_active(active);
            }
        }
    }

    /// The answer to "Remove this worktree?".
    fn close_prompt_ui(&mut self, ctx: &egui::Context) {
        use crate::close_worktree::Answer;
        let Some(p) = &mut self.close_prompt else { return };
        let Some(answer) = crate::close_worktree::prompt_ui(ctx, p) else { return };
        let Some(p) = self.close_prompt.take() else { return };
        if p.remember
            && let Some(s) = answer.remembered()
        {
            self.settings.close_worktree = s;
        }
        let Some(i) = self.tabs.iter().position(|t| t.path == p.tab) else { return };
        match answer {
            Answer::Remove { force } => {
                self.drop_tab(i);
                self.removals.push(crate::close_worktree::remove(&p.wt.main, &p.wt.path, force));
            }
            Answer::Keep => self.drop_tab(i),
            // Cancel also stops closing the other tabs
            Answer::Cancel => self.close_queue.clear(),
        }
    }

    /// Reports worktree removals that have finished, and refreshes the tabs left.
    fn poll_removals(&mut self) {
        let mut done = Vec::new();
        self.removals.retain(|rx| match rx.try_recv() {
            Ok(r) => {
                done.push(r);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
        for (path, result) in done {
            match result {
                Ok(_) => self.toast(Toast::success(format!("Removed the worktree at {}", path.display()))),
                Err(e) => self.toast(crate::tab::op_failed_toast(&format!("Remove worktree {}", path.display()), &e)),
            }
            for t in &self.tabs {
                t.send(Request::Refresh);
            }
        }
    }

    fn drop_tab(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.tabs.remove(i);
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len().saturating_sub(1);
            }
        }
    }

    fn apply_style(&mut self, ctx: &egui::Context) {
        let want = (self.settings.dark, self.settings.zoom);
        if self.applied != Some(want) {
            ctx.set_theme(if self.settings.dark { egui::Theme::Dark } else { egui::Theme::Light });
            ctx.set_zoom_factor(self.settings.zoom.clamp(0.5, 3.0));
            self.applied = Some(want);
        }
    }

    fn pick_and_open(&mut self, ctx: &egui::Context) {
        if let Some(p) = rfd::FileDialog::new().set_title("Open repository").pick_folder() {
            self.open_repo(&p, ctx, true);
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        // a terminal that had the keyboard last frame gets the keys shells use (Ctrl+W, Ctrl+R, Ctrl+H…);
        // switching views and repository tabs still works from it
        let flag = crate::terminal::view::focus_flag();
        let in_terminal = ctx.data_mut(|d| d.remove_temp::<bool>(flag)).unwrap_or(false);
        let view_key = ctx.input_mut(|i| view_shortcut(i, in_terminal));
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if tab.view != View::Terminal {
                tab.view_before_terminal = tab.view;
            }
            if let Some(key) = view_key {
                tab.view = next_view(tab.view, tab.view_before_terminal, key);
            }
        }
        if in_terminal {
            let next_tab = ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::CTRL, Key::Tab)));
            if next_tab && !self.tabs.is_empty() {
                self.active = (self.active + 1) % self.tabs.len();
            }
            return;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::O))) {
            self.pick_and_open(ctx);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::W))) {
            self.close_tab(self.active);
        }
        let refresh = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5) || i.consume_shortcut(&cmd(Key::R)));
        let next_tab = ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::CTRL, Key::Tab)));
        let open_editor = ctx
            .input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::E)));
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::L))) {
            self.settings.show_command_log = !self.settings.show_command_log;
        }
        let undo = if ctx.egui_wants_keyboard_input() { None } else { ctx.input_mut(undo_shortcut) };
        if next_tab && !self.tabs.is_empty() {
            self.active = (self.active + 1) % self.tabs.len();
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if let Some(redo) = undo {
                tab.apply(vec![Action::Undo { redo, id: None }], ctx, &self.settings);
            }
            if refresh {
                tab.send(Request::Refresh);
            }
            if open_editor {
                tab.open_in_editor(&self.settings.editor);
            }
        }
    }

    fn menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Repository", |ui| {
                if ui.button("Open…  (Ctrl+O)").clicked() {
                    ui.close();
                    self.pick_and_open(&ctx);
                }
                if ui.button("Clone…").clicked() {
                    ui.close();
                    self.global = Some(GlobalDialog::Clone { url: String::new(), dest: String::new() });
                }
                if ui.button("Init new…").clicked() {
                    ui.close();
                    self.global = Some(GlobalDialog::Init { path: String::new() });
                }
                ui.menu_button("Recent", |ui| {
                    if self.settings.recent.is_empty() {
                        ui.weak("No recent repositories");
                    }
                    for p in self.settings.recent.clone() {
                        if ui.button(p.display().to_string()).clicked() {
                            ui.close();
                            self.open_repo(&p, &ctx, true);
                        }
                    }
                });
                ui.separator();
                let editor = crate::editor::display_name(crate::editor::command(&self.settings.editor));
                if ui
                    .add_enabled(!self.tabs.is_empty(), egui::Button::new(format!("Open in {editor}  (Ctrl+Shift+E)")))
                    .clicked()
                {
                    ui.close();
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.open_in_editor(&self.settings.editor);
                    }
                }
                let has_tab = !self.tabs.is_empty();
                for (label, latest) in [("Update submodules", false), ("Update submodules to latest", true)] {
                    let mut b = ui.add_enabled(has_tab, egui::Button::new(label));
                    if latest {
                        b = b.on_hover_text(crate::views::repo::LATEST_TIP);
                    }
                    if b.clicked() {
                        ui.close();
                        if let Some(tab) = self.tabs.get_mut(self.active) {
                            let op = Op::UpdateSubmodules { paths: vec![], latest };
                            tab.apply(vec![Action::Run(op)], &ctx, &self.settings);
                        }
                    }
                }
                if ui.add_enabled(has_tab, egui::Button::new("Add submodule…")).clicked() {
                    ui.close();
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        let d = dialogs::Dialog::AddSubmodule { url: String::new(), path: String::new() };
                        tab.apply(vec![Action::Dialog(d)], &ctx, &self.settings);
                    }
                }
                ui.separator();
                if ui.add_enabled(!self.tabs.is_empty(), egui::Button::new("Close tab  (Ctrl+W)")).clicked() {
                    ui.close();
                    self.close_tab(self.active);
                }
                if ui.button("Quit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("View", |ui| {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    if ui.button("Changes  (Ctrl+Shift+G)").clicked() {
                        tab.view = View::Changes;
                        ui.close();
                    }
                    if ui.button("History  (Ctrl+H)").clicked() {
                        tab.view = View::History;
                        ui.close();
                    }
                    if ui.button("Terminal  (Ctrl+`)").clicked() {
                        tab.view = View::Terminal;
                        ui.close();
                    }
                    ui.separator();
                    let mut undo_action = None;
                    let undo = tab.undo_state.undo.as_ref().map(|(_, l)| format!("Undo {l}"));
                    let redo = tab.undo_state.redo.as_ref().map(|(_, l)| format!("Redo {l}"));
                    let undo_btn = egui::Button::new(undo.unwrap_or_else(|| "Undo".into())).shortcut_text("Ctrl+Z");
                    if ui.add_enabled(tab.undo_state.undo.is_some(), undo_btn).clicked() {
                        undo_action = Some(false);
                    }
                    let redo_btn =
                        egui::Button::new(redo.unwrap_or_else(|| "Redo".into())).shortcut_text("Ctrl+Shift+Z");
                    if ui.add_enabled(tab.undo_state.redo.is_some(), redo_btn).clicked() {
                        undo_action = Some(true);
                    }
                    ui.add_enabled_ui(!tab.undo_state.history.is_empty(), |ui| {
                        ui.menu_button("Undo history", |ui| {
                            ui.weak("Newest first. Undo goes back one step at a time.");
                            for (i, l) in tab.undo_state.history.iter().enumerate() {
                                ui.label(format!("{}. {l}", i + 1));
                            }
                        });
                    });
                    let reflog_btn = egui::Button::new("HEAD history…");
                    if ui.add(reflog_btn).on_hover_text("Everywhere HEAD has been (git reflog)").clicked() {
                        ui.close();
                        tab.apply(vec![Action::ShowReflog], &ctx, &self.settings);
                    }
                    if let Some(redo) = undo_action {
                        ui.close();
                        tab.apply(vec![Action::Undo { redo, id: None }], &ctx, &self.settings);
                    }
                    ui.separator();
                }
                ui.checkbox(&mut self.settings.show_command_log, "Git commands  (Ctrl+L)");
                if ui.add_enabled(self.last_error.is_some(), egui::Button::new("Last error details…")).clicked() {
                    self.error_window = self.last_error.clone();
                    ui.close();
                }
                if ui.checkbox(&mut self.settings.dark, "Dark theme").changed() {
                    self.broadcast_options();
                }
                ui.separator();
                if ui.button("Settings…").clicked() {
                    self.show_settings = true;
                    ui.close();
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("About Gitout").clicked() {
                    self.show_about = true;
                    ui.close();
                }
            });
        });
    }

    fn broadcast_options(&self) {
        for t in &self.tabs {
            t.send(Request::SetOptions(self.settings.worker_options()));
        }
    }

    fn is_pinned(&self, i: usize) -> bool {
        self.tabs.get(i).is_some_and(|t| self.settings.pinned_tabs.contains(&t.path))
    }

    /// Moves tab `from` to `to` (inside its group), keeping the active tab active.
    fn move_tab(&mut self, from: usize, to: usize) {
        let active = self.tabs.get(self.active).map(|t| t.path.clone());
        let pinned = &self.settings.pinned_tabs;
        crate::tab_order::move_tab(&mut self.tabs, from, to, |t| pinned.contains(&t.path));
        self.follow_active(active);
    }

    fn set_pinned(&mut self, i: usize, pin: bool) {
        let Some(path) = self.tabs.get(i).map(|t| t.path.clone()) else { return };
        if pin {
            self.settings.pinned_tabs.insert(path);
        } else {
            self.settings.pinned_tabs.remove(&path);
        }
        // pinned: last of the pinned group; unpinned: first of the rest
        let active = self.tabs.get(self.active).map(|t| t.path.clone());
        let tab = self.tabs.remove(i);
        let pinned = &self.settings.pinned_tabs;
        let at = self.tabs.iter().take_while(|t| pinned.contains(&t.path)).count();
        self.tabs.insert(at, tab);
        self.follow_active(active);
    }

    fn follow_active(&mut self, active: Option<PathBuf>) {
        if let Some(p) = active
            && let Some(i) = self.tabs.iter().position(|t| t.path == p)
        {
            self.active = i;
        }
    }

    fn tab_strip(&mut self, ui: &mut Ui) {
        let mut close = None;
        let mut close_others = None;
        let mut pin = None;
        let mut moved = None;
        let mut rects = Vec::new();
        let mut dragging = None;
        ui.horizontal(|ui| {
            for (i, t) in self.tabs.iter().enumerate() {
                let pinned = self.settings.pinned_tabs.contains(&t.path);
                let label = if pinned { format!("{}  {}", icon::PUSH_PIN, t.name) } else { t.name.clone() };
                let r = ui
                    .add(
                        egui::Button::selectable(i == self.active, label)
                            .min_size(egui::vec2(0.0, 26.0))
                            .sense(egui::Sense::click_and_drag()),
                    )
                    .on_hover_text(match t.current_branch() {
                        Some(b) => format!("{}\n{} {b}", t.path.display(), icon::GIT_BRANCH),
                        None => t.path.display().to_string(),
                    });
                if r.clicked() || r.drag_started() {
                    self.active = i;
                }
                if r.middle_clicked() && !pinned {
                    close = Some(i);
                }
                if r.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    dragging = Some(i);
                }
                if r.drag_stopped()
                    && let Some(x) = ui.ctx().pointer_latest_pos().map(|p| p.x)
                {
                    moved = Some((i, x));
                }
                r.context_menu(|ui| {
                    if ui.button(if pinned { "Unpin tab" } else { "Pin tab" }).clicked() {
                        pin = Some((i, !pinned));
                        ui.close();
                    }
                    if ui.add_enabled(i > 0, egui::Button::new("Move left")).clicked() {
                        moved = Some((i, f32::NEG_INFINITY));
                        ui.close();
                    }
                    if ui.add_enabled(i + 1 < self.tabs.len(), egui::Button::new("Move right")).clicked() {
                        moved = Some((i, f32::INFINITY));
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(!pinned, egui::Button::new("Close tab"))
                        .on_disabled_hover_text("Unpin the tab to close it")
                        .clicked()
                    {
                        close = Some(i);
                        ui.close();
                    }
                    if ui.button("Close other tabs").on_hover_text("Pinned tabs stay open").clicked() {
                        close_others = Some(i);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Copy path").clicked() {
                        ui.ctx().copy_text(t.path.display().to_string());
                        ui.close();
                    }
                });
                let mut tab_rect = r.rect;
                ui.spacing_mut().item_spacing.x = 2.0;
                if !pinned {
                    let x = ui.add(theme::tool_button(icon::X, "").small()).on_hover_text("Close");
                    if x.clicked() {
                        close = Some(i);
                    }
                    tab_rect = tab_rect.union(x.rect);
                }
                rects.push(tab_rect);
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_space(6.0);
            }
            if ui.add(theme::tool_button(icon::PLUS, "")).on_hover_text("Open repository").clicked() {
                let ctx = ui.ctx().clone();
                self.pick_and_open(&ctx);
            }
        });
        // while dragging, a marker shows where the tab will go
        let centres: Vec<f32> = rects.iter().map(|r| r.center().x).collect();
        if let Some(from) = dragging
            && let Some(x) = ui.ctx().pointer_latest_pos().map(|p| p.x)
        {
            let to = self.drop_target(&centres, from, x);
            let x = match to.cmp(&from) {
                std::cmp::Ordering::Greater => rects[to].right() + 4.0,
                _ => rects[to].left() - 4.0,
            };
            let y = rects[from].y_range();
            ui.painter().vline(x, y, egui::Stroke::new(2.0, theme::palette(ui.visuals().dark_mode).accent));
        }
        if let Some((from, x)) = moved {
            let to = match x {
                x if x == f32::NEG_INFINITY => from.saturating_sub(1),
                x if x == f32::INFINITY => from + 1,
                x => self.drop_target(&centres, from, x),
            };
            self.move_tab(from, to);
        }
        if let Some((i, p)) = pin {
            self.set_pinned(i, p);
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
        if let Some(keep) = close_others {
            let keep_path = self.tabs[keep].path.clone();
            let pinned = &self.settings.pinned_tabs;
            // one at a time, so each worktree among them can ask about removing it
            self.close_queue =
                self.tabs.iter().map(|t| t.path.clone()).filter(|p| *p != keep_path && !pinned.contains(p)).collect();
            self.follow_active(Some(keep_path));
        }
    }

    /// Index a dragged tab lands on, kept inside its own group.
    fn drop_target(&self, centres: &[f32], from: usize, x: f32) -> usize {
        let to = crate::tab_order::drop_index(centres, from, x);
        let pinned = self.tabs.iter().take_while(|t| self.settings.pinned_tabs.contains(&t.path)).count();
        if from < pinned { to.min(pinned.saturating_sub(1)) } else { to.max(pinned).min(self.tabs.len() - 1) }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.heading(RichText::new("Gitout").size(34.0).strong());
            ui.weak("A cross-platform Git client");
            ui.add_space(20.0);
            if let Err(e) = &self.git_version {
                ui.colored_label(theme::ERROR, e);
                ui.label("Install git (https://git-scm.com) and restart Gitout.");
                return;
            }
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 360.0).max(0.0) / 2.0);
                if ui.add(theme::primary_button(ui, format!("{}  Open repository…", icon::FOLDER_OPEN))).clicked() {
                    self.pick_and_open(&ctx);
                }
                if ui.button(format!("{}  Clone…", icon::DOWNLOAD_SIMPLE)).clicked() {
                    self.global = Some(GlobalDialog::Clone { url: String::new(), dest: String::new() });
                }
                if ui.button(format!("{}  Init…", icon::FILE_PLUS)).clicked() {
                    self.global = Some(GlobalDialog::Init { path: String::new() });
                }
            });
            ui.add_space(24.0);
            if !self.settings.recent.is_empty() {
                ui.label(theme::section_title("Recent repositories"));
                for p in self.settings.recent.clone() {
                    if ui.link(p.display().to_string()).clicked() {
                        self.open_repo(&p, &ctx, true);
                    }
                }
            }
        });
    }

    fn global_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.global else { return };
        let mut close = false;
        let mut open: Option<PathBuf> = None;
        let mut start_clone: Option<(String, PathBuf)> = None;
        let mut error: Option<String> = None;
        let mut done: Option<String> = None;
        let cloning = self.clone_job.is_some();
        let resp = theme::modal(ctx, egui::Id::unique("global_dialog"), 480.0, |ui| {
            // all of it scrolls when it would not fit the window
            theme::dialog_body(ui, |ui| match dialog {
                GlobalDialog::Clone { url, dest } => {
                    ui.heading("Clone repository");
                    ui.label("URL");
                    ui.add(
                        egui::TextEdit::singleline(url)
                            .hint_text("https://github.com/user/repo.git")
                            .desired_width(f32::INFINITY),
                    );
                    ui.horizontal(|ui| {
                        ui.label("Destination folder");
                        if ui.button("Browse…").clicked()
                            && let Some(p) = rfd::FileDialog::new().pick_folder()
                        {
                            let name = repo_name_from_url(url);
                            *dest = p.join(name).to_string_lossy().into_owned();
                        }
                    });
                    ui.add(egui::TextEdit::singleline(dest).desired_width(f32::INFINITY));
                    if let Some(job) = &self.clone_job {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.add(egui::Label::new(&job.progress).truncate());
                        });
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!cloning, egui::Button::new("Clone")).clicked() {
                            if url.trim().is_empty() || dest.trim().is_empty() {
                                error = Some("URL and destination are required".into());
                            } else {
                                start_clone = Some((url.trim().to_string(), PathBuf::from(dest.trim())));
                            }
                        }
                        if ui.add_enabled(!cloning, egui::Button::new("Cancel")).clicked() {
                            close = true;
                        }
                    });
                }
                GlobalDialog::RegisterTools { make_default } => {
                    ui.heading("Use Gitout as git's diff and merge tool");
                    ui.label(
                        "This adds Gitout to your global git configuration, so `git difftool --tool=gitout` \
                         and `git mergetool --tool=gitout` open Gitout's own tools. The merge tool tells git the \
                         file is resolved only after \"Save and mark resolved\".",
                    );
                    ui.checkbox(make_default, "Also make it the default (plain `git difftool` / `git mergetool`)");
                    match std::env::current_exe() {
                        Ok(exe) => {
                            ui.add_space(4.0);
                            ui.label("These commands will run:");
                            let text = gittools::register_args(&exe, *make_default)
                                .iter()
                                .map(|a| shell_words(a))
                                .collect::<Vec<_>>()
                                .join("\n");
                            egui::Frame::new()
                                .fill(ui.visuals().extreme_bg_color)
                                .inner_margin(8)
                                .corner_radius(4)
                                .show(ui, |ui| {
                                    ui.add(egui::Label::new(RichText::new(text).monospace().size(11.5)).wrap());
                                });
                            ui.horizontal(|ui| {
                                if ui.add(theme::primary_button(ui, "Register")).clicked() {
                                    let cli = gitout_core::GitCli::new(std::env::temp_dir());
                                    match gittools::register(&cli, &exe, *make_default) {
                                        Ok(()) => {
                                            done = Some("Gitout is now git's diff and merge tool".to_string());
                                            close = true;
                                        }
                                        Err(e) => error = Some(e.to_string()),
                                    }
                                }
                                if ui.button("Cancel").clicked() {
                                    close = true;
                                }
                            });
                        }
                        Err(e) => {
                            ui.colored_label(theme::ERROR, format!("Cannot find Gitout's own program: {e}"));
                        }
                    }
                }
                GlobalDialog::Init { path } => {
                    ui.heading("Create new repository");
                    ui.horizontal(|ui| {
                        ui.label("Folder");
                        if ui.button("Browse…").clicked()
                            && let Some(p) = rfd::FileDialog::new().pick_folder()
                        {
                            *path = p.to_string_lossy().into_owned();
                        }
                    });
                    ui.add(egui::TextEdit::singleline(path).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        if ui.button("Create").clicked() {
                            match gitout_core::ops::init(Path::new(path.trim())) {
                                Ok(r) => {
                                    open = Some(r.workdir().to_path_buf());
                                    close = true;
                                }
                                Err(e) => error = Some(e.to_string()),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
            })
        });
        if resp.should_close() && !cloning {
            close = true;
        }
        if let Some((url, dest)) = start_clone {
            let (tx, rx) = unbounded();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let tx2 = tx.clone();
                let c2 = c.clone();
                let r = gitout_core::ops::clone(&url, &dest, &mut |l| {
                    let _ = tx2.send(CloneMsg::Progress(l.to_string()));
                    c2.request_repaint();
                });
                let _ = tx.send(CloneMsg::Done(r.map(|r| r.workdir().to_path_buf()).map_err(|e| e.to_string())));
                c.request_repaint();
            });
            self.clone_job = Some(CloneJob { rx, progress: "Starting…".into() });
        }
        if let Some(e) = error {
            self.toast(Toast::error(e));
        }
        if let Some(d) = done {
            self.toast(Toast::success(d));
        }
        if close {
            self.global = None;
        }
        if let Some(p) = open {
            self.open_repo(&p, ctx, true);
        }
    }

    fn poll_clone(&mut self, ctx: &egui::Context) {
        let Some(job) = &mut self.clone_job else { return };
        let mut done = None;
        for m in job.rx.try_iter() {
            match m {
                CloneMsg::Progress(p) => job.progress = p,
                CloneMsg::Done(r) => done = Some(r),
            }
        }
        if let Some(r) = done {
            self.clone_job = None;
            match r {
                Ok(p) => {
                    self.global = None;
                    self.toast(Toast::success(format!("Cloned into {}", p.display())));
                    self.open_repo(&p, ctx, true);
                }
                Err(e) => self.toast(crate::tab::op_failed_toast("Clone", &e)),
            }
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let before = self.settings.clone();
        let mut open = true;
        let window = egui::Window::new("Settings").open(&mut open).resizable(false).collapsible(false);
        theme::fit_window(window, ctx).show(ctx, |ui| {
            egui::Grid::new("settings_grid").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Theme");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.settings.dark, true, "Dark");
                    ui.radio_value(&mut self.settings.dark, false, "Light");
                });
                ui.end_row();
                ui.label("UI scale");
                // applied when the drag ends: rescaling while dragging moves the slider under the pointer
                let id = egui::Id::unique("settings_zoom_edit");
                let mut zoom: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(self.settings.zoom);
                let r = ui.add(egui::Slider::new(&mut zoom, 0.6..=2.5).step_by(0.05));
                if r.dragged() {
                    ui.data_mut(|d| d.insert_temp(id, zoom));
                } else {
                    if r.drag_stopped() || r.changed() {
                        self.settings.zoom = zoom;
                    }
                    ui.data_mut(|d| d.remove::<f32>(id));
                }
                ui.end_row();
                ui.label("Diff context lines");
                ui.add(egui::Slider::new(&mut self.settings.context_lines, 0..=20));
                ui.end_row();
                ui.label("Syntax highlighting");
                ui.checkbox(&mut self.settings.highlight, "");
                ui.end_row();
                ui.label("History limit");
                ui.add(egui::DragValue::new(&mut self.settings.log_limit).range(100..=200_000).speed(100));
                ui.end_row();
                ui.label("Double-click a file in Changes");
                egui::ComboBox::from_id_salt("file_double_click")
                    .selected_text(self.settings.file_double_click.label())
                    .show_ui(ui, |ui| {
                        for m in crate::settings::FileDoubleClick::ALL {
                            ui.selectable_value(&mut self.settings.file_double_click, m, m.label());
                        }
                    });
                ui.end_row();
                ui.label("Closing a worktree's tab");
                egui::ComboBox::from_id_salt("close_worktree")
                    .selected_text(self.settings.close_worktree.label())
                    .show_ui(ui, |ui| {
                        for m in crate::close_worktree::CloseWorktree::ALL {
                            ui.selectable_value(&mut self.settings.close_worktree, m, m.label());
                        }
                    })
                    .response
                    .on_hover_text(
                        "Closing the tab of a linked worktree can remove the worktree too (its branch stays). \
                         Ask, or the answer you told it to remember; a worktree with changes always asks.",
                    );
                ui.end_row();
                ui.label("Change groups");
                ui.checkbox(&mut self.settings.change_groups, "").on_hover_text(
                    "Sort changes into named groups (by hand or by path rules) and commit one group at a time",
                );
                ui.end_row();
                ui.label("Pull");
                egui::ComboBox::from_id_salt("pull_mode")
                    .selected_text(self.settings.pull_mode.label())
                    .show_ui(ui, |ui| {
                        for m in crate::settings::PullMode::ALL {
                            ui.selectable_value(&mut self.settings.pull_mode, m, m.label());
                        }
                    })
                    .response
                    .on_hover_text(
                        "How the Pull button brings in new commits: Rebase replays your local commits on top \
                         (git pull --rebase), Merge makes a merge commit when both sides have commits \
                         (git pull --no-rebase). Right-click Pull for the other one.",
                    );
                ui.end_row();
                ui.label("Prune on fetch");
                ui.checkbox(&mut self.settings.fetch_prune, "");
                ui.end_row();
                ui.label("Diff tool");
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.diff_tool)
                        .hint_text("from git config (diff.tool)")
                        .desired_width(200.0),
                )
                .on_hover_text(
                    "A git difftool name, e.g. meld, kdiff3, vscode, bc. Leave empty to use git's diff.tool.",
                );
                ui.end_row();
                ui.label("Editor / IDE");
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.editor)
                        .hint_text(crate::editor::DEFAULT)
                        .desired_width(200.0),
                )
                .on_hover_text(
                    "Command that opens a folder or a file, e.g. code, zed, idea, subl, or a full path. Used by \
                     Open in editor (the toolbar, and right-click on a file). The folder or file is added at \
                     the end, or where you write {path}. Leave empty for VS Code.",
                );
                ui.end_row();
                ui.label("Merge tool");
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.merge_tool)
                        .hint_text("from git config (merge.tool)")
                        .desired_width(200.0),
                )
                .on_hover_text(
                    "A git mergetool name, e.g. meld, kdiff3, vscode, bc. Leave empty to use git's merge.tool.",
                );
                ui.end_row();
                ui.label("Git from a terminal");
                if ui
                    .button("Use Gitout as git's diff and merge tool…")
                    .on_hover_text("Lets `git difftool` and `git mergetool` open Gitout's own tools")
                    .clicked()
                {
                    self.global = Some(GlobalDialog::RegisterTools { make_default: true });
                }
                ui.end_row();
                if let Some(dir) = crate::logging::dir() {
                    ui.label("Log file");
                    let file = dir.join(crate::logging::FILE_NAME);
                    if ui
                        .button("Show log folder")
                        .on_hover_text(format!(
                            "{}\n\nAt most {} MB: when it is full, its oldest half is dropped.",
                            file.display(),
                            crate::logging::MAX_BYTES / (1024 * 1024),
                        ))
                        .clicked()
                        && let Err(e) = crate::util::open_folder(&dir)
                    {
                        self.error_window = Some(format!("Cannot open {}: {e}", dir.display()));
                    }
                    ui.end_row();
                }
            });
        });
        self.show_settings = open;
        if before.worker_options() != self.settings.worker_options() {
            self.broadcast_options();
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }
        let mut open = true;
        let window = egui::Window::new("About Gitout").open(&mut open).collapsible(false).resizable(false);
        theme::fit_window(window, ctx).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.heading(format!("Gitout {}", env!("CARGO_PKG_VERSION")));
            ui.label("A cross-platform Git client written in Rust with egui.");
            ui.label(RichText::new(format!("Created by {AUTHOR}")).family(theme::semibold()));
            ui.weak(format!("Licensed under {}.", env!("CARGO_PKG_LICENSE").replace(" OR ", " or ")));
            match &self.git_version {
                Ok(v) => ui.weak(format!("Using {v}")),
                Err(e) => ui.colored_label(theme::ERROR, e),
            };
            ui.add_space(8.0);
            ui.label(theme::section_title("Built with"));
            for (name, what, url) in CREDITS {
                ui.horizontal(|ui| {
                    ui.hyperlink_to(*name, *url);
                    ui.weak(*what);
                });
            }
            ui.add_space(6.0);
            let components = third_party();
            egui::CollapsingHeader::new(format!("All open-source components ({})", components.len()))
                .id_salt("about_components")
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                        egui::Grid::new("about_components_grid").num_columns(2).striped(true).show(ui, |ui| {
                            for c in &components {
                                ui.hyperlink_to(c.name, c.url);
                                ui.weak(c.license);
                                ui.end_row();
                            }
                        });
                    });
                });
            ui.weak("Full license texts are in THIRD_PARTY_NOTICES.md, shipped with Gitout.");
        });
        self.show_about = open;
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|(t, at)| {
            let life = if t.kind == ToastKind::Error {
                Duration::from_secs(12)
            } else if t.undo.is_some() {
                Duration::from_secs(8)
            } else {
                Duration::from_secs(4)
            };
            now.duration_since(*at) < life
        });
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let mut dismiss = None;
        let mut open_details = None;
        let mut undo_clicked = None;
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-12.0, -12.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                for (i, (t, _)) in self.toasts.iter().enumerate() {
                    let color = match t.kind {
                        ToastKind::Error => theme::ERROR,
                        ToastKind::Success => theme::SUCCESS,
                        ToastKind::Info => ui.visuals().text_color(),
                    };
                    let frame = egui::Frame::popup(ui.style()).stroke((1.0, color)).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(&t.text).color(color)).wrap());
                        if let Some(u) = &t.undo {
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button(format!("{}  Undo", egui_phosphor::regular::ARROW_U_UP_LEFT))
                                    .clicked()
                                {
                                    undo_clicked = Some(u.clone());
                                    dismiss = Some(i);
                                }
                                if ui.small_button("Dismiss").clicked() {
                                    dismiss = Some(i);
                                }
                            });
                        }
                        // With buttons inside, the frame itself must not take clicks.
                        if let Some(d) = &t.details {
                            ui.horizontal(|ui| {
                                if ui.small_button("Details…").clicked() {
                                    open_details = Some(d.clone());
                                    dismiss = Some(i);
                                }
                                if ui.small_button("Dismiss").clicked() {
                                    dismiss = Some(i);
                                }
                            });
                        }
                    });
                    if t.details.is_none() && t.undo.is_none() {
                        let r = frame.response.interact(egui::Sense::click()).on_hover_text("Click to dismiss");
                        if r.clicked() {
                            dismiss = Some(i);
                        }
                    }
                    ui.add_space(4.0);
                }
            });
        if let Some(i) = dismiss {
            self.toasts.remove(i);
        }
        if open_details.is_some() {
            self.error_window = open_details;
        }
        if let Some((path, id)) = undo_clicked
            && let Some(tab) = self.tabs.iter_mut().find(|t| t.path == path)
        {
            tab.apply(vec![Action::Undo { redo: false, id: Some(id) }], ctx, &self.settings);
        }
    }

    fn error_window_ui(&mut self, ctx: &egui::Context) {
        let Some(text) = &self.error_window else { return };
        let mut open = true;
        let mut copy = false;
        egui::Window::new("Error details")
            .open(&mut open)
            .collapsible(false)
            .default_size([640.0, 360.0])
            .max_size(theme::dialog_room(ctx))
            .show(ctx, |ui| {
                egui::ScrollArea::both().max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(text).monospace()).selectable(true).extend());
                });
                ui.separator();
                ui.horizontal(|ui| {
                    copy = ui.button(format!("{}  Copy", icon::COPY)).clicked();
                    ui.weak("Every git command and its output is also in View → Command log.");
                });
            });
        if copy {
            ctx.copy_text(text.clone());
        }
        if !open {
            self.error_window = None;
        }
    }
}

const AUTHOR: &str = "Alexander Tsanoff";

/// The main projects Gitout is built on, for the About window.
const CREDITS: &[(&str, &str, &str)] = &[
    ("Git", "runs every write operation", "https://git-scm.com"),
    ("libgit2 / git2-rs", "fast repository reads", "https://libgit2.org"),
    ("egui / eframe", "user interface", "https://github.com/emilk/egui"),
    ("syntect", "syntax highlighting", "https://github.com/trishume/syntect"),
    ("notify", "file watching", "https://github.com/notify-rs/notify"),
    ("rfd", "native file dialogs", "https://github.com/PolyMeilex/rfd"),
    ("Phosphor Icons", "icons", "https://phosphoricons.com"),
    ("Inter", "UI font", "https://rsms.me/inter/"),
    ("JetBrains Mono", "code font", "https://www.jetbrains.com/lp/mono/"),
];

/// One line of `assets/third_party.txt` (generated by `scripts/third_party_notices.py`).
struct Component {
    name: &'static str,
    license: &'static str,
    url: &'static str,
}

fn third_party() -> Vec<Component> {
    include_str!("../assets/third_party.txt")
        .lines()
        .filter_map(|l| {
            let mut parts = l.split('\t');
            Some(Component { name: parts.next()?, license: parts.next()?, url: parts.next()? })
        })
        .collect()
}

fn repo_name_from_url(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    let last = trimmed.rsplit(['/', ':', '\\']).next().unwrap_or("repo");
    let name = last.strip_suffix(".git").unwrap_or(last);
    if name.is_empty() { "repo".into() } else { name.to_string() }
}

impl eframe::App for GitoutApp {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        // Unframed panels show the clear colour: keep it the panel background in both themes.
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_style(&ctx);
        self.poll_clone(&ctx);
        self.poll_removals();
        if !self.removals.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // Poll workers and collect cross-tab requests.
        let mut to_open = Vec::new();
        let mut toasts = Vec::new();
        for t in &mut self.tabs {
            t.poll();
            toasts.append(&mut t.toasts);
            to_open.append(&mut t.open_requests);
        }
        for t in toasts {
            self.toast(t);
        }
        for p in to_open {
            self.open_repo(&p, &ctx, true);
        }
        self.shortcuts(&ctx);

        egui::Panel::top("menu_bar")
            .frame(theme::sidebar_frame(ui).inner_margin(egui::Margin::symmetric(8, 3)))
            .show(ui, |ui| self.menu(ui));
        if !self.tabs.is_empty() {
            egui::Panel::top("tab_strip").frame(theme::sidebar_frame(ui)).show(ui, |ui| self.tab_strip(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if self.tabs.is_empty() {
                self.welcome(ui);
                return;
            }
            let mut settings = self.settings.clone();
            let tab = &mut self.tabs[self.active];
            let mut actions = views::repo::show(ui, tab, &mut settings);
            views::reflog::window(&ctx, tab, &mut actions);
            crate::change_groups::apply_edits(&mut actions, &mut settings, &tab.workdir());
            let options_changed = settings.worker_options() != self.settings.worker_options();
            if settings != self.settings {
                self.settings = settings.clone();
            }
            tab.apply(actions, &ctx, &settings);
            if options_changed {
                // e.g. hiding remote branches in history: every tab's history follows
                for t in &mut self.tabs {
                    let mut o = settings.worker_options();
                    o.log_limit = t.log_limit;
                    t.send(Request::SetOptions(o));
                }
            }
            let tab = &mut self.tabs[self.active];

            if let Some(d) = &mut tab.dialog {
                match dialogs::show(d, &ctx, tab.snapshot.as_ref()) {
                    DialogOutcome::Open => {}
                    DialogOutcome::Cancel => tab.dialog = None,
                    DialogOutcome::Submit(mut a) => {
                        if let Some(d) = tab.dialog.take() {
                            dialogs::remember_choices(&d, &mut self.settings);
                        }
                        crate::change_groups::apply_edits(&mut a, &mut self.settings, &tab.workdir());
                        tab.apply(a, &ctx, &settings);
                    }
                }
            }
            if let Some(ed) = &mut tab.rebase_editor {
                match views::rebase::show(ed, &ctx) {
                    EditorOutcome::Open => {}
                    EditorOutcome::Cancel => tab.rebase_editor = None,
                    EditorOutcome::Start(a) => {
                        tab.rebase_editor = None;
                        tab.apply(vec![a], &ctx, &settings);
                    }
                }
            }
        });
        self.global_dialog(&ctx);
        self.settings_window(&ctx);
        self.about_window(&ctx);
        self.toasts_ui(&ctx);
        self.error_window_ui(&ctx);
        self.old_tools_ui(&ctx);
        self.close_prompt_ui(&ctx);
        self.close_queued();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.settings.open_tabs = self.tabs.iter().map(|t| t.path.clone()).collect();
        self.settings.active_tab = self.active;
        eframe::set_value(storage, SETTINGS_KEY, &self.settings);
    }
}

/// A command line for display, quoting words the way a POSIX shell would need them.
fn shell_words(args: &[String]) -> String {
    let quote = |a: &String| {
        if !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:@".contains(c)) {
            a.clone()
        } else {
            format!("'{}'", a.replace('\'', "'\\''"))
        }
    };
    std::iter::once("git".to_string()).chain(args.iter().map(quote)).collect::<Vec<_>>().join(" ")
}

/// A switch between the main views asked for from the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewKey {
    Changes,
    History,
    Terminal,
    /// To the terminal, or from it back to the view it was opened from.
    ToggleTerminal,
}

/// Takes a view-switching shortcut from the input. Ctrl+`, Ctrl+H and Ctrl+Shift+G use the Control key on
/// every OS (on macOS Cmd+H hides the app and Cmd+` cycles windows); Ctrl/Cmd+1, 2, 3 work too. A
/// terminal with the keyboard keeps Ctrl+H, which shells read as Backspace.
fn view_shortcut(i: &mut egui::InputState, in_terminal: bool) -> Option<ViewKey> {
    let ctrl = |k| KeyboardShortcut::new(Modifiers::CTRL, k);
    let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
    // most specific first: a shortcut without Shift also matches with Shift held
    if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::CTRL | Modifiers::SHIFT, Key::G))
        || i.consume_shortcut(&cmd(Key::Num1))
    {
        return Some(ViewKey::Changes);
    }
    if (!in_terminal && i.consume_shortcut(&ctrl(Key::H))) || i.consume_shortcut(&cmd(Key::Num2)) {
        return Some(ViewKey::History);
    }
    if i.consume_shortcut(&cmd(Key::Num3)) {
        return Some(ViewKey::Terminal);
    }
    i.consume_shortcut(&ctrl(Key::Backtick)).then_some(ViewKey::ToggleTerminal)
}

/// Takes Ctrl+Z (undo, `Some(false)`), Ctrl+Shift+Z or Ctrl+Y (redo, `Some(true)`) from the input; Cmd on
/// macOS. Call it only when no text field has the keyboard: those keep their own undo.
fn undo_shortcut(i: &mut egui::InputState) -> Option<bool> {
    let cmd = |m: Modifiers, k| KeyboardShortcut::new(Modifiers::COMMAND | m, k);
    // most specific first: Ctrl+Z also matches with Shift held
    if i.consume_shortcut(&cmd(Modifiers::SHIFT, Key::Z)) || i.consume_shortcut(&cmd(Modifiers::NONE, Key::Y)) {
        Some(true)
    } else {
        i.consume_shortcut(&cmd(Modifiers::NONE, Key::Z)).then_some(false)
    }
}

/// The view after `key`; `before_terminal` is the last view shown other than the terminal.
fn next_view(view: View, before_terminal: View, key: ViewKey) -> View {
    match key {
        ViewKey::Changes => View::Changes,
        ViewKey::History => View::History,
        ViewKey::Terminal => View::Terminal,
        ViewKey::ToggleTerminal if view == View::Terminal => before_terminal,
        ViewKey::ToggleTerminal => View::Terminal,
    }
}

#[cfg(test)]
mod tests {
    use super::{ViewKey, next_view, view_shortcut};
    use crate::tab::View;
    use egui::{Key, Modifiers};

    /// Modifiers as the OS reports Control held: on Linux and Windows it is also `command`.
    /// The Ctrl key as the keyboard reports it: it is also `command` on Windows and Linux, but not on macOS.
    fn ctrl(mac: bool, shift: bool) -> Modifiers {
        Modifiers { ctrl: true, command: !mac, shift, ..Default::default() }
    }

    /// The command key: Ctrl on Windows and Linux, Cmd on macOS.
    fn cmd(mac: bool) -> Modifiers {
        if mac { Modifiers { mac_cmd: true, command: true, ..Default::default() } } else { ctrl(false, false) }
    }

    /// Runs one frame with a key press; returns the shortcut read and whether the key was left for others.
    fn press(key: Key, modifiers: Modifiers, in_terminal: bool) -> (Option<ViewKey>, bool) {
        let ctx = egui::Context::default();
        let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let input = egui::RawInput { events: vec![event], ..Default::default() };
        let mut got = (None, false);
        let mut out = ctx.run_ui(input, |ui| {
            let k = ui.input_mut(|i| view_shortcut(i, in_terminal));
            let left = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })));
            got = (k, left);
        });
        out.textures_delta.clear();
        got
    }

    /// Checked with both keyboards on every OS (egui's matching does not depend on it), so a macOS
    /// mistake shows up in the Linux CI job too.
    #[test]
    fn view_shortcuts() {
        for mac in [false, true] {
            for term in [false, true] {
                let at = format!("mac {mac}, in terminal {term}");
                assert_eq!(press(Key::Backtick, ctrl(mac, false), term).0, Some(ViewKey::ToggleTerminal), "{at}");
                assert_eq!(press(Key::G, ctrl(mac, true), term).0, Some(ViewKey::Changes), "{at}");
                assert_eq!(press(Key::Num1, cmd(mac), term).0, Some(ViewKey::Changes), "{at}");
                assert_eq!(press(Key::Num2, cmd(mac), term).0, Some(ViewKey::History), "{at}");
                assert_eq!(press(Key::Num3, cmd(mac), term).0, Some(ViewKey::Terminal), "{at}");
                assert_eq!(press(Key::H, Modifiers::NONE, term), (None, true), "{at}");
                assert_eq!(press(Key::G, ctrl(mac, false), term), (None, true), "Ctrl+G stays free: {at}");
            }
            assert_eq!(press(Key::H, ctrl(mac, false), false), (Some(ViewKey::History), false), "mac {mac}");
            assert_eq!(press(Key::H, ctrl(mac, false), true), (None, true), "a shell reads Ctrl+H as Backspace");
        }
        // on macOS the number keys go with Cmd: Ctrl+1 is left alone
        assert_eq!(press(Key::Num1, ctrl(true, false), false), (None, true));
    }

    /// Runs one frame with a key press; returns the undo shortcut read (`Some(true)` = redo).
    fn press_undo(key: Key, modifiers: Modifiers) -> Option<bool> {
        let ctx = egui::Context::default();
        let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let input = egui::RawInput { events: vec![event], ..Default::default() };
        let mut got = None;
        let mut out = ctx.run_ui(input, |ui| got = ui.input_mut(super::undo_shortcut));
        out.textures_delta.clear();
        got
    }

    #[test]
    fn undo_shortcuts() {
        let cmd = Modifiers::COMMAND;
        assert_eq!(press_undo(Key::Z, cmd), Some(false));
        assert_eq!(press_undo(Key::Z, cmd | Modifiers::SHIFT), Some(true));
        assert_eq!(press_undo(Key::Y, cmd), Some(true));
        assert_eq!(press_undo(Key::Z, Modifiers::NONE), None);
    }

    #[test]
    fn ctrl_backtick_toggles_the_terminal() {
        use ViewKey::*;
        assert_eq!(next_view(View::History, View::History, ToggleTerminal), View::Terminal);
        assert_eq!(next_view(View::Terminal, View::History, ToggleTerminal), View::History, "back where it was");
        assert_eq!(next_view(View::Terminal, View::Merge, ToggleTerminal), View::Merge);
        assert_eq!(next_view(View::Terminal, View::History, Terminal), View::Terminal, "Ctrl+3 stays");
        assert_eq!(next_view(View::Terminal, View::History, Changes), View::Changes);
        assert_eq!(next_view(View::Changes, View::Changes, History), View::History);
    }

    #[test]
    fn shell_words_quotes_what_needs_it() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            super::shell_words(&a(&["config", "--global", "merge.tool", "gitout"])),
            "git config --global merge.tool gitout"
        );
        assert_eq!(super::shell_words(&a(&["x", "a \"$B\"", "it's"])), "git x 'a \"$B\"' 'it'\\''s'");
    }
    use super::{repo_name_from_url, third_party};

    #[test]
    fn third_party_list_is_embedded_and_complete() {
        let list = third_party();
        assert!(list.len() > 100, "{}", list.len());
        for name in ["Inter", "JetBrains Mono", "Phosphor Icons"] {
            assert!(list.iter().any(|c| c.name == name), "{name}");
        }
        for prefix in ["egui ", "eframe ", "git2 ", "libgit2-sys ", "syntect ", "egui-phosphor "] {
            assert!(list.iter().any(|c| c.name.starts_with(prefix)), "{prefix}");
        }
        assert!(list.iter().all(|c| !c.license.is_empty() && c.url.starts_with("http")));
    }

    #[test]
    fn repo_names() {
        assert_eq!(repo_name_from_url("https://github.com/user/gitout.git"), "gitout");
        assert_eq!(repo_name_from_url("git@github.com:user/thing.git"), "thing");
        assert_eq!(repo_name_from_url("https://example.com/a/b/"), "b");
        assert_eq!(repo_name_from_url("/local/path/repo"), "repo");
        assert_eq!(repo_name_from_url(""), "repo");
    }
}
