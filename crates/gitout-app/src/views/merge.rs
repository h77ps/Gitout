//! The built-in three-way merge tool: ours | editable result | theirs.

use std::hash::{Hash, Hasher};

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::text::LayoutJob;
use egui::{
    Color32, FontId, Key, KeyboardShortcut, Modifiers, Pos2, Rect, RichText, Sense, TextFormat, Ui, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gitout_core::Op;
use gitout_core::merge::{ChunkKind, Side};

use crate::highlight::{self, Span};
use crate::merge_state::{ChunkState, MergeState, SideState};
use crate::tab::{Action, MergeTool, MergeToolState};
use crate::theme;
use crate::views::sxs::{self, Cell};

const GUTTER: f32 = 56.0;
/// Results with more lines than this are not syntax highlighted (it is redone on every edit).
const MAX_RESULT_HIGHLIGHT: usize = 5_000;

pub fn show(ui: &mut Ui, state: &mut Option<MergeToolState>, actions: &mut Vec<Action>) {
    let Some(st) = state.as_mut() else {
        actions.push(Action::CloseMergeTool);
        return;
    };
    let path = st.path.clone();
    let external = st.external;
    let conflicts = st.conflicts.clone();
    let tool = match &mut st.tool {
        None => {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        }
        Some(Err(e)) => {
            let e = e.clone();
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.colored_label(theme::ERROR, format!("{}  {e}", icon::WARNING));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Back").clicked() || super::mouse_back(ui) {
                        actions.push(Action::CloseMergeTool);
                    }
                    if external && ui.button("Open in external merge tool").clicked() {
                        actions.push(Action::ExternalMergeTool(path.clone()));
                    }
                });
            });
            return;
        }
        Some(Ok(t)) => t,
    };
    shortcuts(ui, tool, &path, actions);
    egui::Panel::top("merge_bar")
        .frame(theme::toolbar_frame(ui))
        .show(ui, |ui| toolbar(ui, tool, &path, &conflicts, external, actions));
    dialogs(ui, tool, &path, actions);
    body(ui, tool, &path);
}

fn now(ui: &Ui) -> f64 {
    ui.input(|i| i.time)
}

fn go(tool: &mut MergeTool, forward: bool, conflicts_only: bool) {
    if let Some(i) = tool.state.step(tool.current, forward, conflicts_only) {
        tool.current = Some(i);
        tool.scroll_to = Some(i);
    }
}

fn save(tool: &mut MergeTool, path: &str, mark_resolved: bool, actions: &mut Vec<Action>) {
    actions.push(Action::Run(Op::SaveMergeResult {
        path: path.to_string(),
        content: tool.state.result.clone(),
        mark_resolved,
    }));
    tool.state.mark_saved();
}

fn resolve(tool: &mut MergeTool, path: &str, actions: &mut Vec<Action>) {
    if tool.state.conflicts_left() > 0 || tool.state.changes_left() > 0 {
        tool.confirm_resolve = true;
    } else {
        save(tool, path, true, actions);
    }
}

fn close(tool: &mut MergeTool, actions: &mut Vec<Action>) {
    if tool.state.unsaved() {
        tool.confirm_close = true;
        tool.switch_to = None;
    } else {
        actions.push(Action::CloseMergeTool);
    }
}

/// Opens conflicted file `path` instead, asking first when the result has unsaved changes.
fn switch_file(tool: &mut MergeTool, path: &str, actions: &mut Vec<Action>) {
    if tool.state.unsaved() {
        tool.confirm_close = true;
        tool.switch_to = Some(path.to_string());
    } else {
        actions.push(Action::MergeTool(path.to_string()));
    }
}

/// The conflicted file after `current` in `conflicts` (wrapping), or the first one when `current`
/// is no longer conflicted; `None` when there is no other.
fn next_file<'a>(current: &str, conflicts: &'a [String]) -> Option<&'a str> {
    let after = conflicts.iter().position(|p| p == current).map_or(0, |i| i + 1);
    (0..conflicts.len()).map(|k| conflicts[(after + k) % conflicts.len()].as_str()).find(|p| *p != current)
}

