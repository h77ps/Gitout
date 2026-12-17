//! Working copy: conflicts, unstaged and staged files, commit box, diff.

use egui::{RichText, Ui};
use oxigit_core::Op;
use oxigit_core::model::{ChangeKind, ConflictSide, DiffTarget, RepoState, StatusEntry};

use crate::dialogs::Dialog;
use crate::settings::Settings;
use crate::tab::{Action, RepoTab};
use crate::theme;
use crate::views::diff::{self, DiffMode};

pub fn show(ui: &mut Ui, tab: &mut RepoTab, settings: &Settings, actions: &mut Vec<Action>) {
    egui::Panel::left("changes_list").resizable(true).default_size(340.0).min_size(220.0).show(ui, |ui| {
        egui::Panel::bottom("commit_box").resizable(false).show(ui, |ui| commit_box(ui, tab, actions));
        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| file_lists(ui, tab, actions));
        });
    });
    egui::CentralPanel::default_margins().show(ui, |ui| {
        let Some(sel) = &tab.selected_change else {
            ui.centered_and_justified(|ui| ui.weak("Select a file to see its changes"));
            return;
        };
        let mode = if sel.staged { DiffMode::Staged } else { DiffMode::Unstaged };
        let conflicted = tab.snapshot.as_ref().is_some_and(|s| s.status.conflicted.iter().any(|c| c.path == sel.path));
        match &tab.working_diff {
            Some(d) => {
                let mode = if conflicted { DiffMode::ReadOnly } else { mode };
                diff::show(ui, d, mode, &mut tab.line_selection, settings.dark, actions)
            }
            None => {
                ui.weak("No changes to show");
            }
        }
    });
}

fn split_path(p: &str) -> (&str, &str) {
    match p.rfind('/') {
        Some(i) => (&p[..=i], &p[i + 1..]),
        None => ("", p),
    }
}

fn entry_row(ui: &mut Ui, e: &StatusEntry, selected: bool) -> egui::Response {
    let (dir, file) = split_path(&e.path);
    ui.horizontal(|ui| {
        ui.label(RichText::new(e.kind.letter()).monospace().color(theme::kind_color(e.kind)).strong());
        let mut job = egui::text::LayoutJob::default();
        let style = ui.style();
        let strong = style.visuals.strong_text_color();
        let weak = style.visuals.weak_text_color();
        let font = egui::TextStyle::Body.resolve(style);
        job.append(file, 0.0, egui::TextFormat::simple(font.clone(), strong));
        if !dir.is_empty() {
            job.append(&format!("  {}", dir.trim_end_matches('/')), 0.0, egui::TextFormat::simple(font.clone(), weak));
        }
        if let Some(old) = &e.old_path {
            job.append(&format!("  ← {old}"), 0.0, egui::TextFormat::simple(font, weak));
        }
        ui.add(egui::Button::selectable(selected, job).truncate()).on_hover_text(&e.path)
    })
    .inner
}

fn section_header(ui: &mut Ui, title: &str, count: usize, add_buttons: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{title} ({count})")).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add_buttons);
    });
}

