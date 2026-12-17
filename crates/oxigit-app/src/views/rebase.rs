//! Interactive rebase todo editor.

use egui::{RichText, Ui};
use oxigit_core::Op;
use oxigit_core::model::{TodoAction, TodoItem};

use crate::tab::Action;
use crate::theme;

#[derive(Debug, Clone)]
pub struct RebaseEditor {
    pub base: Option<String>,
    /// Oldest first (the order git applies them).
    pub items: Vec<TodoItem>,
    pub autostash: bool,
    pub editing: Option<usize>,
}

impl RebaseEditor {
    pub fn new(base: Option<String>, items: Vec<TodoItem>) -> Self {
        RebaseEditor { base, items, autostash: true, editing: None }
    }

    pub fn move_item(&mut self, from: usize, up: bool) {
        let to = if up { from.checked_sub(1) } else { Some(from + 1) };
        if let Some(to) = to.filter(|&t| t < self.items.len()) {
            self.items.swap(from, to);
            if let Some(e) = self.editing.as_mut() {
                if *e == from {
                    *e = to;
                } else if *e == to {
                    *e = from;
                }
            }
        }
    }

    /// Problems that would make git reject the todo list.
    pub fn validate(&self) -> Result<(), String> {
        let first = self.items.iter().find(|i| i.action != TodoAction::Drop);
        if let Some(i) = first
            && matches!(i.action, TodoAction::Squash | TodoAction::Fixup)
        {
            return Err(format!("\"{}\" cannot be squashed: there is no earlier commit to combine it with", i.summary));
        }
        Ok(())
    }

    pub fn is_unchanged(&self, original: &[TodoItem]) -> bool {
        self.items == original
    }

    pub fn op(&self) -> Op {
        Op::InteractiveRebase { base: self.base.clone(), todo: self.items.clone(), autostash: self.autostash }
    }
}

pub enum EditorOutcome {
    Open,
    Cancel,
    Start(Action),
}

/// Draws the editor in a window. Items are shown newest at the top, like the history.
pub fn show(editor: &mut RebaseEditor, ctx: &egui::Context) -> EditorOutcome {
    let mut outcome = EditorOutcome::Open;
    egui::Modal::new(egui::Id::new("rebase_editor")).show(ctx, |ui: &mut Ui| {
        ui.set_width(720.0);
        ui.heading("Interactive rebase");
        let base = editor.base.as_deref().map(|b| if b.len() == 40 { &b[..7] } else { b }).unwrap_or("root");
        ui.weak(format!("Rewriting {} commit(s) on top of {base}. Newest commit is at the top.", editor.items.len()));
        ui.separator();
        let n = editor.items.len();
        let mut mv: Option<(usize, bool)> = None;
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for idx in (0..n).rev() {
                let item = &mut editor.items[idx];
                ui.horizontal(|ui| {
                    // "up" in the list = newer = later in git's order
                    if ui.add_enabled(idx + 1 < n, egui::Button::new("⏶").small()).on_hover_text("Move up (later)").clicked() {
                        mv = Some((idx, false));
                    }
                    if ui.add_enabled(idx > 0, egui::Button::new("⏷").small()).on_hover_text("Move down (earlier)").clicked() {
                        mv = Some((idx, true));
                    }
                    egui::ComboBox::from_id_salt(("todo_action", idx)).width(80.0).selected_text(item.action.as_str()).show_ui(ui, |ui| {
                        for a in TodoAction::ALL {
                            ui.selectable_value(&mut item.action, a, a.as_str());
                        }
                    });
                    ui.monospace(&item.commit[..7.min(item.commit.len())]);
                    let mut text = RichText::new(&item.summary);
                    if item.action == TodoAction::Drop {
                        text = text.strikethrough().weak();
                    }
                    ui.add(egui::Label::new(text).truncate());
                    if matches!(item.action, TodoAction::Reword | TodoAction::Squash | TodoAction::Fixup) {
                        let label = if item.message.is_some() { "✏ message*" } else { "✏ message" };
                        if ui.small_button(label).clicked() {
                            if item.message.is_none() {
                                item.message = Some(item.summary.clone());
                            }
                            editor.editing = Some(idx);
                        }
                    }
                });
                if editor.editing == Some(idx) {
                    let item = &mut editor.items[idx];
                    let msg = item.message.get_or_insert_with(String::new);
                    ui.add(egui::TextEdit::multiline(msg).desired_rows(3).desired_width(f32::INFINITY).hint_text("New commit message"));
                    if item.action == TodoAction::Reword && msg.trim().is_empty() {
                        ui.colored_label(theme::WARNING, "Empty message: the original message is kept.");
                    }
                }
            }
        });
        if let Some((i, up)) = mv {
            editor.move_item(i, up);
        }
        ui.separator();
        ui.checkbox(&mut editor.autostash, "Stash local changes automatically");
        ui.weak("pick = keep · reword = change message · edit = stop to amend · squash = combine with previous (keeps message) · fixup = combine, discard message · drop = remove");
        let valid = editor.validate();
        if let Err(e) = &valid {
            ui.colored_label(theme::ERROR, e);
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(valid.is_ok(), egui::Button::new(RichText::new("Start rebase").strong())).clicked() {
                outcome = EditorOutcome::Start(Action::Run(editor.op()));
            }
            if ui.button("Cancel").clicked() {
                outcome = EditorOutcome::Cancel;
            }
        });
    });
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(n: usize) -> Vec<TodoItem> {
        (0..n)
            .map(|i| TodoItem { action: TodoAction::Pick, commit: format!("{i:040}"), summary: format!("c{i}"), message: None })
            .collect()
    }

    #[test]
    fn moving_items() {
        let mut e = RebaseEditor::new(None, items(3));
        e.editing = Some(0);
        e.move_item(0, false);
        assert_eq!(e.items[1].summary, "c0");
        assert_eq!(e.editing, Some(1));
        e.move_item(0, true); // no-op at top
        assert_eq!(e.items[0].summary, "c1");
        e.move_item(2, false); // no-op at bottom
        assert_eq!(e.items[2].summary, "c2");
    }

    #[test]
    fn validation() {
        let mut e = RebaseEditor::new(None, items(3));
        assert!(e.validate().is_ok());
        e.items[0].action = TodoAction::Fixup;
        assert!(e.validate().is_err());
        e.items[0].action = TodoAction::Drop;
        e.items[1].action = TodoAction::Squash;
        assert!(e.validate().is_err());
        e.items[1].action = TodoAction::Pick;
        e.items[2].action = TodoAction::Squash;
        assert!(e.validate().is_ok());
        let orig = items(3);
        assert!(!e.is_unchanged(&orig));
        assert!(RebaseEditor::new(None, orig.clone()).is_unchanged(&orig));
    }

    #[test]
    fn produces_op() {
        let e = RebaseEditor::new(Some("abc".into()), items(1));
        assert!(matches!(e.op(), Op::InteractiveRebase { base: Some(b), autostash: true, .. } if b == "abc"));
    }
}