/// The open file's name, as a menu of the other conflicted files when there are any.
fn file_picker(ui: &mut Ui, tool: &mut MergeTool, path: &str, conflicts: &[String], actions: &mut Vec<Action>) {
    let others = conflicts.iter().filter(|p| *p != path).count();
    if others == 0 {
        ui.add(egui::Label::new(RichText::new(path).family(theme::semibold())).truncate()).on_hover_text(path);
        return;
    }
    let resolved = !conflicts.iter().any(|p| p == path);
    let mut picked = None;
    egui::ComboBox::from_id_salt("merge_file")
        .selected_text(RichText::new(path).family(theme::semibold()))
        .truncate()
        .show_ui(ui, |ui| {
            for p in conflicts {
                if ui.selectable_label(p == path, p.as_str()).clicked() && p != path {
                    picked = Some(p.clone());
                }
            }
        })
        .response
        .on_hover_text(format!("{path}\nPick another conflicted file ({others} more)"));
    if resolved
        && let Some(next) = next_file(path, conflicts)
        && ui
            .add(theme::primary_button(ui, format!("{}  Next: {next}", icon::ARROW_RIGHT)).small())
            .on_hover_text("This file is resolved: open the next conflicted file")
            .clicked()
    {
        picked = Some(next.to_string());
    }
    if let Some(p) = picked {
        switch_file(tool, &p, actions);
    }
}

/// Keys are taken before the result editor sees them, so undo is the merge tool's own.
fn shortcuts(ui: &mut Ui, tool: &mut MergeTool, path: &str, actions: &mut Vec<Action>) {
    let t = now(ui);
    let key = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
    // most specific first: a shortcut without Shift also matches with Shift held
    if key(Modifiers::ALT | Modifiers::SHIFT, Key::F7) {
        go(tool, false, true);
    }
    if key(Modifiers::ALT, Key::F7) {
        go(tool, true, true);
    }
    if key(Modifiers::SHIFT, Key::F7) {
        go(tool, false, false);
    }
    if key(Modifiers::NONE, Key::F7) {
        go(tool, true, false);
    }
    if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y) {
        tool.state.redo();
    }
    if key(Modifiers::COMMAND, Key::Z) {
        tool.state.undo();
    }
    if key(Modifiers::COMMAND, Key::S) {
        save(tool, path, false, actions);
    }
    let _ = t;
}

