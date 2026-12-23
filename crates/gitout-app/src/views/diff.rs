//! Unified diff viewer with hunk/line staging controls.

use std::collections::BTreeSet;

use egui::{Color32, FontId, RichText, Sense, Ui, vec2};
use gitout_core::model::{FileDiff, LineKind};
use gitout_core::patch::{self, PatchMode};

use crate::dialogs::Dialog;
use crate::settings::Settings;
use crate::tab::Action;
use crate::theme;
use crate::views::sxs::{self, Cell, RowView, SplitRow};
use crate::views::text_select::{self, Selection};
use crate::worker::DiffData;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRow {
    Hunk(usize),
    Line(usize, usize),
}

/// Flattens a diff into rows for virtualised rendering.
pub fn diff_rows(diff: &FileDiff) -> Vec<DiffRow> {
    let mut rows = Vec::new();
    for (h, hunk) in diff.hunks.iter().enumerate() {
        rows.push(DiffRow::Hunk(h));
        rows.extend((0..hunk.lines.len()).map(|l| DiffRow::Line(h, l)));
    }
    rows
}

/// What staging controls to offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffMode {
    ReadOnly,
    Unstaged,
    Staged,
}

fn confirm_discard(op: gitout_core::Op, what: &str) -> Action {
    Action::Dialog(Dialog::Confirm {
        title: "Discard changes".into(),
        message: format!("Discard {what}? This cannot be undone."),
        op,
        danger: true,
    })
}

