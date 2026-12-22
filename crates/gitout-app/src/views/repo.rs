//! Layout of one repository tab.

use egui::{RichText, Ui};
use egui_phosphor::regular as icon;
use gitout_core::Op;
use gitout_core::model::{PushForce, RepoState};

use crate::dialogs::Dialog;
use crate::settings::Settings;
use crate::tab::{Action, RepoTab, View};
use crate::theme;
use crate::util;
use crate::views::{changes, compare, difftool, history, merge, sidebar};

pub fn show(ui: &mut Ui, tab: &mut RepoTab, settings: &mut Settings) -> Vec<Action> {
    let mut actions = Vec::new();
    egui::Panel::top("toolbar").frame(theme::toolbar_frame(ui)).show(ui, |ui| toolbar(ui, tab, settings, &mut actions));
    if let Some(snap) = &tab.snapshot
        && snap.state != RepoState::Clean
    {
        egui::Panel::top("state_banner")
            .frame(egui::Frame::new().fill(theme::WARNING.gamma_multiply(0.25)).inner_margin(6))
            .show(ui, |ui| state_banner(ui, tab, &mut actions));
    }
    if settings.show_command_log {
        egui::Panel::bottom("command_log")
            .frame(theme::sidebar_frame(ui))
            .resizable(true)
            .default_size(180.0)
            .show(ui, |ui| command_log(ui, tab, &mut settings.show_command_log));
    }
    egui::Panel::left("sidebar")
        .frame(theme::sidebar_frame(ui))
        .resizable(true)
        .default_size(240.0)
        .min_size(160.0)
        .show(ui, |ui| {
            sidebar::show(ui, tab, settings, &mut actions);
        });
    egui::CentralPanel::no_frame().show(ui, |ui| match tab.view {
        View::Changes => changes::show(ui, tab, settings, &mut actions),
        View::History => history::show(ui, tab, settings, &mut actions),
        View::Compare => compare::show(ui, &mut tab.compare, settings, &mut actions),
        View::DiffTool => difftool::show(ui, &mut tab.diff_tool, &mut actions),
        View::Merge => {
            if let (Some(m), Some(s)) = (&mut tab.merge_tool, &tab.snapshot) {
                m.conflicts =
                    s.status.conflicted.iter().filter(|c| c.ours && c.theirs).map(|c| c.path.clone()).collect();
            }
            merge::show(ui, &mut tab.merge_tool, &mut actions)
        }
        View::Terminal => crate::views::terminal::show(ui, &mut tab.terminals, &tab.path, settings),
    });
    actions
}

fn toolbar(ui: &mut Ui, tab: &RepoTab, settings: &mut Settings, actions: &mut Vec<Action>) {
    let snap = tab.snapshot.as_ref();
    let current = snap.and_then(|s| s.branches.iter().find(|b| b.is_head));
    ui.horizontal(|ui| {
        // The branch comes first, on the left, so the buttons only get the space left over.
        if let Some(s) = snap {
            let head = match (&s.head.branch, s.head.detached) {
                (_, true) => format!("detached at {}", s.head.commit.as_deref().map(|c| &c[..7]).unwrap_or("?")),
                (Some(b), _) => b.clone(),
                (None, _) => "?".into(),
            };
            let max = (ui.available_width() * 0.4).max(60.0);
            ui.scope(|ui| {
                ui.set_max_width(max);
                ui.add(
                    egui::Label::new(RichText::new(format!("{}  {head}", icon::GIT_BRANCH)).family(theme::semibold()))
                        .truncate(),
                )
                .on_hover_text(&head);
            });
            if let Some(b) = current {
                if b.ahead > 0 {
                    ui.label(RichText::new(format!("{} {}", icon::ARROW_UP, b.ahead)).color(theme::SUCCESS))
                        .on_hover_text(format!("{} commit(s) to push", b.ahead));
                }
                if b.behind > 0 {
                    ui.label(RichText::new(format!("{} {}", icon::ARROW_DOWN, b.behind)).color(theme::WARNING))
                        .on_hover_text(format!("{} commit(s) to pull", b.behind));
                }
            }
            ui.separator();
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            // Show labels only when they fit, judged by the width they took last time.
            let editor = crate::editor::command(&settings.editor);
            let full_id = egui::Id::unique(("toolbar_full_width", crate::editor::display_name(editor)));
            let full: Option<f32> = ui.data(|d| d.get_temp(full_id));
            let compact = full.is_some_and(|w| w > ui.available_width());
            // clip sideways only: the row is as tall as one control, the buttons (and the Update submodules
            // outline) a little taller, and clipping their height cuts them off at fractional scales
            let mut clip = ui.clip_rect();
            clip.min.x = clip.min.x.max(ui.max_rect().min.x);
            clip.max.x = clip.max.x.min(ui.max_rect().max.x);
            ui.set_clip_rect(clip);
            let left = ui.min_rect().left();
            toolbar_buttons(ui, tab, snap, current, compact, settings, actions);
            if !compact {
                let w = ui.min_rect().right() - left;
                ui.data_mut(|d| d.insert_temp(full_id, w));
            }
            if let Some(busy) = &tab.busy {
                ui.spinner();
                let text = match &tab.progress {
                    Some(p) => format!("{busy}: {p}"),
                    None => format!("{busy}…"),
                };
                ui.add(egui::Label::new(RichText::new(text).weak()).truncate());
            }
        });
    });
}