fn toolbar(
    ui: &mut Ui,
    tool: &mut MergeTool,
    path: &str,
    conflicts: &[String],
    external: bool,
    actions: &mut Vec<Action>,
) {
    let t = now(ui);
    ui.horizontal(|ui| {
        // the save buttons go on the right first, so the rest only gets the space left over
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(theme::primary_button(ui, format!("{}  Save and mark resolved", icon::CHECK))).clicked() {
                resolve(tool, path, actions);
            }
            if ui
                .add(theme::tool_button(icon::FLOPPY_DISK, ""))
                .on_hover_text("Save the result to the file without marking it resolved (Ctrl+S)")
                .clicked()
            {
                save(tool, path, false, actions);
            }
            if external
                && ui
                    .add(theme::tool_button(icon::ARROW_SQUARE_OUT, ""))
                    .on_hover_text("Open in the external merge tool")
                    .clicked()
            {
                actions.push(Action::ExternalMergeTool(path.to_string()));
            }
            ui.separator();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                // labels only when they fit, judged by the width they took last time
                let id = egui::Id::unique("merge_toolbar_full_width");
                let full: Option<f32> = ui.data(|d| d.get_temp(id));
                let compact = full.is_some_and(|w| w > ui.available_width());
                let left = ui.min_rect().left();
                left_tools(ui, tool, path, conflicts, compact, t, actions);
                if !compact {
                    let w = ui.min_rect().right() - left;
                    ui.data_mut(|d| d.insert_temp(id, w));
                }
            });
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn left_tools(
    ui: &mut Ui,
    tool: &mut MergeTool,
    path: &str,
    conflicts: &[String],
    compact: bool,
    t: f64,
    actions: &mut Vec<Action>,
) {
    let label = |text: &'static str| if compact { "" } else { text };
    let back = ui
        .add(theme::tool_button(icon::ARROW_LEFT, label("Back")))
        .on_hover_text("Close the merge tool (or the mouse's back button)");
    if back.clicked() || (super::mouse_back(ui) && !tool.confirm_close) {
        close(tool, actions);
    }
    ui.separator();
    file_picker(ui, tool, path, conflicts, actions);
    let (c, n) = (tool.state.conflicts_left(), tool.state.changes_left());
    if c + n == 0 {
        ui.colored_label(theme::SUCCESS, icon::CHECK_CIRCLE).on_hover_text("All changes handled");
    } else {
        let plural = |k: usize, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
        ui.label(RichText::new(plural(c, "conflict")).color(if c > 0 { theme::ERROR } else { theme::SUCCESS }));
        ui.weak(format!("· {} left", plural(n, "change")));
    }
    ui.separator();
    let nav = |ui: &mut Ui, glyph: &str, tip: &str| ui.add(theme::tool_button(glyph, "")).on_hover_text(tip).clicked();
    if nav(ui, icon::ARROW_UP, "Previous change (Shift+F7)") {
        go(tool, false, false);
    }
    if nav(ui, icon::ARROW_DOWN, "Next change (F7)") {
        go(tool, true, false);
    }
    if nav(ui, icon::CARET_DOUBLE_UP, "Previous conflict (Alt+Shift+F7)") {
        go(tool, false, true);
    }
    if nav(ui, icon::CARET_DOUBLE_DOWN, "Next conflict (Alt+F7)") {
        go(tool, true, true);
    }
    ui.separator();
    if ui
        .add_enabled(n > 0, theme::tool_button(icon::MAGIC_WAND, label("Apply non-conflicting")))
        .on_hover_text("Apply every change that does not conflict")
        .clicked()
    {
        tool.state.apply_non_conflicting(t);
    }
    let take = if compact { icon::CROWN_SIMPLE.to_string() } else { format!("{}  Take all", icon::CROWN_SIMPLE) };
    ui.menu_button(take, |ui| {
        if ui.button(format!("Everything from {} (left)", tool.data.ours_label)).clicked() {
            tool.state.take_all(Side::Ours, t);
            ui.close();
        }
        if ui.button(format!("Everything from {} (right)", tool.data.theirs_label)).clicked() {
            tool.state.take_all(Side::Theirs, t);
            ui.close();
        }
        ui.separator();
        if ui.button("Reset to the common base").clicked() {
            tool.state.reset(t);
            ui.close();
        }
    })
    .response
    .on_hover_text("Make one side win everywhere, or start over");
    if ui
        .add_enabled(tool.state.can_undo(), theme::tool_button(icon::ARROW_U_UP_LEFT, ""))
        .on_hover_text("Undo (Ctrl+Z)")
        .clicked()
    {
        tool.state.undo();
    }
    if ui
        .add_enabled(tool.state.can_redo(), theme::tool_button(icon::ARROW_U_UP_RIGHT, ""))
        .on_hover_text("Redo (Ctrl+Shift+Z)")
        .clicked()
    {
        tool.state.redo();
    }
}

fn dialogs(ui: &mut Ui, tool: &mut MergeTool, path: &str, actions: &mut Vec<Action>) {
    if tool.confirm_close {
        let modal = theme::modal(ui.ctx(), egui::Id::unique("merge_confirm_close"), 400.0, |ui| {
            ui.heading("Discard the merge result?");
            ui.label("The result has changes that were not saved.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let label = match &tool.switch_to {
                    Some(p) => format!("Discard and open {p}"),
                    None => "Discard and close".into(),
                };
                if ui.button(label).clicked() {
                    actions.push(match tool.switch_to.take() {
                        Some(p) => Action::MergeTool(p),
                        None => Action::CloseMergeTool,
                    });
                    tool.confirm_close = false;
                }
                if ui.button("Keep editing").clicked() {
                    tool.confirm_close = false;
                    tool.switch_to = None;
                }
            });
        });
        if modal.should_close() {
            tool.confirm_close = false;
            tool.switch_to = None;
        }
    }
    if tool.confirm_resolve {
        let (c, n) = (tool.state.conflicts_left(), tool.state.changes_left());
        let modal = theme::modal(ui.ctx(), egui::Id::unique("merge_confirm_resolve"), 400.0, |ui| {
            ui.heading("Mark resolved anyway?");
            ui.label(format!(
                "{c} conflict(s) and {n} change(s) have not been applied or ignored. The result is saved as it is \
                 now."
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save and mark resolved").clicked() {
                    save(tool, path, true, actions);
                    tool.confirm_resolve = false;
                }
                if ui.button("Keep editing").clicked() {
                    tool.confirm_resolve = false;
                }
            });
        });
        if modal.should_close() {
            tool.confirm_resolve = false;
        }
    }
}

struct Palette {
    conflict: Color32,
    change: Color32,
    applied: Color32,
    ignored: Color32,
    edited: Color32,
}