/// Draws a diff. `selection` holds selected `(hunk, line)` pairs for staging.
pub fn show(
    ui: &mut Ui,
    data: &DiffData,
    mode: DiffMode,
    selection: &mut BTreeSet<(usize, usize)>,
    settings: &mut Settings,
    actions: &mut Vec<Action>,
) {
    let dark = settings.dark;
    let diff = &data.diff;
    let colors = theme::diff_colors(dark);
    let partial = mode != DiffMode::ReadOnly && patch::supports_partial(diff);

    // Header
    ui.horizontal(|ui| {
        let title = match &diff.old_path {
            Some(old) => format!("{old} → {}", diff.path),
            None => diff.path.clone(),
        };
        theme::kind_badge(ui, diff.kind);
        ui.label(RichText::new(title).strong());
        let (a, r) = diff.added_removed();
        ui.label(RichText::new(format!("+{a}")).color(colors.added_fg));
        ui.label(RichText::new(format!("-{r}")).color(colors.removed_fg));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            layout_toggle(ui, &mut settings.diff_side_by_side, selection);
            wrap_toggle(ui, &mut settings.diff_wrap);
            ui.separator();
            let path = vec![diff.path.clone()];
            match mode {
                DiffMode::Unstaged => {
                    if ui.button("Discard file").clicked() {
                        actions.push(confirm_discard(gitout_core::Op::Discard { paths: path.clone() }, &diff.path));
                    }
                    if ui.button("Stage file").clicked() {
                        actions.push(Action::Run(gitout_core::Op::Stage { paths: path }));
                    }
                }
                DiffMode::Staged => {
                    if ui.button("Unstage file").clicked() {
                        actions.push(Action::Run(gitout_core::Op::Unstage { paths: path }));
                    }
                }
                DiffMode::ReadOnly => {}
            }
        });
    });

    let split = settings.diff_side_by_side;
    if partial && !split && !selection.is_empty() {
        ui.horizontal(|ui| {
            ui.label(format!("{} line(s) selected", selection.len()));
            match mode {
                DiffMode::Unstaged => {
                    if ui.button("Stage selected lines").clicked()
                        && let Some(op) = patch::selection_op(diff, selection, PatchMode::Stage)
                    {
                        actions.push(Action::Run(op));
                    }
                    if ui.button("Discard selected lines").clicked()
                        && let Some(op) = patch::selection_op(diff, selection, PatchMode::Discard)
                    {
                        actions.push(confirm_discard(op, "the selected lines"));
                    }
                }
                DiffMode::Staged => {
                    if ui.button("Unstage selected lines").clicked()
                        && let Some(op) = patch::selection_op(diff, selection, PatchMode::Unstage)
                    {
                        actions.push(Action::Run(op));
                    }
                }
                DiffMode::ReadOnly => {}
            }
            if ui.button("Clear selection").clicked() {
                selection.clear();
            }
        });
    } else if partial && split {
        ui.weak("Use the hunk buttons, or switch to Unified to stage single lines.");
    } else if partial {
        ui.weak("Click lines to select them for partial staging; use hunk buttons for whole hunks.");
    }
    ui.separator();

    if diff.binary {
        ui.label("Binary file — no text diff.");
        return;
    }
    if diff.hunks.is_empty() {
        ui.weak("No content changes (mode or rename only).");
        return;
    }
    if diff.truncated {
        ui.colored_label(theme::WARNING, "Diff is too large; showing only the beginning.");
    }

    if split {
        show_split(ui, data, mode, partial, settings.diff_wrap, actions);
        return;
    }
    let rows = diff_rows(diff);
    let font = FontId::monospace(12.5);
    let line_h = ui.fonts_mut(|f| f.row_height(&font));
    let row_h = line_h + 4.0;
    let max_lineno =
        diff.hunks.iter().flat_map(|h| &h.lines).filter_map(|l| l.new_lineno.max(l.old_lineno)).max().unwrap_or(0);
    let digits = max_lineno.to_string().len().max(3);
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    let num_w = char_w * digits as f32 + 8.0;
    let text_color = ui.visuals().text_color();
    // where the text starts: two line-number columns, then the +/- sign
    let text_x = 2.0 * num_w + 6.0 + char_w * 2.0;
    let wrap = settings.diff_wrap;
    let avail = ui.available_width();
    let per_line = sxs::chars_per_line(avail - text_x - 20.0, char_w);
    let line = |h: usize, l: usize| &diff.hunks[h].lines[l];
    let heights: Vec<f32> = rows
        .iter()
        .map(|r| match *r {
            DiffRow::Line(h, l) if wrap => {
                sxs::wrapped_lines(sxs::chars_in(&line(h, l).content), per_line) as f32 * line_h + 4.0
            }
            _ => row_h,
        })
        .collect();
    // without wrapping, rows are as wide as the longest line so the area scrolls sideways
    let width = if wrap {
        avail
    } else {
        let longest = sxs::max_chars(diff.hunks.iter().flat_map(|h| &h.lines).map(|l| l.content.as_str()));
        avail.max(text_x + longest as f32 * char_w + 100.0)
    };
    let area = if wrap { egui::ScrollArea::vertical() } else { egui::ScrollArea::both() };
    let area = area.auto_shrink([false, false]).id_salt(("diff", &diff.path));
    let sel_id = ui.make_persistent_id(("diff_text", &diff.path));
    let sel = std::cell::Cell::new(Selection::load(ui, sel_id));
    let text_of = |i: usize| match rows.get(i) {
        Some(DiffRow::Line(h, l)) => Some(diff.hunks[*h].lines[*l].content.clone()),
        _ => None,
    };
    let pane = ui.available_rect_before_wrap();
    sxs::variable_rows(ui, area, &heights, width, None, &sel, |ui, i, rect| match rows[i] {
        DiffRow::Hunk(h) => {
            let hunk = &diff.hunks[h];
            ui.painter().rect_filled(rect, 0.0, colors.hunk_bg);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink2(vec2(6.0, 1.0)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            child.label(RichText::new(&hunk.header).font(font.clone()).color(colors.lineno));
            if partial {
                child.add_space(16.0);
                hunk_buttons(&mut child, diff, h, mode, row_h, actions);
            }
        }
        DiffRow::Line(h, l) => {
            let line = line(h, l);
            let selectable = partial && line.kind != LineKind::Context;
            let selected = selection.contains(&(h, l));
            let resp = ui.interact(rect, ui.make_persistent_id(("diff_line", h, l)), Sense::click_and_drag());
            let bg = match (selected, line.kind) {
                (true, _) => colors.selected_bg,
                (_, LineKind::Added) => colors.added_bg,
                (_, LineKind::Removed) => colors.removed_bg,
                _ => Color32::TRANSPARENT,
            };
            if bg != Color32::TRANSPARENT {
                ui.painter().rect_filled(rect, 0.0, bg);
            }
            if selectable && resp.hovered() {
                ui.painter().rect_stroke(rect, 0.0, (1.0, colors.selected_bg), egui::StrokeKind::Inside);
            }
            let num = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
            // numbers and sign sit on the first visual line
            let y = rect.top() + row_h / 2.0;
            let p = ui.painter();
            p.text(
                egui::pos2(rect.left() + num_w - 4.0, y),
                egui::Align2::RIGHT_CENTER,
                num(line.old_lineno),
                font.clone(),
                colors.lineno,
            );
            p.text(
                egui::pos2(rect.left() + 2.0 * num_w - 4.0, y),
                egui::Align2::RIGHT_CENTER,
                num(line.new_lineno),
                font.clone(),
                colors.lineno,
            );
            let (sign, sign_color) = match line.kind {
                LineKind::Added => ("+", colors.added_fg),
                LineKind::Removed => ("-", colors.removed_fg),
                LineKind::Context => (" ", colors.lineno),
            };
            let x0 = rect.left() + 2.0 * num_w + 6.0;
            p.text(egui::pos2(x0, y), egui::Align2::LEFT_CENTER, sign, font.clone(), sign_color);
            let word_bg = sxs::word_bg(&colors, line.kind == LineKind::Added);
            let mut job = sxs::cell_job(&unified_cell(data, h, l), &font, text_color, word_bg);
            if wrap {
                sxs::wrap_job(&mut job, per_line, char_w);
            }
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let at = egui::pos2(rect.left() + text_x, rect.top() + 2.0);
            text_select::track(ui, &sel, 0, i, &resp, &galley, at);
            text_select::paint(ui, ui.painter(), &sel.get(), 0, i, &galley, at);
            ui.painter().galley(at, galley, text_color);
            if line.no_newline {
                ui.painter().text(
                    egui::pos2(rect.right() - 6.0, y),
                    egui::Align2::RIGHT_CENTER,
                    "⏎̸ no newline",
                    FontId::proportional(10.0),
                    colors.lineno,
                );
            }
            resp.context_menu(|ui| text_select::menu(ui, &sel.get(), text_of, i));
            if selectable && resp.clicked() {
                if selected {
                    selection.remove(&(h, l));
                } else {
                    selection.insert((h, l));
                }
            }
        }
    });
    text_select::finish(ui, &sel, pane, text_of);
    sel.get().store(ui, sel_id);
}