/// A toolbar button; icon-only when `compact` (each one has a tooltip naming it).
fn tb<'a>(compact: bool, glyph: &str, label: &str) -> egui::Button<'a> {
    theme::tool_button(glyph, if compact { "" } else { label })
}

#[allow(clippy::too_many_arguments)]
/// What updating submodules to their latest remote commits means.
pub const LATEST_TIP: &str = "Fetch each submodule and check out the newest commit of its remote branch \
                              (git submodule update --init --recursive --remote). They then differ from what \
                              this repository records: commit them to record the new commits.";

fn toolbar_buttons(
    ui: &mut Ui,
    tab: &RepoTab,
    snap: Option<&gitout_core::model::RepoSnapshot>,
    current: Option<&gitout_core::model::BranchInfo>,
    compact: bool,
    settings: &mut Settings,
    actions: &mut Vec<Action>,
) {
    let has_remote = snap.is_some_and(|s| !s.remotes.is_empty());
    if ui.add(theme::tool_button(icon::ARROW_CLOCKWISE, "")).on_hover_text("Refresh (F5)").clicked() {
        actions.push(Action::Refresh);
    }
    let u = &tab.undo_state;
    let undo = ui
        .add_enabled(u.undo.is_some(), theme::tool_button(icon::ARROW_U_UP_LEFT, ""))
        .on_hover_text(u.undo.as_ref().map(|(_, l)| format!("Undo {l}  (Ctrl+Z)")).unwrap_or_default())
        .on_disabled_hover_text("Nothing to undo");
    if undo.clicked() {
        actions.push(Action::Undo { redo: false, id: None });
    }
    let redo = ui
        .add_enabled(u.redo.is_some(), theme::tool_button(icon::ARROW_U_UP_RIGHT, ""))
        .on_hover_text(u.redo.as_ref().map(|(_, l)| format!("Redo {l}  (Ctrl+Shift+Z)")).unwrap_or_default())
        .on_disabled_hover_text("Nothing to redo");
    if redo.clicked() {
        actions.push(Action::Undo { redo: true, id: None });
    }
    ui.separator();
    if ui
        .add_enabled(has_remote, tb(compact, icon::CLOUD_ARROW_DOWN, "Fetch"))
        .on_hover_text("Fetch all remotes")
        .clicked()
    {
        actions.push(Action::Run(Op::Fetch { remote: None, prune: settings.fetch_prune }));
    }
    let pull = ui.add_enabled(has_remote, tb(compact, icon::ARROW_LINE_DOWN, "Pull")).on_hover_text(format!(
        "Pull with {} (change it in Settings → Fetch and pull; right-click for the other)",
        settings.pull_mode.label().to_lowercase()
    ));
    if pull.clicked() {
        actions.push(Action::Run(Op::Pull { rebase: settings.pull_mode.rebase() }));
    }
    pull.context_menu(|ui| {
        if ui.button("Pull (merge)").clicked() {
            actions.push(Action::Run(Op::Pull { rebase: false }));
            ui.close();
        }
        if ui.button("Pull (rebase)").clicked() {
            actions.push(Action::Run(Op::Pull { rebase: true }));
            ui.close();
        }
    });
    if ui
        .add_enabled(has_remote && current.is_some(), tb(compact, icon::ARROW_LINE_UP, "Push"))
        .on_hover_text("Push the current branch")
        .clicked()
        && let (Some(b), Some(s)) = (current, snap)
    {
        let (remote, branch) = sidebar::upstream_parts(b, s);
        actions.push(Action::Dialog(Dialog::Push {
            remote,
            branch,
            set_upstream: b.upstream.is_none(),
            force: PushForce::No,
        }));
    }
    ui.separator();
    if ui.add(tb(compact, icon::GIT_BRANCH, "Branch")).on_hover_text("Create branch from HEAD").clicked() {
        actions.push(Action::Dialog(Dialog::CreateBranch {
            start: None,
            start_label: "HEAD".into(),
            name: String::new(),
            checkout: true,
        }));
    }
    let dirty = snap.is_some_and(|s| !s.status.is_clean());
    if ui.add_enabled(dirty, tb(compact, icon::ARCHIVE, "Stash")).on_hover_text("Stash changes").clicked() {
        actions.push(Action::Dialog(Dialog::Stash {
            message: String::new(),
            include_untracked: true,
            keep_index: false,
        }));
    }
    let has_stash = snap.is_some_and(|s| !s.stashes.is_empty());
    if ui.add_enabled(has_stash, tb(compact, icon::BOX_ARROW_UP, "Pop")).on_hover_text("Pop the latest stash").clicked()
    {
        actions.push(Action::Run(Op::StashPop { index: 0 }));
    }
    if let Some(s) = snap.filter(|s| !s.submodules.is_empty()) {
        let attention = s.submodules.iter().filter(|m| sidebar::submodule_note(m.state).is_some()).count();
        let mut tip = "Check out the commits this repository records for its submodules, cloning any that \
                       are missing (git submodule update --init --recursive).\nRight-click to update to the \
                       latest remote commits instead."
            .to_string();
        if attention > 0 {
            tip += &format!("\n\n{attention} of {} not at the recorded commit or not cloned", s.submodules.len());
        }
        let button = tb(compact, icon::PACKAGE, "Update submodules");
        let r = if attention > 0 { theme::add_outlined(ui, button, theme::WARNING) } else { ui.add(button) };
        let r = r.on_hover_text(tip);
        if r.clicked() {
            actions.push(Action::Run(Op::UpdateSubmodules { paths: vec![], latest: false }));
        }
        r.context_menu(|ui| {
            if ui.button("Update to recorded commits").clicked() {
                actions.push(Action::Run(Op::UpdateSubmodules { paths: vec![], latest: false }));
                ui.close();
            }
            if ui.button("Update to latest remote commits").on_hover_text(LATEST_TIP).clicked() {
                actions.push(Action::Run(Op::UpdateSubmodules { paths: vec![], latest: true }));
                ui.close();
            }
        });
    }
    if ui.add(tb(compact, icon::TREE_STRUCTURE, "Worktree")).on_hover_text("Add a worktree").clicked() {
        let p = tab
            .path
            .parent()
            .map(|p| p.join(format!("{}-wt", tab.name)).to_string_lossy().into_owned())
            .unwrap_or_default();
        actions.push(Action::Dialog(Dialog::AddWorktree {
            path: p,
            mode: settings.worktree_mode,
            branch: String::new(),
            start: String::new(),
        }));
    }
    ui.separator();
    let commands =
        theme::toggle_button(icon::TERMINAL_WINDOW, if compact { "" } else { "Commands" }, settings.show_command_log);
    if ui.add(commands).on_hover_text("Show the git commands Gitout runs (Ctrl+`)").clicked() {
        settings.show_command_log = !settings.show_command_log;
    }
    let editor = crate::editor::command(&settings.editor);
    if ui
        .add(tb(compact, icon::CODE, crate::editor::display_name(editor)))
        .on_hover_text(format!("Open this folder in your editor (Ctrl+Shift+E)\n{editor}"))
        .clicked()
    {
        actions.push(Action::OpenInEditor);
    }
}