fn palette(dark: bool) -> Palette {
    let a = if dark { 0.22 } else { 0.16 };
    Palette {
        conflict: theme::ERROR.gamma_multiply(a),
        change: Color32::from_rgb(0x4C, 0x9A, 0xFF).gamma_multiply(a),
        applied: theme::SUCCESS.gamma_multiply(a * 0.6),
        ignored: Color32::from_gray(128).gamma_multiply(a * 0.5),
        edited: theme::WARNING.gamma_multiply(a * 0.8),
    }
}

/// Colour of a side's lines in a chunk, or `None` when that side did not change them.
fn side_color(p: &Palette, c: &ChunkState, side: Side) -> Option<Color32> {
    match c.side(side) {
        SideState::Unchanged => None,
        SideState::Pending if c.kind() == ChunkKind::Conflict => Some(p.conflict),
        SideState::Pending => Some(p.change),
        SideState::Applied => Some(p.applied),
        SideState::Ignored => Some(p.ignored),
    }
}

/// Colour of a chunk in the result.
fn result_color(p: &Palette, c: &ChunkState) -> Option<Color32> {
    if !c.is_change() {
        return c.edited.then_some(p.edited);
    }
    if c.edited {
        return Some(p.edited);
    }
    if !c.resolved() {
        return Some(if c.kind() == ChunkKind::Conflict { p.conflict } else { p.change });
    }
    let applied = c.ours == SideState::Applied || c.theirs == SideState::Applied;
    Some(if applied { p.applied } else { p.ignored })
}

/// A result line position mapped to the same place in one side, through the chunk containing it.
fn map_to_side(chunks: &[ChunkState], line: f32, side: Side) -> f32 {
    for c in chunks {
        let (r, s) = (&c.result, c.chunk.range(side));
        if line < r.end as f32 || c.result.end == chunks.last().map(|l| l.result.end).unwrap_or(0) {
            let frac = if r.is_empty() { 0.0 } else { ((line - r.start as f32) / r.len() as f32).clamp(0.0, 1.0) };
            return s.start as f32 + frac * s.len() as f32;
        }
    }
    0.0
}

