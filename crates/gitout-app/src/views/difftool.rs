//! The built-in side-by-side diff tool: two whole files, aligned.

use egui::{Key, Modifiers, RichText, Ui};
use egui_phosphor::regular as icon;

use crate::tab::{Action, DiffToolState};
use crate::theme;
use crate::views::sxs::{self, Cell, RowView};

pub fn show(ui: &mut Ui, state: &mut Option<DiffToolState>, actions: &mut Vec<Action>) {
    let Some(st) = state.as_mut() else {
        actions.push(Action::CloseDiffTool);
        return;
    };
    // Shift first: a key without Shift also matches with Shift held
    let prev = ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F7));
    let next = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F7));
    if next {
        st.step(true);
    }
    if prev {
        st.step(false);
    }

    egui::Panel::top("difftool_bar").frame(theme::toolbar_frame(ui)).show(ui, |ui| toolbar(ui, st, actions));

    match &st.data {
        None => {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        }
        Some(Err(e)) => {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.colored_label(theme::ERROR, format!("{}  {e}", icon::WARNING));
                ui.add_space(8.0);
                if st.external && ui.button("Open in external diff tool").clicked() {
                    actions.push(Action::ExternalDiffTool { target: st.target.clone(), path: st.path.clone() });
                }
            });
            return;
        }
        Some(Ok(_)) => {}
    };
    let DiffToolState { data, current, scroll_to, top_row, h_offset, path, ignore_whitespace, wrap, .. } = st;
    let Some(Ok(d)) = data else { return };

    // column headers
    ui.columns(2, |cols| {
        let side = |ui: &mut Ui, label: &str, exists: bool| {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(label).family(theme::semibold()));
                if !exists {
                    ui.weak("(file does not exist)");
                }
            });
        };
        side(&mut cols[0], &d.old_label, d.old_exists);
        side(&mut cols[1], &d.new_label, d.new_exists);
    });
    ui.separator();
    if d.rows.changes.is_empty() {
        ui.weak(if *ignore_whitespace {
            "No changes (ignoring whitespace)."
        } else {
            "The two versions are identical."
        });
    }

    let current = current.and_then(|c| d.rows.changes.get(c)).cloned();
    let max_lineno = d.old_lines.len().max(d.new_lines.len()) as u32;
    let scroll_to = scroll_to.take();
    *top_row = sxs::show(
        ui,
        ("difftool", &*path),
        d.rows.rows.len(),
        max_lineno,
        d.max_chars,
        scroll_to,
        *wrap,
        h_offset,
        |i| {
            let r = &d.rows.rows[i];
            RowView::Line {
                kind: r.kind,
                old: r.old.map(|o| cell(&d.old_lines, d.old_highlight.as_deref(), o, &r.old_words)),
                new: r.new.map(|n| cell(&d.new_lines, d.new_highlight.as_deref(), n, &r.new_words)),
                current: current.as_ref().is_some_and(|c| c.contains(&i)),
            }
        },
        |_, _, _| {},
    );
}

fn cell<'a>(
    lines: &'a [String],
    highlight: Option<&'a [Vec<crate::highlight::Span>]>,
    i: usize,
    words: &'a [std::ops::Range<usize>],
) -> Cell<'a> {
    Cell {
        lineno: Some(i as u32 + 1),
        text: lines[i].as_str(),
        spans: highlight.and_then(|h| h.get(i)).map(Vec::as_slice),
        words,
    }
}

