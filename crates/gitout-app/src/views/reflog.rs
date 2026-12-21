//! HEAD history: the reflog of HEAD, to get back to any place HEAD has been, including after
//! commands run outside Gitout.

use egui::RichText;
use gitout_core::model::ReflogEntry;
use gitout_core::model::ResetMode;

use crate::dialogs::Dialog;
use crate::tab::{Action, RepoTab};
use crate::util;

/// How many reflog entries to show.
pub const LIMIT: usize = 500;

/// Splits git's reflog message into what moved HEAD and the rest: "commit (amend): Fix" gives
/// ("commit (amend)", "Fix"). A message without a colon is all detail.
pub fn split_message(message: &str) -> (&str, &str) {
    match message.split_once(": ") {
        Some((kind, rest)) if !kind.contains(' ') || kind.ends_with(')') => (kind, rest),
        _ => ("", message),
    }
}

/// The HEAD history window, while it is open.
pub fn window(ctx: &egui::Context, tab: &mut RepoTab, actions: &mut Vec<Action>) {
    if !tab.show_reflog {
        return;
    }
    let mut open = true;
    let mut to_history = false;
    egui::Window::new(format!("HEAD history — {}", tab.name))
        .id(egui::Id::unique(("reflog", &tab.path)))
        .open(&mut open)
        .default_size([720.0, 420.0])
        .max_size(crate::theme::dialog_room(ctx))
        .show(ctx, |ui| {
            ui.weak(
                "Every place HEAD has been, newest first, including commands run outside Gitout (git's reflog). \
                 Right-click an entry to go back to it.",
            );
            ui.add_space(4.0);
            let Some(entries) = &tab.reflog else {
                ui.spinner();
                return;
            };
            if entries.is_empty() {
                ui.label("No history yet.");
                return;
            }
            let now = util::now_secs();
            let mono = egui::TextStyle::Monospace;
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Grid::new("reflog_rows").striped(true).num_columns(4).show(ui, |ui| {
                    for (i, e) in entries.iter().enumerate() {
                        let (kind, detail) = split_message(&e.message);
                        let r = ui
                            .label(RichText::new(format!("HEAD@{{{i}}}")).text_style(mono.clone()).weak())
                            .union(ui.label(RichText::new(&e.id[..e.id.len().min(7)]).text_style(mono.clone())))
                            .union(ui.label(RichText::new(kind).strong()))
                            .union(ui.label(detail))
                            .union(ui.weak(util::relative_time(now, e.time)));
                        ui.end_row();
                        to_history |= row_menu(r, e, actions);
                    }
                });
            });
        });
    if !open {
        tab.show_reflog = false;
    }
    if to_history {
        tab.view = crate::tab::View::History;
    }
}

/// The right-click menu of an entry; true when it asked to show the commit in history.
fn row_menu(r: egui::Response, e: &ReflogEntry, actions: &mut Vec<Action>) -> bool {
    let mut to_history = false;
    let r = r.on_hover_text(if e.summary.is_empty() { e.id.clone() } else { format!("{}\n{}", e.id, e.summary) });
    r.context_menu(|ui| {
        let mut push = |a: Action, ui: &mut egui::Ui| {
            actions.push(a);
            ui.close();
        };
        if !e.exists {
            ui.weak("This commit is no longer in the repository.");
            return;
        }
        let short = e.id[..e.id.len().min(7)].to_string();
        if ui.button("Reset current branch to here…").clicked() {
            push(
                Action::Dialog(Dialog::Reset { target: e.id.clone(), label: short.clone(), mode: ResetMode::Mixed }),
                ui,
            );
        }
        if ui.button("Create branch here…").clicked() {
            push(
                Action::Dialog(Dialog::CreateBranch {
                    start: Some(e.id.clone()),
                    start_label: format!("{short} {}", e.summary),
                    name: String::new(),
                    checkout: true,
                }),
                ui,
            );
        }
        if ui.button("Checkout (detached)").clicked() {
            push(Action::Checkout(e.id.clone()), ui);
        }
        if ui.button("Show in history").clicked() {
            to_history = true;
            push(Action::SelectCommit(e.id.clone()), ui);
            push(Action::ScrollToSelected, ui);
        }
        ui.separator();
        if ui.button("Copy SHA").clicked() {
            push(Action::Copy(e.id.clone()), ui);
        }
    });
    to_history
}

#[cfg(test)]
mod tests {
    use super::split_message;

    #[test]
    fn reflog_messages_split_into_kind_and_detail() {
        assert_eq!(split_message("commit: Fix it"), ("commit", "Fix it"));
        assert_eq!(split_message("commit (amend): Fix: really"), ("commit (amend)", "Fix: really"));
        assert_eq!(split_message("checkout: moving from main to side"), ("checkout", "moving from main to side"));
        assert_eq!(
            split_message("rebase (finish): returning to refs/heads/x"),
            ("rebase (finish)", "returning to refs/heads/x")
        );
        assert_eq!(split_message("Branch: renamed a to b"), ("Branch", "renamed a to b"));
        assert_eq!(split_message("some words: here"), ("", "some words: here"));
        assert_eq!(split_message("clone"), ("", "clone"));
    }
}