fn state_banner(ui: &mut Ui, tab: &RepoTab, actions: &mut Vec<Action>) {
    let Some(snap) = &tab.snapshot else { return };
    let conflicts = snap.status.conflicted.len();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{}  {}", icon::WARNING, snap.state.describe())).family(theme::semibold()));
        if conflicts > 0 {
            ui.label(format!("— {conflicts} conflicted file(s). Resolve them in Changes, then continue."));
        } else {
            ui.label("— no conflicts remaining.");
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Abort").clicked() {
                actions.push(Action::Dialog(Dialog::Confirm {
                    title: "Abort".into(),
                    message: format!(
                        "Abort the {} and restore the previous state?",
                        snap.state.describe().to_lowercase()
                    ),
                    op: Op::Abort,
                    danger: true,
                }));
            }
            if snap.state.can_skip() && ui.button("Skip commit").clicked() {
                actions.push(Action::Run(Op::Skip));
            }
            if ui.add_enabled(conflicts == 0, theme::primary_button(ui, "Continue")).clicked() {
                actions.push(Action::Run(Op::Continue));
            }
            if conflicts > 0 && ui.button("Show conflicts").clicked() {
                actions.push(Action::ShowView(View::Changes));
            }
            // files both sides changed can go straight to the merge tool: pick one when there are several
            let mergeable: Vec<&str> =
                snap.status.conflicted.iter().filter(|c| c.ours && c.theirs).map(|c| c.path.as_str()).collect();
            if tab.view != View::Merge {
                match mergeable.as_slice() {
                    [] => {}
                    [one] => {
                        if ui.button(format!("{}  Resolve {one} in merge tool", icon::GIT_MERGE)).clicked() {
                            actions.push(Action::MergeTool(one.to_string()));
                        }
                    }
                    many => {
                        ui.menu_button(
                            format!("{}  Resolve in merge tool  {}", icon::GIT_MERGE, icon::CARET_DOWN),
                            |ui| {
                                for p in many {
                                    if ui.button(*p).clicked() {
                                        actions.push(Action::MergeTool(p.to_string()));
                                        ui.close();
                                    }
                                }
                            },
                        );
                    }
                }
            }
        });
    });
}