fn toolbar(ui: &mut Ui, st: &mut DiffToolState, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let back = ui
            .add(theme::tool_button(icon::ARROW_LEFT, "Back"))
            .on_hover_text("Close the diff tool (or the mouse's back button)");
        if back.clicked() || super::mouse_back(ui) {
            actions.push(Action::CloseDiffTool);
        }
        ui.separator();
        ui.label(RichText::new(&st.path).family(theme::semibold()));
        let changes = match &st.data {
            Some(Ok(d)) => d.rows.changes.len(),
            _ => 0,
        };
        ui.separator();
        let at = match st.current {
            Some(c) if changes > 0 => format!("Change {} of {changes}", c + 1),
            _ if changes == 1 => "1 change".to_string(),
            _ => format!("{changes} changes"),
        };
        ui.weak(at);
        if ui
            .add_enabled(changes > 0, theme::tool_button(icon::ARROW_UP, ""))
            .on_hover_text("Previous change (Shift+F7)")
            .clicked()
        {
            st.step(false);
        }
        if ui
            .add_enabled(changes > 0, theme::tool_button(icon::ARROW_DOWN, ""))
            .on_hover_text("Next change (F7)")
            .clicked()
        {
            st.step(true);
        }
        ui.separator();
        if ui.checkbox(&mut st.ignore_whitespace, "Ignore whitespace").changed() {
            st.current = None;
            actions.push(Action::ReloadDiffTool);
        }
        ui.checkbox(&mut st.wrap, "Wrap lines");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if st.external
                && ui
                    .add(theme::tool_button(icon::ARROW_SQUARE_OUT, "External tool"))
                    .on_hover_text(
                        "Open this file in the external diff tool set in Settings (Editor and tools) or git config",
                    )
                    .clicked()
            {
                actions.push(Action::ExternalDiffTool { target: st.target.clone(), path: st.path.clone() });
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::View;
    use crate::worker::FileToolData;
    use egui::{Pos2, Rect, vec2};
    use gitout_core::model::{DiffTarget, FileVersions};

    fn frame(ctx: &egui::Context, st: &mut Option<DiffToolState>, events: Vec<egui::Event>) -> Vec<Action> {
        let mut actions = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| show(ui, st, &mut actions));
        out.textures_delta.clear();
        actions
    }

    fn f7(modifiers: Modifiers) -> egui::Event {
        egui::Event::Key { key: Key::F7, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    /// The mouse's back button (the side button under the thumb), pressed and released.
    fn mouse_back() -> Vec<egui::Event> {
        [true, false]
            .map(|pressed| egui::Event::PointerButton {
                pos: Pos2::new(500.0, 300.0),
                button: egui::PointerButton::Extra1,
                pressed,
                modifiers: Modifiers::NONE,
            })
            .to_vec()
    }

    #[test]
    fn the_mouse_back_button_closes_the_diff_tool() {
        let ctx = egui::Context::default();
        let mut st = Some(DiffToolState::new(DiffTarget::Unstaged, "f.txt".into(), View::History));
        assert!(frame(&ctx, &mut st, vec![]).is_empty());
        let actions = frame(&ctx, &mut st, mouse_back());
        assert!(matches!(actions.as_slice(), [Action::CloseDiffTool]), "{actions:?}");
    }

    #[test]
    fn f7_and_shift_f7_step_through_changes() {
        let ctx = egui::Context::default();
        let mut st = DiffToolState::new(DiffTarget::Unstaged, "f.txt".into(), View::Changes);
        assert!(
            frame(&ctx, &mut Some(DiffToolState::new(DiffTarget::Unstaged, "f".into(), View::Changes)), vec![])
                .is_empty()
        );
        let v = FileVersions {
            path: "f.txt".into(),
            old: Some("a\nb\nc\nd\n".into()),
            new: Some("A\nb\nC\nd\n".into()),
            old_label: "old".into(),
            new_label: "new".into(),
        };
        st.accept(Ok(Box::new(FileToolData::build(v, false, &Default::default()))));
        let mut st = Some(st);
        frame(&ctx, &mut st, vec![]);
        assert_eq!(st.as_ref().unwrap().current, Some(0));
        frame(&ctx, &mut st, vec![f7(Modifiers::NONE)]);
        assert_eq!(st.as_ref().unwrap().current, Some(1));
        frame(&ctx, &mut st, vec![f7(Modifiers::SHIFT)]);
        assert_eq!(st.as_ref().unwrap().current, Some(0), "Shift+F7 goes back");
        let mut err = Some(DiffToolState::new(DiffTarget::Unstaged, "f".into(), View::Changes));
        err.as_mut().unwrap().accept(Err("binary".into()));
        assert!(frame(&ctx, &mut err, vec![]).is_empty());
    }
}