fn body(ui: &mut Ui, tool: &mut MergeTool, path: &str) {
    let dark = ui.visuals().dark_mode;
    let p = palette(dark);
    let font = FontId::monospace(12.5);
    let row_h = ui.fonts_mut(|f| f.row_height(&font));
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    let text_color = ui.visuals().text_color();
    let t = now(ui);

    // column geometry
    let full = ui.available_rect_before_wrap();
    let col_w = ((full.width() - 2.0 * GUTTER) / 3.0).max(80.0);
    let header_h = 24.0;
    let x = [full.left(), full.left() + col_w + GUTTER, full.left() + 2.0 * (col_w + GUTTER)];
    let header = |i: usize| Rect::from_min_size(pos2(x[i], full.top()), vec2(col_w, header_h));
    let col = |i: usize| Rect::from_min_max(pos2(x[i], full.top() + header_h), pos2(x[i] + col_w, full.bottom()));
    let labels = [
        format!("{}  (ours)", tool.data.ours_label),
        "Result".to_string(),
        format!("{}  (theirs)", tool.data.theirs_label),
    ];
    for (i, l) in labels.iter().enumerate() {
        ui.put(
            header(i).shrink2(vec2(6.0, 0.0)),
            egui::Label::new(RichText::new(l).family(theme::semibold())).truncate(),
        );
    }
    let line_digits = |n: usize| n.max(1).to_string().len().max(3) as f32;

    // --- result column: an always-editable text box in a scroll area ---
    let result_rect = col(1);
    let mut child =
        ui.new_child(egui::UiBuilder::new().max_rect(result_rect).layout(egui::Layout::top_down(egui::Align::Min)));
    child.set_clip_rect(result_rect.intersect(ui.clip_rect()));
    let mut area = egui::ScrollArea::both().id_salt(("merge_result", path)).auto_shrink([false, false]);
    if let Some(i) = tool.scroll_to.take() {
        let line = tool.state.chunks.get(i).map(|c| c.result.start).unwrap_or(0);
        area = area.vertical_scroll_offset((line.saturating_sub(3)) as f32 * row_h);
    } else if let Some(o) = tool.set_offset.take() {
        area = area.scroll_offset(o);
    }
    let lines_now = tool.state.result.split_inclusive('\n').count();
    let num_w = char_w * line_digits(lines_now) + 10.0;
    let mut text = tool.state.result.clone();
    let mut output = None;
    let bg_index = child.painter().add(egui::Shape::Noop);
    let scroll = {
        let highlight_cache = &mut tool.result_highlight;
        area.show(&mut child, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (num_rect, _) =
                    ui.allocate_exact_size(vec2(num_w, row_h * lines_now.max(1) as f32), Sense::hover());
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
                    let job = result_job(buf.as_str(), path, dark, &font, text_color, highlight_cache);
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let out = egui::TextEdit::multiline(&mut text)
                    .font(font.clone())
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .desired_width(col_w - num_w)
                    .lock_focus(true)
                    .layouter(&mut layouter)
                    .show(ui);
                output = Some((out.galley_pos, out.response.changed(), num_rect));
            });
        })
    };
    let (galley_pos, changed, num_rect) = output.expect("result drawn");
    if changed {
        tool.state.edited(text, t);
    }
    tool.offset = scroll.state.clamped_offset();
    let result_y = |line: usize| galley_pos.y + line as f32 * row_h;

    // result backgrounds and line numbers
    let mut shapes = Vec::new();
    for (i, c) in tool.state.chunks.iter().enumerate() {
        let (y0, y1) = (result_y(c.result.start), result_y(c.result.end));
        if y1 < result_rect.top() - row_h || y0 > result_rect.bottom() + row_h {
            continue;
        }
        if let Some(color) = result_color(&p, c) {
            shapes.push(band(result_rect, y0, y1, color));
        }
        if tool.current == Some(i) {
            let r = Rect::from_min_max(
                pos2(result_rect.left() + 1.0, y0),
                pos2(result_rect.right() - 1.0, y1.max(y0 + 2.0)),
            );
            shapes.push(egui::Shape::rect_stroke(r, 2.0, (1.5, theme::palette(dark).accent), egui::StrokeKind::Inside));
        }
    }
    child.painter().set(bg_index, egui::Shape::Vec(shapes));
    let first_line = ((result_rect.top() - galley_pos.y) / row_h).floor().max(0.0) as usize;
    for line in first_line..(first_line + (result_rect.height() / row_h) as usize + 2).min(lines_now) {
        child.painter().text(
            pos2(num_rect.left() + num_w - 8.0, result_y(line) + row_h / 2.0),
            egui::Align2::RIGHT_CENTER,
            (line + 1).to_string(),
            font.clone(),
            theme::diff_colors(dark).lineno,
        );
    }

    // --- side columns, scrolled to match the result ---
    let top_line = (result_rect.top() - galley_pos.y) / row_h;
    let sides = [
        (Side::Ours, col(0), &tool.data.ours_lines, tool.data.ours_highlight.as_deref()),
        (Side::Theirs, col(2), &tool.data.theirs_lines, tool.data.theirs_highlight.as_deref()),
    ];
    let mut wheel = None;
    for (side, rect, lines, hl) in sides {
        let side_top = map_to_side(&tool.state.chunks, top_line, side);
        let side_y = |line: usize| rect.top() + (line as f32 - side_top) * row_h;
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let side_num_w = char_w * line_digits(lines.len()) + 10.0;
        for c in &tool.state.chunks {
            let r = c.chunk.range(side);
            if let Some(color) = side_color(&p, c, side) {
                painter.add(band(rect, side_y(r.start), side_y(r.end), color));
            }
        }
        let first = side_top.floor().max(0.0) as usize;
        let visible = (rect.height() / row_h) as usize + 2;
        for (line, text) in lines.iter().enumerate().skip(first).take(visible) {
            let y = side_y(line);
            painter.text(
                pos2(rect.left() + side_num_w - 8.0, y + row_h / 2.0),
                egui::Align2::RIGHT_CENTER,
                (line + 1).to_string(),
                font.clone(),
                theme::diff_colors(dark).lineno,
            );
            let cell = Cell { lineno: None, text, spans: hl.and_then(|h| h.get(line)).map(Vec::as_slice), words: &[] };
            let galley = ui.fonts_mut(|f| f.layout_job(sxs::cell_job(&cell, &font, text_color, Color32::TRANSPARENT)));
            let text_clip = Rect::from_min_max(pos2(rect.left() + side_num_w, rect.top()), rect.max);
            painter.with_clip_rect(text_clip.intersect(ui.clip_rect())).galley(
                pos2(text_clip.left() - tool.offset.x, y),
                galley,
                text_color,
            );
        }
        if ui.rect_contains_pointer(rect) {
            let d = ui.input(|i| i.smooth_scroll_delta);
            if d != egui::Vec2::ZERO {
                wheel = Some(tool.offset - d);
            }
        }

        // gutter: connectors and buttons
        let (gutter, side_edge, result_edge) = match side {
            Side::Ours => (
                Rect::from_min_max(pos2(rect.right(), rect.top()), pos2(result_rect.left(), rect.bottom())),
                rect.right(),
                result_rect.left(),
            ),
            Side::Theirs => (
                Rect::from_min_max(pos2(result_rect.right(), rect.top()), pos2(rect.left(), rect.bottom())),
                rect.left(),
                result_rect.right(),
            ),
        };
        let gp = ui.painter().with_clip_rect(gutter.intersect(ui.clip_rect()));
        for (i, c) in tool.state.chunks.iter().enumerate() {
            let Some(color) = side_color(&p, c, side) else { continue };
            let r = c.chunk.range(side);
            let (a0, a1) = (side_y(r.start), side_y(r.end).max(side_y(r.start) + 2.0));
            let (b0, b1) = (result_y(c.result.start), result_y(c.result.end).max(result_y(c.result.start) + 2.0));
            if a1.max(b1) < gutter.top() || a0.min(b0) > gutter.bottom() {
                continue;
            }
            gp.add(connector(side_edge, a0, a1, result_edge, b0, b1, color.gamma_multiply(1.6)));
            if c.side(side) == SideState::Pending && a0 >= gutter.top() - 4.0 && a0 < gutter.bottom() - row_h {
                let size = vec2(22.0, 20.0);
                let (apply_x, ignore_x) = match side {
                    Side::Ours => (gutter.left() + 2.0, gutter.left() + 26.0),
                    Side::Theirs => (gutter.right() - 24.0, gutter.right() - 48.0),
                };
                let y = a0.max(gutter.top());
                let arrow = if side == Side::Ours { icon::CARET_DOUBLE_RIGHT } else { icon::CARET_DOUBLE_LEFT };
                let what = if side == Side::Ours { &tool.data.ours_label } else { &tool.data.theirs_label };
                if ui
                    .put(Rect::from_min_size(pos2(apply_x, y), size), egui::Button::new(arrow).small())
                    .on_hover_text(format!("Apply the change from {what}"))
                    .clicked()
                {
                    tool.current = Some(i);
                    pending_action(&mut tool.state, i, side, true, t);
                    return;
                }
                if ui
                    .put(Rect::from_min_size(pos2(ignore_x, y), size), egui::Button::new(icon::X).small())
                    .on_hover_text(format!("Ignore the change from {what}"))
                    .clicked()
                {
                    tool.current = Some(i);
                    pending_action(&mut tool.state, i, side, false, t);
                    return;
                }
            }
        }
    }
    if let Some(o) = wheel {
        tool.set_offset = Some(o.max(egui::Vec2::ZERO));
        ui.ctx().request_repaint();
    }
}