fn command_log(ui: &mut Ui, tab: &mut RepoTab, show: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(theme::section_title("Git commands"));
        ui.weak(format!("{}", tab.command_log.len()));
        ui.weak("·  most reads use libgit2 and are not listed").on_hover_text(
            "Gitout reads status, history, branches and diffs with libgit2 in-process. \
             Every change (stage, commit, checkout, fetch, …) runs the git command shown here.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(theme::tool_button(icon::X, "").small()).on_hover_text("Hide (Ctrl+`)").clicked() {
                *show = false;
            }
            let empty = tab.command_log.is_empty();
            if ui.add_enabled(!empty, theme::tool_button(icon::TRASH, "Clear").small()).clicked() {
                tab.command_log.clear();
            }
            if ui.add_enabled(!empty, theme::tool_button(icon::COPY, "Copy all").small()).clicked() {
                let all: Vec<String> = tab.command_log.iter().map(|r| r.command_line()).collect();
                ui.ctx().copy_text(all.join("\n"));
            }
        });
    });
    let now = util::now_secs();
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        if tab.command_log.is_empty() {
            ui.weak("No git commands run yet. Stage, commit, fetch or check out something to see them here.");
        }
        for (i, rec) in tab.command_log.iter().enumerate() {
            let (glyph, color) = if rec.success { (icon::CHECK, theme::SUCCESS) } else { (icon::X, theme::ERROR) };
            let line = rec.command_line();
            let when = rec
                .finished
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| util::relative_time(now, d.as_secs() as i64))
                .unwrap_or_default();
            let out = format!("{}{}", rec.stdout, rec.stderr);
            let row = |ui: &mut Ui| {
                ui.label(RichText::new(glyph).color(color));
                let r =
                    ui.add(egui::Label::new(RichText::new(&line).monospace()).truncate().sense(egui::Sense::click()));
                ui.weak(format!("{} ms · {when}", rec.duration.as_millis()));
                r
            };
            let r = if out.trim().is_empty() {
                ui.horizontal(row).inner
            } else {
                let id = ui.make_persistent_id(("cmd", i));
                egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
                    .show_header(ui, row)
                    .body(|ui| {
                        ui.add(
                            egui::Label::new(RichText::new(util_trim(&out)).monospace().small())
                                .wrap()
                                .selectable(true),
                        );
                    })
                    .1
                    .inner
            };
            let r = r.on_hover_text(format!("{line}\n\nRight-click to copy"));
            r.context_menu(|ui| {
                if ui.button("Copy command").clicked() {
                    ui.ctx().copy_text(line.clone());
                    ui.close();
                }
                if ui.add_enabled(!out.trim().is_empty(), egui::Button::new("Copy output")).clicked() {
                    ui.ctx().copy_text(out.clone());
                    ui.close();
                }
            });
        }
        if let Some(busy) = &tab.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(format!("{busy}…"));
            });
        }
    });
}

fn util_trim(s: &str) -> String {
    const MAX: usize = 20_000;
    if s.len() > MAX { format!("{}…", &s[..s.floor_char_boundary(MAX)]) } else { s.trim_end().to_string() }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tab on a fresh repository (branch `main`, one commit), once its snapshot has arrived.
    pub(crate) fn tab_on_repo(dir: &std::path::Path, ctx: &egui::Context) -> RepoTab {
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(dir)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "T"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-q", "-m", "a"]);
        let mut tab = RepoTab::open(dir.to_path_buf(), &Settings::default(), ctx).unwrap();
        let start = std::time::Instant::now();
        while tab.snapshot.is_none() {
            assert!(start.elapsed().as_secs() < 20, "no snapshot");
            std::thread::sleep(std::time::Duration::from_millis(20));
            tab.poll();
        }
        tab
    }

    /// Where the text containing `needle` is painted (its left edge), if anywhere.
    pub(crate) fn text_x(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<f32> {
        shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => Some(t.pos.x),
            _ => None,
        })
    }

    /// Seen on Windows at 115%: the warning outline of Update submodules was cut off at the bottom.
    #[test]
    fn the_update_submodules_outline_is_not_clipped_at_any_scale() {
        use gitout_core::model::{SubmoduleInfo, SubmoduleState};
        let dir = tempfile::TempDir::new().unwrap();
        let ctx = egui::Context::default();
        let mut tab = tab_on_repo(dir.path(), &ctx);
        tab.snapshot.as_mut().unwrap().submodules.push(SubmoduleInfo {
            name: "lib".into(),
            path: "lib".into(),
            url: None,
            recorded: None,
            head: None,
            state: SubmoduleState::Uninitialized,
        });
        let mut settings = Settings::default();
        for scale in [1.0, 1.1, 1.15, 1.25, 1.5, 1.75] {
            ctx.set_pixels_per_point(scale);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 300.0) / scale)),
                ..Default::default()
            };
            // two frames: the first one measures the buttons
            for _ in 0..2 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    egui::Panel::top("toolbar")
                        .frame(theme::toolbar_frame(ui))
                        .show(ui, |ui| toolbar(ui, &tab, &mut settings, &mut Vec::new()));
                });
                out.textures_delta.clear();
                let outline = out
                    .shapes
                    .iter()
                    .find_map(|c| match &c.shape {
                        egui::Shape::Rect(r) if r.stroke.color == theme::WARNING => Some((r.rect, c.clip_rect)),
                        _ => None,
                    })
                    .expect("the outline is painted");
                let (rect, clip) = outline;
                // a whole screen pixel to spare, for rounding and anti-aliasing
                let room = (clip.max.y - rect.max.y).min(rect.min.y - clip.min.y) * scale;
                assert!(room >= 1.0, "at {scale}: outline {rect:?} clipped by {clip:?} ({room} px to spare)");
            }
        }
    }

    #[test]
    fn the_current_branch_is_at_the_left_of_the_toolbar() {
        let dir = tempfile::TempDir::new().unwrap();
        let ctx = egui::Context::default();
        let tab = tab_on_repo(dir.path(), &ctx);
        let mut settings = Settings::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 60.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| toolbar(ui, &tab, &mut settings, &mut Vec::new()));
        out.textures_delta.clear();
        let branch = text_x(&out.shapes, "main").expect("the branch is shown");
        let fetch = text_x(&out.shapes, "Fetch").expect("the Fetch button is shown");
        assert!(branch < fetch, "branch at {branch}, Fetch at {fetch}");
        assert!(branch < 40.0, "the branch starts the toolbar (x = {branch})");
    }
}
