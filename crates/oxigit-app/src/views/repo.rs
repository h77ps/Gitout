//! Layout of one repository tab.

use egui::{RichText, Ui};
use egui_phosphor::regular as icon;
use oxigit_core::Op;
use oxigit_core::model::RepoState;

use crate::dialogs::{Dialog, WorktreeMode};
use crate::settings::Settings;
use crate::tab::{Action, RepoTab, View};
use crate::theme;
use crate::views::{changes, compare, history, sidebar};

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
        egui::Panel::bottom("command_log").resizable(true).default_size(160.0).show(ui, |ui| command_log(ui, tab));
    }
    egui::Panel::left("sidebar")
        .frame(theme::sidebar_frame(ui))
        .resizable(true)
        .default_size(240.0)
        .min_size(160.0)
        .show(ui, |ui| {
            sidebar::show(ui, tab, &mut actions);
        });
    egui::CentralPanel::no_frame().show(ui, |ui| match tab.view {
        View::Changes => changes::show(ui, tab, settings, &mut actions),
        View::History => history::show(ui, tab, settings, &mut actions),
        View::Compare => compare::show(ui, &mut tab.compare, settings, &mut actions),
    });
    actions
}

fn toolbar(ui: &mut Ui, tab: &RepoTab, settings: &Settings, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let snap = tab.snapshot.as_ref();
        let has_remote = snap.is_some_and(|s| !s.remotes.is_empty());
        if ui.add(theme::tool_button(icon::ARROW_CLOCKWISE, "")).on_hover_text("Refresh (F5)").clicked() {
            actions.push(Action::Refresh);
        }
        ui.separator();
        if ui
            .add_enabled(has_remote, theme::tool_button(icon::CLOUD_ARROW_DOWN, "Fetch"))
            .on_hover_text("Fetch all remotes")
            .clicked()
        {
            actions.push(Action::Run(Op::Fetch { remote: None, prune: settings.fetch_prune }));
        }
        let pull = ui
            .add_enabled(has_remote, theme::tool_button(icon::ARROW_LINE_DOWN, "Pull"))
            .on_hover_text("Pull (right-click for options)");
        if pull.clicked() {
            actions.push(Action::Run(Op::Pull { rebase: settings.pull_rebase }));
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
        let current = snap.and_then(|s| s.branches.iter().find(|b| b.is_head));
        if ui.add_enabled(has_remote && current.is_some(), theme::tool_button(icon::ARROW_LINE_UP, "Push")).clicked()
            && let (Some(b), Some(s)) = (current, snap)
        {
            let (remote, branch) = sidebar::upstream_parts(b, s);
            actions.push(Action::Dialog(Dialog::Push {
                remote,
                branch,
                set_upstream: b.upstream.is_none(),
                force_with_lease: false,
            }));
        }
        ui.separator();
        if ui.add(theme::tool_button(icon::GIT_BRANCH, "Branch")).on_hover_text("Create branch from HEAD").clicked() {
            actions.push(Action::Dialog(Dialog::CreateBranch {
                start: None,
                start_label: "HEAD".into(),
                name: String::new(),
                checkout: true,
            }));
        }
        let dirty = snap.is_some_and(|s| !s.status.is_clean());
        if ui.add_enabled(dirty, theme::tool_button(icon::ARCHIVE, "Stash")).clicked() {
            actions.push(Action::Dialog(Dialog::Stash {
                message: String::new(),
                include_untracked: true,
                keep_index: false,
            }));
        }
        let has_stash = snap.is_some_and(|s| !s.stashes.is_empty());
        if ui
            .add_enabled(has_stash, theme::tool_button(icon::BOX_ARROW_UP, "Pop"))
            .on_hover_text("Pop the latest stash")
            .clicked()
        {
            actions.push(Action::Run(Op::StashPop { index: 0 }));
        }
        if ui.add(theme::tool_button(icon::TREE_STRUCTURE, "Worktree")).on_hover_text("Add a worktree").clicked() {
            let p = tab
                .path
                .parent()
                .map(|p| p.join(format!("{}-wt", tab.name)).to_string_lossy().into_owned())
                .unwrap_or_default();
            actions.push(Action::Dialog(Dialog::AddWorktree {
                path: p,
                mode: WorktreeMode::NewBranch,
                branch: String::new(),
                start: String::new(),
            }));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(s) = snap {
                let head = match (&s.head.branch, s.head.detached) {
                    (_, true) => format!("detached at {}", s.head.commit.as_deref().map(|c| &c[..7]).unwrap_or("?")),
                    (Some(b), _) => b.clone(),
                    (None, _) => "?".into(),
                };
                if let Some(b) = current {
                    if b.behind > 0 {
                        ui.label(RichText::new(format!("{} {}", icon::ARROW_DOWN, b.behind)).color(theme::WARNING));
                    }
                    if b.ahead > 0 {
                        ui.label(RichText::new(format!("{} {}", icon::ARROW_UP, b.ahead)).color(theme::SUCCESS));
                    }
                }
                ui.label(RichText::new(format!("{}  {head}", icon::GIT_BRANCH)).family(theme::semibold()));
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
        });
    });
}

fn command_log(ui: &mut Ui, tab: &RepoTab) {
    ui.horizontal(|ui| {
        ui.label(theme::section_title("Command log"));
        ui.weak(format!("({} commands)", tab.command_log.len()));
    });
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        for (i, rec) in tab.command_log.iter().enumerate() {
            let color = if rec.success { theme::SUCCESS } else { theme::ERROR };
            let header = RichText::new(format!(
                "{} {}  ({} ms)",
                if rec.success { icon::CHECK } else { icon::X },
                rec.command_line(),
                rec.duration.as_millis()
            ))
            .monospace()
            .color(color);
            let out = format!("{}{}", rec.stdout, rec.stderr);
            if out.trim().is_empty() {
                ui.label(header);
            } else {
                egui::CollapsingHeader::new(header).id_salt(("cmd", i)).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(util_trim(&out)).monospace().small()).wrap());
                });
            }
        }
    });
}

fn util_trim(s: &str) -> String {
    const MAX: usize = 20_000;
    if s.len() > MAX { format!("{}…", &s[..s.floor_char_boundary(MAX)]) } else { s.trim_end().to_string() }
}