fn pending_action(state: &mut MergeState, i: usize, side: Side, apply: bool, t: f64) {
    if apply {
        state.apply(i, side, t);
    } else {
        state.ignore(i, side, t);
    }
}

/// A full-width band between two y positions; a thin line when they are equal.
fn band(rect: Rect, y0: f32, y1: f32, color: Color32) -> egui::Shape {
    let y1 = if y1 - y0 < 2.0 { y0 + 2.0 } else { y1 };
    egui::Shape::rect_filled(Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)), 0.0, color)
}

/// A curved band from `[a0, a1]` at `ax` to `[b0, b1]` at `bx`, as a triangle strip.
fn connector(ax: f32, a0: f32, a1: f32, bx: f32, b0: f32, b1: f32, color: Color32) -> egui::Shape {
    const STEPS: usize = 12;
    let mut mesh = Mesh::default();
    for s in 0..=STEPS {
        let t = s as f32 / STEPS as f32;
        let e = t * t * (3.0 - 2.0 * t); // smoothstep
        let x = ax + (bx - ax) * t;
        let top = a0 + (b0 - a0) * e;
        let bottom = a1 + (b1 - a1) * e;
        for y in [top, bottom] {
            mesh.vertices.push(Vertex { pos: Pos2::new(x, y), uv: WHITE_UV, color });
        }
        if s > 0 {
            let k = (s as u32) * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    egui::Shape::mesh(mesh)
}

/// The result text with syntax colours, re-highlighted only when the text changes.
fn result_job(
    text: &str,
    path: &str,
    dark: bool,
    font: &FontId,
    default: Color32,
    cache: &mut Option<(u64, Option<Vec<Vec<Span>>>)>,
) -> LayoutJob {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    dark.hash(&mut h);
    let key = h.finish();
    if cache.as_ref().is_none_or(|(k, _)| *k != key) {
        let lines: Vec<String> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
        let hl =
            if lines.len() <= MAX_RESULT_HIGHLIGHT { highlight::highlight_lines(path, &lines, dark) } else { None };
        *cache = Some((key, hl));
    }
    let spans = cache.as_ref().and_then(|(_, h)| h.as_ref());
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            job.append("\n", 0.0, TextFormat::simple(font.clone(), default));
        }
        let body = line.strip_suffix('\r').unwrap_or(line);
        match spans.and_then(|s| s.get(i)).filter(|s| s.iter().map(|x| x.text.len()).sum::<usize>() == body.len()) {
            Some(spans) => {
                for s in spans {
                    let c = Color32::from_rgb(s.color[0], s.color[1], s.color[2]);
                    job.append(&s.text, 0.0, TextFormat::simple(font.clone(), c));
                }
            }
            None => job.append(body, 0.0, TextFormat::simple(font.clone(), default)),
        }
        if body.len() < line.len() {
            job.append("\r", 0.0, TextFormat::simple(font.clone(), default));
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitout_core::merge::Merge3;

    use crate::tab::View;
    use crate::worker::MergeToolData;

    fn loaded() -> Option<MergeToolState> {
        let base = "1\n2\n3\n4\n5\n";
        let (ours, theirs) = ("1\nA\n3\n4\nX\n", "1\nB\n3\n4\n5\n");
        let lines = |t: &str| t.lines().map(String::from).collect::<Vec<_>>();
        let mut st = MergeToolState::new("f.txt".into(), View::Changes);
        st.accept(Ok(Box::new(MergeToolData {
            merge: Merge3::new(base, ours, theirs),
            ours_label: "main".into(),
            theirs_label: "feature".into(),
            ours_lines: lines(ours),
            theirs_lines: lines(theirs),
            ours_highlight: None,
            theirs_highlight: None,
        })));
        Some(st)
    }

    fn frame(ctx: &egui::Context, state: &mut Option<MergeToolState>, events: Vec<egui::Event>) -> Vec<Action> {
        let mut actions = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| show(ui, state, &mut actions));
        out.textures_delta.clear();
        actions
    }

    fn key(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    fn tool(state: &mut Option<MergeToolState>) -> &mut MergeTool {
        match state.as_mut().unwrap().tool.as_mut().unwrap() {
            Ok(t) => t,
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn switching_files_asks_first_when_the_result_is_unsaved() {
        let ctx = egui::Context::default();
        let mut st = loaded();
        st.as_mut().unwrap().conflicts = vec!["f.txt".into(), "g.txt".into()];
        frame(&ctx, &mut st, vec![]);
        // nothing edited: straight to the other file
        let mut actions = Vec::new();
        switch_file(tool(&mut st), "g.txt", &mut actions);
        assert!(matches!(actions.as_slice(), [Action::MergeTool(p)] if p == "g.txt"));
        // edited: ask, and only "Discard and open" goes there
        tool(&mut st).state.take_all(Side::Ours, 1.0);
        let mut actions = Vec::new();
        switch_file(tool(&mut st), "g.txt", &mut actions);
        assert!(actions.is_empty());
        let t = tool(&mut st);
        assert!(t.confirm_close);
        assert_eq!(t.switch_to.as_deref(), Some("g.txt"));
        assert!(frame(&ctx, &mut st, vec![]).is_empty(), "the question is shown, nothing done yet");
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
    fn the_mouse_back_button_closes_the_merge_tool_asking_first_when_unsaved() {
        let ctx = egui::Context::default();
        let mut st = loaded();
        frame(&ctx, &mut st, vec![]);
        let actions = frame(&ctx, &mut st, mouse_back());
        assert!(matches!(actions.as_slice(), [Action::CloseMergeTool]), "{actions:?}");
        let mut st = loaded();
        frame(&ctx, &mut st, vec![]);
        tool(&mut st).state.take_all(Side::Ours, 1.0);
        assert!(frame(&ctx, &mut st, mouse_back()).is_empty(), "unsaved: it asks first");
        assert!(tool(&mut st).confirm_close);
        let mut failed = Some(MergeToolState {
            tool: Some(Err("deleted".into())),
            ..MergeToolState::new("f".into(), View::Changes)
        });
        let actions = frame(&ctx, &mut failed, mouse_back());
        assert!(matches!(actions.as_slice(), [Action::CloseMergeTool]), "{actions:?}");
    }

    #[test]
    fn next_file_is_the_first_other_conflict() {
        let files = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(next_file("a", &files(&["a", "b", "c"])), Some("b"));
        assert_eq!(next_file("c", &files(&["a", "b", "c"])), Some("a"), "wraps around");
        assert_eq!(next_file("a", &files(&["b"])), Some("b"), "the open file is already resolved");
        assert_eq!(next_file("a", &files(&["a"])), None);
        assert_eq!(next_file("a", &[]), None);
    }

    #[test]
    fn renders_loading_error_and_loaded_states() {
        let ctx = egui::Context::default();
        let mut loading = Some(MergeToolState::new("f".into(), View::Changes));
        assert!(frame(&ctx, &mut loading, vec![]).is_empty());
        let mut failed = Some(MergeToolState {
            tool: Some(Err("deleted".into())),
            ..MergeToolState::new("f".into(), View::Changes)
        });
        assert!(frame(&ctx, &mut failed, vec![]).is_empty());
        let mut st = loaded();
        for _ in 0..3 {
            assert!(frame(&ctx, &mut st, vec![]).is_empty());
        }
        assert!(matches!(frame(&ctx, &mut None, vec![]).as_slice(), [Action::CloseMergeTool]));
    }

    #[test]
    fn keys_navigate_undo_and_save() {
        let ctx = egui::Context::default();
        let mut st = loaded();
        frame(&ctx, &mut st, vec![]);
        // opens on the conflict (chunk 1); F7 goes to the ours-only change after it
        assert_eq!(tool(&mut st).current, Some(1));
        frame(&ctx, &mut st, vec![key(Key::F7, Modifiers::NONE)]);
        assert_eq!(tool(&mut st).current, Some(3));
        frame(&ctx, &mut st, vec![key(Key::F7, Modifiers::ALT | Modifiers::SHIFT)]);
        assert_eq!(tool(&mut st).current, Some(1), "back to the previous conflict");

        tool(&mut st).state.apply(3, Side::Ours, 0.0);
        assert!(tool(&mut st).state.result.ends_with("X\n"));
        frame(&ctx, &mut st, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert!(tool(&mut st).state.result.ends_with("5\n"), "Ctrl+Z undoes the merge action");

        let actions = frame(&ctx, &mut st, vec![key(Key::S, Modifiers::COMMAND)]);
        assert!(matches!(actions.as_slice(), [Action::Run(Op::SaveMergeResult { mark_resolved: false, .. })]));
    }

    #[test]
    fn result_job_keeps_the_text_exactly() {
        let mut cache = None;
        let font = FontId::monospace(12.0);
        for text in ["fn a() {}\r\nlet x = 1;\r\n", "a\nb", "", "\n\n", "x\t= 1;\n"] {
            let job = result_job(text, "a.rs", true, &font, Color32::WHITE, &mut cache);
            assert_eq!(job.text, text, "the editor's cursor positions depend on this");
        }
    }

    #[test]
    fn result_lines_map_into_each_side() {
        // a conflict where ours has 1 line and theirs 3
        let m = Merge3::new("a\nb\nc\n", "a\nX\nc\n", "a\nY1\nY2\nY3\nc\n");
        let s = MergeState::new(m);
        let chunks = &s.chunks;
        assert_eq!(map_to_side(chunks, 0.0, Side::Theirs), 0.0);
        // the conflict line in the result (line 1) maps to the start of theirs' three lines
        assert_eq!(map_to_side(chunks, 1.0, Side::Theirs), 1.0);
        assert_eq!(map_to_side(chunks, 1.5, Side::Theirs), 2.5);
        // after the conflict, lines are offset by the extra lines in theirs
        assert_eq!(map_to_side(chunks, 2.0, Side::Theirs), 4.0);
        assert_eq!(map_to_side(chunks, 2.0, Side::Ours), 2.0);
    }
}
