//! Interactive rebase todo editor.

use egui::{RichText, Ui};
use gitout_core::Op;
use gitout_core::model::{TodoAction, TodoItem};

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

    /// Moves item `from` so it ends up at index `to` (clamped), keeping the
    /// message editor on the same item.
    pub fn move_to(&mut self, from: usize, to: usize) {
        if from >= self.items.len() {
            return;
        }
        let to = to.min(self.items.len() - 1);
        let item = self.items.remove(from);
        self.items.insert(to, item);
        if let Some(e) = self.editing.as_mut() {
            if *e == from {
                *e = to;
            } else if from < *e && *e <= to {
                *e -= 1;
            } else if to <= *e && *e < from {
                *e += 1;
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

    pub fn op(&self) -> Op {
        Op::InteractiveRebase { base: self.base.clone(), todo: self.items.clone(), autostash: self.autostash }
    }
}

pub enum EditorOutcome {
    Open,
    Cancel,
    Start(Action),
}

/// Payload of a todo row being dragged: its item index.
struct DraggedTodo(usize);

/// Item index for `RebaseEditor::move_to` when item `from` is dropped on the
/// upper or lower half of the row showing item `over`. Rows are shown newest
/// (highest index) first.
fn drop_target(n: usize, from: usize, over: usize, upper_half: bool) -> usize {
    let visual_from = n - 1 - from;
    // Insertion point among display rows, before removing the dragged row.
    let insert_at = n - 1 - over + usize::from(!upper_half);
    let visual_to = if insert_at > visual_from { insert_at - 1 } else { insert_at };
    n - 1 - visual_to
}

/// Draws the editor in a window. Items are shown newest at the top, like the history.
pub fn show(editor: &mut RebaseEditor, ctx: &egui::Context) -> EditorOutcome {
    let mut outcome = EditorOutcome::Open;
    theme::modal(ctx, egui::Id::unique("rebase_editor"), 720.0, |ui: &mut Ui| {
        ui.heading("Interactive rebase");
        let base = editor.base.as_deref().map(|b| if b.len() == 40 { &b[..7] } else { b }).unwrap_or("root");
        ui.weak(format!("Rewriting {} commit(s) on top of {base}. Newest commit is at the top.", editor.items.len()));
        ui.separator();
        let n = editor.items.len();
        let mut mv: Option<(usize, bool)> = None;
        let mut drop: Option<usize> = None;
        let mut drop_from = 0;
        // the list scrolls when the editor would not fit the window
        theme::dialog_body(ui, |ui| {
            for idx in (0..n).rev() {
                let item = &mut editor.items[idx];
                let row = ui.horizontal(|ui| {
                    let handle = ui
                        .add(
                            egui::Label::new(RichText::new(egui_phosphor::regular::DOTS_SIX_VERTICAL).weak())
                                .sense(egui::Sense::drag()),
                        )
                        .on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text("Drag to reorder");
                    if handle.drag_started() {
                        handle.dnd_set_drag_payload(DraggedTodo(idx));
                    }
                    // "up" in the list = newer = later in git's order
                    if ui
                        .add_enabled(idx + 1 < n, egui::Button::new(egui_phosphor::regular::CARET_UP).small())
                        .on_hover_text("Move up (later)")
                        .clicked()
                    {
                        mv = Some((idx, false));
                    }
                    if ui
                        .add_enabled(idx > 0, egui::Button::new(egui_phosphor::regular::CARET_DOWN).small())
                        .on_hover_text("Move down (earlier)")
                        .clicked()
                    {
                        mv = Some((idx, true));
                    }
                    egui::ComboBox::from_id_salt(("todo_action", idx))
                        .width(80.0)
                        .selected_text(item.action.as_str())
                        .show_ui(ui, |ui| {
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
                        let label = if item.message.is_some() {
                            concat!("\u{E3B4}", "  message*")
                        } else {
                            concat!("\u{E3B4}", "  message")
                        };
                        if ui.small_button(label).clicked() {
                            if item.message.is_none() {
                                item.message = Some(item.summary.clone());
                            }
                            editor.editing = Some(idx);
                        }
                    }
                });
                let r = &row.response;
                if let Some(p) = r.dnd_hover_payload::<DraggedTodo>()
                    && p.0 != idx
                    && let Some(pos) = ui.ctx().pointer_hover_pos()
                {
                    let upper = pos.y < r.rect.center().y;
                    let y = if upper { r.rect.top() } else { r.rect.bottom() };
                    ui.painter().hline(
                        r.rect.x_range(),
                        y,
                        egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
                    );
                }
                if let Some(p) = r.dnd_release_payload::<DraggedTodo>()
                    && let Some(pos) = ui.ctx().pointer_interact_pos()
                {
                    drop = Some(drop_target(n, p.0, idx, pos.y < r.rect.center().y));
                    drop_from = p.0;
                }
                if editor.editing == Some(idx) {
                    let item = &mut editor.items[idx];
                    let msg = item.message.get_or_insert_with(String::new);
                    ui.add(
                        egui::TextEdit::multiline(msg)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .hint_text("New commit message"),
                    );
                    if item.action == TodoAction::Reword && msg.trim().is_empty() {
                        ui.colored_label(theme::WARNING, "Empty message: the original message is kept.");
                    }
                }
            }
        });
        if let Some((i, up)) = mv {
            editor.move_item(i, up);
        }
        if let Some(to) = drop {
            editor.move_to(drop_from, to);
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
            .map(|i| TodoItem {
                action: TodoAction::Pick,
                commit: format!("{i:040}"),
                summary: format!("c{i}"),
                message: None,
            })
            .collect()
    }

    #[test]
    fn the_editor_fits_in_small_windows() {
        for (size, scale) in [((1280.0, 720.0), 1.15), ((800.0, 480.0), 1.0), ((640.0, 400.0), 1.5)] {
            let mut e = RebaseEditor::new(None, items(60));
            crate::dialogs::tests::assert_fits("rebase", size.into(), scale, &["Cancel"], |ctx| {
                show(&mut e, ctx);
            });
        }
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

    fn order(e: &RebaseEditor) -> Vec<&str> {
        e.items.iter().map(|i| i.summary.as_str()).collect()
    }

    #[test]
    fn move_to_any_position() {
        let mut e = RebaseEditor::new(None, items(4));
        e.move_to(0, 3);
        assert_eq!(order(&e), ["c1", "c2", "c3", "c0"]);
        e.move_to(3, 1);
        assert_eq!(order(&e), ["c1", "c0", "c2", "c3"]);
        e.move_to(2, 2);
        assert_eq!(order(&e), ["c1", "c0", "c2", "c3"]);
        e.move_to(9, 0); // out of range: no-op
        e.move_to(0, 9); // clamped to the end
        assert_eq!(order(&e), ["c0", "c2", "c3", "c1"]);
    }

    #[test]
    fn move_to_keeps_the_edited_item_open() {
        let mut e = RebaseEditor::new(None, items(4));
        e.editing = Some(2); // c2
        e.move_to(2, 0);
        assert_eq!(e.editing, Some(0));
        e.move_to(3, 0); // c3 jumps above c2: c2 shifts down
        assert_eq!(e.items[e.editing.unwrap()].summary, "c2");
        e.move_to(0, 3); // c3 moves below: c2 shifts up
        assert_eq!(e.items[e.editing.unwrap()].summary, "c2");
    }

    #[test]
    fn drop_target_maps_display_rows_to_item_indices() {
        // 4 items shown newest first: rows top..bottom are items 3, 2, 1, 0.
        // Dragging item 0 (bottom row) onto the top half of the top row (item 3) puts it at the top: index 3.
        assert_eq!(drop_target(4, 0, 3, true), 3);
        // ...onto the bottom half of the top row: just below item 3, i.e. index 2.
        assert_eq!(drop_target(4, 0, 3, false), 2);
        // Dragging item 3 (top) onto the bottom half of the bottom row (item 0): index 0.
        assert_eq!(drop_target(4, 3, 0, false), 0);
        // Dropping onto itself, either half: unchanged.
        assert_eq!(drop_target(4, 2, 2, true), 2);
        assert_eq!(drop_target(4, 2, 2, false), 2);
        // Dropping just below the row directly above: unchanged.
        assert_eq!(drop_target(4, 1, 2, false), 1);
        // The full round trip through move_to.
        let mut e = RebaseEditor::new(None, items(4));
        e.move_to(0, drop_target(4, 0, 2, true)); // c0 dropped above c2
        assert_eq!(order(&e), ["c1", "c2", "c0", "c3"]);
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
    }

    #[test]
    fn produces_op() {
        let e = RebaseEditor::new(Some("abc".into()), items(1));
        assert!(matches!(e.op(), Op::InteractiveRebase { base: Some(b), autostash: true, .. } if b == "abc"));
    }
}
