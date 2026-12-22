//! Comparison of a ref with HEAD: commits on each side and the changes the ref brings.

use egui::{RichText, Ui};
use gitout_core::model::{CommitInfo, DiffTarget};

use crate::settings::Settings;
use crate::tab::{Action, CompareState, View};
use crate::theme;
use crate::util;
use crate::views::diff::{self, DiffMode};

pub fn show(ui: &mut Ui, compare: &mut Option<CompareState>, settings: &mut Settings, actions: &mut Vec<Action>) {
    let Some(state) = compare.as_mut() else {
        ui.centered_and_justified(|ui| {
            ui.weak("Nothing to compare. Right-click a branch or tag and choose \"Compare with HEAD\".")
        });
        return;
    };
    egui::Panel::top("compare_header").show(ui, |ui| header(ui, state, actions));
    let Some(data) = &state.data else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak(format!("Comparing {} with HEAD…", state.other));
        });
        return;
    };
    let selected_file = &mut state.selected_file;
    egui::Panel::left("compare_lists").resizable(true).default_size(320.0).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            commit_list(
                ui,
                "cmp_ahead",
                format!("Only in {} ({})", data.other, data.ahead_count),
                &data.ahead,
                data.ahead_count,
                actions,
            );
            commit_list(
                ui,
                "cmp_behind",
                format!("Only in HEAD ({})", data.behind_count),
                &data.behind,
                data.behind_count,
                actions,
            );
            ui.separator();
            ui.strong(format!("{} file(s) changed", data.files.len())).on_hover_text(if data.merge_base.is_some() {
                "Changes since the common ancestor (what merging would bring in)"
            } else {
                "Unrelated histories: direct difference between the two trees"
            });
            for (i, f) in data.files.iter().enumerate() {
                let (a, r) = f.diff.added_removed();
                let r = ui.horizontal(|ui| {
                    theme::kind_badge(ui, f.diff.kind);
                    let resp = ui.add(egui::Button::selectable(*selected_file == i, f.diff.path.as_str()).truncate());
                    ui.weak(format!("+{a} -{r}"));
                    resp
                });
                if r.inner.clicked() {
                    *selected_file = i;
                }
                r.inner.context_menu(|ui| {
                    let from = data.merge_base.clone().unwrap_or_else(|| data.base.clone());
                    let target = DiffTarget::Range { from, to: data.other.clone() };
                    if f.diff.kind != gitout_core::model::ChangeKind::Deleted {
                        crate::views::open_in_editor_item(ui, &f.diff.path, actions);
                    }
                    if ui.button("Open in diff tool").clicked() {
                        actions.push(Action::DiffTool { target: target.clone(), path: f.diff.path.clone() });
                        ui.close();
                    }
                    if ui.button("Open in external diff tool").clicked() {
                        actions.push(Action::ExternalDiffTool { target, path: f.diff.path.clone() });
                        ui.close();
                    }
                    if ui.button("Copy path").clicked() {
                        actions.push(Action::Copy(f.diff.path.clone()));
                        ui.close();
                    }
                });
            }
        });
    });
    egui::CentralPanel::default_margins().show(ui, |ui| match data.files.get(*selected_file) {
        Some(d) => {
            let mut none = Default::default();
            diff::show(ui, d, DiffMode::ReadOnly, &mut none, settings, actions);
        }
        None => {
            ui.centered_and_justified(|ui| ui.weak(format!("{} brings no changes", data.other)));
        }
    });
}

fn header(ui: &mut Ui, state: &CompareState, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{}  {}", egui_phosphor::regular::ARROWS_LEFT_RIGHT, state.other)).strong());
        ui.weak("compared with");
        ui.label(RichText::new(state.data.as_ref().map_or("HEAD", |d| d.base.as_str())).strong());
        if let Some(d) = &state.data {
            ui.weak(format!("· {} ahead, {} behind", d.ahead_count, d.behind_count));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(format!("{}  Close", egui_phosphor::regular::X)).clicked() {
                actions.push(Action::CloseCompare);
            }
        });
    });
}

fn commit_list(ui: &mut Ui, id: &str, title: String, commits: &[CommitInfo], total: usize, actions: &mut Vec<Action>) {
    egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt(id).default_open(true).show(ui, |ui| {
        if commits.is_empty() {
            ui.weak("None");
        }
        let now = util::now_secs();
        for c in commits {
            let r = ui
                .add(egui::Button::selectable(false, format!("{}  {}", c.short_id, c.summary)).truncate())
                .on_hover_text(format!("{} · {}", c.author_name, util::relative_time(now, c.author_time)));
            if r.clicked() {
                actions.push(Action::SelectCommit(c.id.clone()));
                actions.push(Action::ShowView(View::History));
                actions.push(Action::ScrollToSelected);
            }
        }
        if total > commits.len() {
            ui.weak(format!("…and {} more", total - commits.len()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::{CompareData, DiffData};
    use gitout_core::model::{ChangeKind, FileDiff};

    fn commit(summary: &str) -> CommitInfo {
        CommitInfo {
            id: format!("{summary:0<40}"),
            short_id: summary.into(),
            summary: summary.into(),
            message: summary.into(),
            author_name: "A".into(),
            author_email: "a@e".into(),
            author_time: 0,
            author_offset: 0,
            committer_name: "A".into(),
            committer_email: "a@e".into(),
            committer_time: 0,
            parents: vec![],
        }
    }

    fn render(state: Option<CompareState>) -> Vec<Action> {
        let ctx = egui::Context::default();
        let mut state = state;
        let mut actions = Vec::new();
        let mut settings = Settings::default();
        let mut out = ctx.run_ui(Default::default(), |ui| show(ui, &mut state, &mut settings, &mut actions));
        out.textures_delta.clear();
        actions
    }

    #[test]
    fn renders_loading_empty_and_loaded_states() {
        assert!(render(None).is_empty());
        assert!(render(Some(CompareState::new("feature".into()))).is_empty());
        let mut s = CompareState::new("feature".into());
        s.accept(CompareData {
            base: "HEAD".into(),
            other: "feature".into(),
            merge_base: Some("b".repeat(40)),
            ahead: vec![commit("f1")],
            behind: vec![],
            ahead_count: 3,
            behind_count: 0,
            files: vec![DiffData {
                diff: FileDiff {
                    path: "a.txt".into(),
                    old_path: None,
                    kind: ChangeKind::Added,
                    binary: false,
                    hunks: vec![],
                    truncated: false,
                },
                highlight: None,
                split: vec![],
            }],
        });
        assert!(render(Some(s)).is_empty());
    }
}