/// Stage / unstage / discard buttons for a hunk header.
fn hunk_buttons(ui: &mut Ui, diff: &FileDiff, h: usize, mode: DiffMode, row_h: f32, actions: &mut Vec<Action>) {
    let small = |t: &str| egui::Button::new(RichText::new(t).small()).min_size(vec2(0.0, row_h - 4.0));
    match mode {
        DiffMode::Unstaged => {
            if ui.add(small("Stage hunk")).clicked()
                && let Some(op) = patch::hunk_op(diff, h, PatchMode::Stage)
            {
                actions.push(Action::Run(op));
            }
            if ui.add(small("Discard hunk")).clicked()
                && let Some(op) = patch::hunk_op(diff, h, PatchMode::Discard)
            {
                actions.push(confirm_discard(op, "this hunk"));
            }
        }
        DiffMode::Staged => {
            if ui.add(small("Unstage hunk")).clicked()
                && let Some(op) = patch::hunk_op(diff, h, PatchMode::Unstage)
            {
                actions.push(Action::Run(op));
            }
        }
        DiffMode::ReadOnly => {}
    }
}

/// Unified / Side-by-side switch. Line selection only works in unified mode, so switching clears it.
fn layout_toggle(ui: &mut Ui, side_by_side: &mut bool, selection: &mut BTreeSet<(usize, usize)>) {
    use egui_phosphor::regular as icon;
    let before = *side_by_side;
    ui.selectable_value(side_by_side, true, icon::COLUMNS).on_hover_text("Side by side");
    ui.selectable_value(side_by_side, false, icon::ROWS).on_hover_text("Unified (select single lines to stage)");
    if *side_by_side != before {
        selection.clear();
    }
}

/// Wrap long lines, or scroll sideways to see them.
pub fn wrap_toggle(ui: &mut Ui, wrap: &mut bool) {
    use egui_phosphor::regular as icon;
    ui.toggle_value(wrap, icon::TEXT_ALIGN_LEFT).on_hover_text(if *wrap {
        "Long lines wrap (click to scroll sideways instead)"
    } else {
        "Wrap long lines"
    });
}