fn file_lists(ui: &mut Ui, tab: &mut RepoTab, actions: &mut Vec<Action>) {
    let Some(snap) = &tab.snapshot else {
        ui.spinner();
        return;
    };
    let status = &snap.status;
    let sel = tab.selected_change.as_ref().map(|s| (s.path.as_str(), s.staged));

    if !status.conflicted.is_empty() {
        section_header(ui, "Conflicts", status.conflicted.len(), |_| {});
        for c in &status.conflicted {
            let selected = sel == Some((c.path.as_str(), false));
            ui.horizontal(|ui| {
                ui.label(RichText::new("!").monospace().color(theme::WARNING).strong());
                let r =
                    ui.add(egui::Button::selectable(selected, c.path.as_str()).truncate()).on_hover_text(c.describe());
                if r.clicked() {
                    actions.push(Action::SelectChange { path: c.path.clone(), staged: false });
                }
                r.context_menu(|ui| {
                    if ui.button("Open merge tool").clicked() {
                        actions.push(Action::MergeTool(c.path.clone()));
                        ui.close();
                    }
                    if ui.button("Copy path").clicked() {
                        actions.push(Action::Copy(c.path.clone()));
                        ui.close();
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.weak(c.describe());
                let resolve = |side| Action::Run(Op::ResolveConflict { path: c.path.clone(), side });
                if ui.small_button("Use ours").clicked() {
                    actions.push(resolve(ConflictSide::Ours));
                }
                if ui.small_button("Use theirs").clicked() {
                    actions.push(resolve(ConflictSide::Theirs));
                }
                if ui
                    .small_button("Mark resolved")
                    .on_hover_text("Stage the file as it is in the working tree")
                    .clicked()
                {
                    actions.push(Action::Run(Op::MarkResolved { paths: vec![c.path.clone()] }));
                }
            });
        }
        ui.separator();
    }

    let unstaged_paths: Vec<String> = status.unstaged.iter().map(|e| e.path.clone()).collect();
    section_header(ui, "Unstaged", status.unstaged.len(), |ui| {
        if !status.unstaged.is_empty() {
            if ui.small_button("Stage all").clicked() {
                actions.push(Action::Run(Op::StageAll));
            }
            if ui.small_button("Discard all").clicked() {
                actions.push(Action::Dialog(Dialog::Confirm {
                    title: "Discard all changes".into(),
                    message: format!(
                        "Discard all unstaged changes in {} file(s)? Untracked files will be deleted. This cannot be undone.",
                        unstaged_paths.len()
                    ),
                    op: Op::Discard { paths: unstaged_paths.clone() },
                    danger: true,
                }));
            }
        }
    });
    for e in &status.unstaged {
        let selected = sel == Some((e.path.as_str(), false));
        let r = entry_row(ui, e, selected);
        if r.clicked() {
            actions.push(Action::SelectChange { path: e.path.clone(), staged: false });
        }
        if r.double_clicked() {
            actions.push(Action::Run(Op::Stage { paths: vec![e.path.clone()] }));
        }
        r.context_menu(|ui| {
            if ui.button("Stage").clicked() {
                actions.push(Action::Run(Op::Stage { paths: vec![e.path.clone()] }));
                ui.close();
            }
            let what = if e.kind == ChangeKind::Untracked { "Delete file" } else { "Discard changes" };
            if ui.button(what).clicked() {
                actions.push(Action::Dialog(Dialog::Confirm {
                    title: what.into(),
                    message: format!("{what} in {}? This cannot be undone.", e.path),
                    op: Op::Discard { paths: vec![e.path.clone()] },
                    danger: true,
                }));
                ui.close();
            }
            ui.separator();
            if e.kind != ChangeKind::Untracked && ui.button("Open in diff tool").clicked() {
                actions.push(Action::DiffTool { target: DiffTarget::Unstaged, path: e.path.clone() });
                ui.close();
            }
            if ui.button("Copy path").clicked() {
                actions.push(Action::Copy(e.path.clone()));
                ui.close();
            }
        });
    }
    ui.separator();

    section_header(ui, "Staged", status.staged.len(), |ui| {
        if !status.staged.is_empty() && ui.small_button("Unstage all").clicked() {
            actions.push(Action::Run(Op::UnstageAll));
        }
    });
    for e in &status.staged {
        let selected = sel == Some((e.path.as_str(), true));
        let r = entry_row(ui, e, selected);
        let mut paths = vec![e.path.clone()];
        if let Some(old) = &e.old_path {
            paths.push(old.clone());
        }
        if r.clicked() {
            actions.push(Action::SelectChange { path: e.path.clone(), staged: true });
        }
        if r.double_clicked() {
            actions.push(Action::Run(Op::Unstage { paths: paths.clone() }));
        }
        r.context_menu(|ui| {
            if ui.button("Unstage").clicked() {
                actions.push(Action::Run(Op::Unstage { paths: paths.clone() }));
                ui.close();
            }
            ui.separator();
            if ui.button("Open in diff tool").clicked() {
                actions.push(Action::DiffTool { target: DiffTarget::Staged, path: e.path.clone() });
                ui.close();
            }
            if ui.button("Copy path").clicked() {
                actions.push(Action::Copy(e.path.clone()));
                ui.close();
            }
        });
    }
    if status.is_clean() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| ui.weak("Working tree clean"));
    }
}

fn commit_box(ui: &mut Ui, tab: &mut RepoTab, actions: &mut Vec<Action>) {
    let Some(snap) = &tab.snapshot else { return };
    let merging = snap.state == RepoState::Merging;
    let has_conflicts = !snap.status.conflicted.is_empty();
    let staged = !snap.status.staged.is_empty();
    let unborn = snap.head.unborn;
    ui.add_space(4.0);
    let hint = if merging { "Merge commit message (leave empty for default)" } else { "Commit message" };
    let edit = ui.add(
        egui::TextEdit::multiline(&mut tab.commit_msg)
            .hint_text(hint)
            .desired_rows(4)
            .desired_width(f32::INFINITY)
            .id_salt("commit_msg"),
    );
    let summary_len = tab.commit_msg.lines().next().map(|l| l.chars().count()).unwrap_or(0);
    ui.horizontal(|ui| {
        let was = tab.amend;
        ui.add_enabled(!merging && !unborn, egui::Checkbox::new(&mut tab.amend, "Amend"))
            .on_hover_text("Replace the last commit");
        if tab.amend
            && !was
            && tab.commit_msg.trim().is_empty()
            && let Some(m) = tab.head_message()
        {
            tab.commit_msg = m;
        }
        ui.checkbox(&mut tab.signoff, "Sign-off");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let color = if summary_len > 72 {
                theme::ERROR
            } else if summary_len > 50 {
                theme::WARNING
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(RichText::new(summary_len.to_string()).small().color(color)).on_hover_text("Summary line length");
        });
    });
    let msg_empty = tab.commit_msg.trim().is_empty();
    let (label, enabled) = if merging {
        ("Commit merge", !has_conflicts)
    } else if tab.amend {
        ("Amend last commit", !msg_empty)
    } else {
        ("Commit", staged && !msg_empty)
    };
    let shortcut = edit.has_focus() && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
    let clicked = ui
        .add_enabled(
            enabled,
            egui::Button::new(RichText::new(label).strong()).min_size(egui::vec2(ui.available_width(), 28.0)),
        )
        .on_hover_text("Ctrl+Enter")
        .clicked();
    if enabled && (clicked || shortcut) {
        if merging && msg_empty {
            actions.push(Action::Run(Op::Continue));
        } else {
            actions.push(Action::Run(Op::Commit {
                message: tab.commit_msg.clone(),
                amend: tab.amend,
                signoff: tab.signoff,
                allow_empty: false,
            }));
        }
    }
    ui.add_space(4.0);
}

#[cfg(test)]
mod tests {
    use super::split_path;

    #[test]
    fn splits_paths() {
        assert_eq!(split_path("a/b/c.rs"), ("a/b/", "c.rs"));
        assert_eq!(split_path("c.rs"), ("", "c.rs"));
    }
}