fn split_cell<'a>(
    data: &'a DiffData,
    (h, l): (usize, usize),
    old: bool,
    words: &'a [std::ops::Range<usize>],
) -> Cell<'a> {
    let line = &data.diff.hunks[h].lines[l];
    Cell {
        lineno: if old { line.old_lineno } else { line.new_lineno },
        text: line.content.as_str(),
        spans: data.highlight.as_ref().and_then(|hl| hl.get(h)).and_then(|v| v.get(l)).map(Vec::as_slice),
        words,
    }
}

/// The hunks side by side.
fn show_split(ui: &mut Ui, data: &DiffData, mode: DiffMode, partial: bool, wrap: bool, actions: &mut Vec<Action>) {
    let diff = &data.diff;
    let lines = || diff.hunks.iter().flat_map(|h| &h.lines);
    let max_lineno = lines().filter_map(|l| l.new_lineno.max(l.old_lineno)).max().unwrap_or(0);
    let max_chars = lines().map(|l| l.content.len()).max().unwrap_or(0);
    let id = ui.make_persistent_id(("split_h", &diff.path));
    let mut h_offset: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    sxs::show(
        ui,
        ("split", &diff.path),
        data.split.len(),
        max_lineno,
        max_chars,
        None,
        wrap,
        &mut h_offset,
        |i| match &data.split[i] {
            SplitRow::Header(h) => RowView::Header { text: &diff.hunks[*h].header, index: *h },
            SplitRow::Line { kind, old, new, old_words, new_words } => RowView::Line {
                kind: *kind,
                old: old.map(|o| split_cell(data, o, true, old_words)),
                new: new.map(|n| split_cell(data, n, false, new_words)),
                current: false,
            },
        },
        |ui, h, row_h| {
            if partial {
                hunk_buttons(ui, diff, h, mode, row_h, actions);
            }
        },
    );
    ui.data_mut(|d| d.insert_temp(id, h_offset));
}

/// A unified-view line as a cell: its text, syntax colours and changed characters.
fn unified_cell(data: &DiffData, h: usize, l: usize) -> Cell<'_> {
    let line = &data.diff.hunks[h].lines[l];
    Cell {
        lineno: None,
        text: line.content.as_str(),
        spans: data.highlight.as_ref().and_then(|hl| hl.get(h)).and_then(|v| v.get(l)).map(Vec::as_slice),
        words: data.line_words.get(&(h, l)).map_or(&[], Vec::as_slice),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitout_core::model::{ChangeKind, DiffLine, Hunk};

    #[test]
    fn rows_include_hunk_headers() {
        let l = DiffLine {
            kind: LineKind::Context,
            old_lineno: None,
            new_lineno: None,
            content: String::new(),
            no_newline: false,
        };
        let h = |n| Hunk {
            header: String::new(),
            old_start: 1,
            old_lines: 1,
            new_start: 1,
            new_lines: 1,
            lines: vec![l.clone(); n],
        };
        let d = FileDiff {
            path: "f".into(),
            old_path: None,
            kind: ChangeKind::Modified,
            binary: false,
            truncated: false,
            hunks: vec![h(2), h(1)],
        };
        assert_eq!(
            diff_rows(&d),
            vec![DiffRow::Hunk(0), DiffRow::Line(0, 0), DiffRow::Line(0, 1), DiffRow::Hunk(1), DiffRow::Line(1, 0)]
        );
    }

    fn three_lines() -> DiffData {
        let line = |kind, old, new, content: &str| DiffLine {
            kind,
            old_lineno: old,
            new_lineno: new,
            content: content.into(),
            no_newline: false,
        };
        let diff = FileDiff {
            path: "a.rs".into(),
            old_path: None,
            kind: ChangeKind::Modified,
            binary: false,
            truncated: false,
            hunks: vec![Hunk {
                header: "@@ -1,2 +1,2 @@".into(),
                old_start: 1,
                old_lines: 2,
                new_start: 1,
                new_lines: 2,
                lines: vec![
                    line(LineKind::Context, Some(1), Some(1), "fn alpha() {}"),
                    line(LineKind::Removed, Some(2), None, "\tlet beta = 1;"),
                    line(LineKind::Added, None, Some(2), "\tlet gamma = 2;"),
                ],
            }],
        };
        DiffData::new(diff, None)
    }

    #[test]
    fn unified_lines_mark_the_characters_that_changed() {
        let data = three_lines();
        let marked = |h, l| {
            let cell = unified_cell(&data, h, l);
            cell.words.iter().map(|w| cell.text[w.clone()].to_string()).collect::<Vec<_>>()
        };
        assert!(marked(0, 0).is_empty(), "context lines have no marks");
        assert_eq!(marked(0, 1), ["beta", "1"]);
        assert_eq!(marked(0, 2), ["gamma", "2"]);
    }

    /// Runs the diff pane for a frame and returns what was drawn and copied.
    struct Pane {
        ctx: egui::Context,
        data: DiffData,
        settings: Settings,
        staging: BTreeSet<(usize, usize)>,
    }

    impl Pane {
        fn new(side_by_side: bool) -> Self {
            let settings = Settings { diff_side_by_side: side_by_side, ..Settings::default() };
            Self { ctx: egui::Context::default(), data: three_lines(), settings, staging: BTreeSet::new() }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut out = self.ctx.run_ui(input, |ui| {
                let mut actions = Vec::new();
                show(ui, &self.data, DiffMode::Unstaged, &mut self.staging, &mut self.settings, &mut actions);
            });
            out.textures_delta.clear();
            out
        }

        /// Where `chars` characters into `needle` is on screen, mid-height; the rightmost copy
        /// when `right`, else the leftmost.
        fn find(out: &egui::FullOutput, needle: &str, chars: usize, right: bool) -> egui::Pos2 {
            let mut found: Vec<egui::Pos2> = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) if t.galley.text() == needle => {
                        let r = t.galley.pos_from_cursor(egui::text::CCursor::new(chars));
                        Some(t.pos + r.center().to_vec2())
                    }
                    _ => None,
                })
                .collect();
            found.sort_by(|a, b| a.x.total_cmp(&b.x));
            let p = if right { found.last() } else { found.first() };
            *p.unwrap_or_else(|| panic!("{needle:?} is not drawn"))
        }

        fn at(out: &egui::FullOutput, needle: &str, chars: usize) -> egui::Pos2 {
            Self::find(out, needle, chars, false)
        }

        fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
            use egui::{Event, Modifiers, PointerButton};
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(from), button(from, true)]);
            self.frame(vec![Event::PointerMoved(from + vec2(20.0, 2.0))]);
            self.frame(vec![Event::PointerMoved(to)]);
            self.frame(vec![button(to, false)]);
        }

        fn click(&mut self, at: egui::Pos2) {
            use egui::{Event, Modifiers, PointerButton};
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at), button(true)]);
            self.frame(vec![button(false)]);
        }

        fn copied(&mut self) -> Option<String> {
            let out = self.frame(vec![egui::Event::Copy]);
            out.platform_output.commands.iter().find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            })
        }
    }

    #[test]
    fn dragging_over_a_unified_diff_selects_text_to_copy() {
        let mut pane = Pane::new(false);
        let out = pane.frame(vec![]);
        // tabs show as four spaces; the copy keeps the real text
        let from = Pane::at(&out, "fn alpha() {}", 3);
        let to = Pane::at(&out, "    let gamma = 2;", 7);
        pane.drag(from, to);
        assert_eq!(pane.copied().as_deref(), Some("alpha() {}\n\tlet beta = 1;\n\tlet"));
        assert!(pane.staging.is_empty(), "a drag does not pick lines for staging");
        // a click clears the text selection and still picks the line for staging
        pane.click(to);
        assert_eq!(pane.copied(), None);
        assert_eq!(pane.staging, BTreeSet::from([(0, 2)]));
    }

    #[test]
    fn side_by_side_selects_on_one_side_only() {
        let mut pane = Pane::new(true);
        let out = pane.frame(vec![]);
        let from = Pane::at(&out, "fn alpha() {}", 0);
        let to = Pane::at(&out, "    let gamma = 2;", 18);
        // started on the left, so the right side (where the drag ends) is not copied
        let left_end = Pane::at(&out, "    let beta = 1;", 17);
        pane.drag(from, egui::pos2(left_end.x + 1.0, to.y));
        assert_eq!(pane.copied().as_deref(), Some("fn alpha() {}\n\tlet beta = 1;"));
        // the context line is on both sides: start on its right copy
        let from = Pane::find(&out, "fn alpha() {}", 12, true);
        assert!(from.x > to.x - 200.0, "on the right");
        pane.drag(from, to);
        assert_eq!(pane.copied().as_deref(), Some("}\n\tlet gamma = 2;"));
    }
}
