//! Side-by-side diff rendering, shared by the diff tool and the diff panes.

use std::collections::HashMap;
use std::ops::Range;

use egui::text::LayoutJob;
use egui::{Color32, FontId, Rect, Sense, TextFormat, Ui, pos2, vec2};
use gitout_core::model::{FileDiff, LineKind};
use gitout_core::textdiff::{align_block, word_diff};

pub use gitout_core::textdiff::RowKind;

use crate::highlight::Span;
use crate::theme;
use crate::views::text_select::{self, Selection};

/// One side of a row.
pub struct Cell<'a> {
    pub lineno: Option<u32>,
    pub text: &'a str,
    pub spans: Option<&'a [Span]>,
    /// Byte ranges of `text` that differ from the other side.
    pub words: &'a [Range<usize>],
}

/// What a row shows; produced on demand for visible rows only.
pub enum RowView<'a> {
    /// A full-width header (a hunk header in the diff panes).
    Header {
        text: &'a str,
        index: usize,
    },
    Line {
        kind: RowKind,
        old: Option<Cell<'a>>,
        new: Option<Cell<'a>>,
        current: bool,
    },
}

/// Side-by-side rows for a hunk diff: context lines on both sides, and each run of removed and
/// added lines paired up line by line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitRow {
    Header(usize),
    Line {
        kind: RowKind,
        /// `(hunk, line)` indices into the diff.
        old: Option<(usize, usize)>,
        new: Option<(usize, usize)>,
        old_words: Vec<Range<usize>>,
        new_words: Vec<Range<usize>>,
    },
}

pub fn split_rows(diff: &FileDiff) -> Vec<SplitRow> {
    let mut rows = Vec::new();
    for (h, hunk) in diff.hunks.iter().enumerate() {
        rows.push(SplitRow::Header(h));
        let mut l = 0;
        while l < hunk.lines.len() {
            if hunk.lines[l].kind == LineKind::Context {
                rows.push(SplitRow::Line {
                    kind: RowKind::Same,
                    old: Some((h, l)),
                    new: Some((h, l)),
                    old_words: vec![],
                    new_words: vec![],
                });
                l += 1;
                continue;
            }
            let (mut removed, mut added) = (Vec::new(), Vec::new());
            while l < hunk.lines.len() && hunk.lines[l].kind != LineKind::Context {
                match hunk.lines[l].kind {
                    LineKind::Removed => removed.push(l),
                    _ => added.push(l),
                }
                l += 1;
            }
            let text = |v: &[usize]| v.iter().map(|&l| hunk.lines[l].content.as_str()).collect::<Vec<_>>();
            for (a, b) in align_block(&text(&removed), &text(&added)) {
                let (o, n) = (a.map(|a| removed[a]), b.map(|b| added[b]));
                let (kind, old_words, new_words) = match (o, n) {
                    (Some(o), Some(n)) => {
                        let (ow, nw) = word_diff(&hunk.lines[o].content, &hunk.lines[n].content);
                        (RowKind::Changed, ow, nw)
                    }
                    (Some(_), None) => (RowKind::Removed, vec![], vec![]),
                    _ => (RowKind::Added, vec![], vec![]),
                };
                rows.push(SplitRow::Line {
                    kind,
                    old: o.map(|o| (h, o)),
                    new: n.map(|n| (h, n)),
                    old_words,
                    new_words,
                });
            }
        }
    }
    rows
}

/// The changed characters of each paired removed or added line, by `(hunk, line)`.
pub fn line_words(rows: &[SplitRow]) -> HashMap<(usize, usize), Vec<Range<usize>>> {
    let mut out = HashMap::new();
    for row in rows {
        if let SplitRow::Line { old: Some(o), new: Some(n), old_words, new_words, .. } = row
            && o != n
        {
            out.insert(*o, old_words.clone());
            out.insert(*n, new_words.clone());
        }
    }
    out
}

/// Background behind changed characters: a stronger shade of the line's own colour.
pub fn word_bg(colors: &theme::DiffColors, added: bool) -> Color32 {
    if added { colors.added_word_bg } else { colors.removed_word_bg }
}

/// Text of a cell: syntax colours, with a background behind the changed words. Tabs become
/// four spaces after the ranges are applied, so byte offsets stay valid.
pub fn cell_job(cell: &Cell, font: &FontId, default: Color32, word_bg: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let whole = [Span { text: cell.text.to_string(), color: [0, 0, 0] }];
    let (spans, colored) = match cell.spans {
        Some(s) if !s.is_empty() && s.iter().map(|s| s.text.len()).sum::<usize>() == cell.text.len() => (s, true),
        _ => (&whole[..], false),
    };
    let mut pos = 0;
    for span in spans {
        let color = if colored { Color32::from_rgb(span.color[0], span.color[1], span.color[2]) } else { default };
        let end = pos + span.text.len();
        // split the span at word-range boundaries
        let mut cuts = vec![pos, end];
        for w in cell.words {
            for b in [w.start, w.end] {
                if b > pos && b < end {
                    cuts.push(b);
                }
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let in_word = cell.words.iter().any(|w| w.start <= a && b <= w.end);
            let mut format = TextFormat::simple(font.clone(), color);
            if in_word {
                format.background = word_bg;
            }
            job.append(&cell.text[a..b].replace('\t', "    "), 0.0, format);
        }
        pos = end;
    }
    job
}

/// Width of a line in characters as drawn (a tab takes four).
pub fn chars_in(line: &str) -> usize {
    line.chars().count() + line.matches('\t').count() * 3
}

/// Width in characters of the longest line, for horizontal scrolling.
pub fn max_chars<'a>(lines: impl IntoIterator<Item = &'a str>) -> usize {
    lines.into_iter().map(chars_in).max().unwrap_or(0)
}

/// Characters that fit on one wrapped line of `width` (never fewer than 10).
pub fn chars_per_line(width: f32, char_w: f32) -> usize {
    ((width / char_w).floor() as usize).max(10)
}

/// Visual lines a line of `chars` takes when wrapped at `per_line` characters (at least one).
pub fn wrapped_lines(chars: usize, per_line: usize) -> usize {
    chars.max(1).div_ceil(per_line.max(1))
}

/// Makes a job wrap at exactly `per_line` monospace characters, anywhere in a word, so its height
/// matches [`wrapped_lines`].
pub fn wrap_job(job: &mut LayoutJob, per_line: usize, char_w: f32) {
    job.wrap.max_width = per_line as f32 * char_w + char_w * 0.5;
    job.wrap.break_anywhere = true;
}

/// The rows overlapping `min_y..max_y`, given each row's top.
pub fn visible_range(tops: &[f32], heights: &[f32], min_y: f32, max_y: f32) -> std::ops::Range<usize> {
    let start = tops.partition_point(|&t| t <= min_y).saturating_sub(1);
    let start = (start..tops.len()).find(|&i| tops[i] + heights[i] > min_y).unwrap_or(tops.len());
    let end = tops.partition_point(|&t| t < max_y).max(start);
    start..end
}

/// Rows of differing heights in a scroll area, `width` wide; only those on screen are drawn,
/// each by `draw` in its rect. `scroll_to` brings a row near the top. Dragging a text selection
/// past the top or bottom scrolls. Returns the first visible row.
pub fn variable_rows(
    ui: &mut Ui,
    mut area: egui::ScrollArea,
    heights: &[f32],
    width: f32,
    scroll_to: Option<usize>,
    select: &std::cell::Cell<Selection>,
    mut draw: impl FnMut(&mut Ui, usize, Rect),
) -> usize {
    let mut tops = Vec::with_capacity(heights.len());
    let mut total = 0.0;
    for h in heights {
        tops.push(total);
        total += h;
    }
    if let Some(r) = scroll_to {
        area = area.vertical_scroll_offset(tops.get(r.saturating_sub(3)).copied().unwrap_or(0.0));
    }
    let mut first = 0;
    area.show_viewport(ui, |ui, viewport| {
        let origin = ui.min_rect().min;
        let width = width.max(ui.available_width());
        ui.allocate_rect(Rect::from_min_size(origin, vec2(width, total)), Sense::hover());
        let range = visible_range(&tops, heights, viewport.min.y, viewport.max.y);
        first = range.start;
        for i in range.clone() {
            draw(ui, i, Rect::from_min_size(origin + vec2(0.0, tops[i]), vec2(width, heights[i])));
        }
        text_select::follow_pointer(ui, select, range);
    });
    first
}

/// Draws `rows` side by side, virtualised. Long lines wrap when `wrap` is set; otherwise both
/// sides scroll sideways together (Shift+wheel, a trackpad, or the bar at the bottom).
/// `header` draws extra controls on header rows. Returns the first visible row.
#[allow(clippy::too_many_arguments)]
pub fn show<'a>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    rows: usize,
    max_lineno: u32,
    max_chars: usize,
    scroll_to: Option<usize>,
    wrap: bool,
    h_offset: &mut f32,
    row: impl Fn(usize) -> RowView<'a>,
    mut header: impl FnMut(&mut Ui, usize, f32),
) -> usize {
    let dark = ui.visuals().dark_mode;
    let colors = theme::diff_colors(dark);
    let font = FontId::monospace(12.5);
    let line_h = ui.fonts_mut(|f| f.row_height(&font));
    let row_h = line_h + 4.0;
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    let num_w = char_w * max_lineno.max(1).to_string().len().max(3) as f32 + 12.0;
    let text_color = ui.visuals().text_color();
    let filler = if dark { Color32::from_gray(34) } else { Color32::from_gray(238) };
    let accent = theme::palette(dark).accent;
    let gutter = 8.0;
    let bar_h = 10.0;

    let full = ui.available_rect_before_wrap();
    let half = ((full.width() - gutter - 14.0) / 2.0).max(50.0);
    let text_w = half - num_w - 10.0;
    let per_line = chars_per_line(text_w, char_w);
    let max_offset = if wrap { 0.0 } else { (max_chars as f32 * char_w + 24.0 - text_w).max(0.0) };
    if !wrap && ui.rect_contains_pointer(full) {
        let dx = ui.input(|i| i.smooth_scroll_delta.x);
        *h_offset -= dx;
    }
    *h_offset = h_offset.clamp(0.0, max_offset);
    let offset = *h_offset;

    let heights: Vec<f32> = (0..rows)
        .map(|i| match row(i) {
            RowView::Line { old, new, .. } if wrap => {
                let lines =
                    |c: &Option<Cell>| c.as_ref().map(|c| wrapped_lines(chars_in(c.text), per_line)).unwrap_or(1);
                lines(&old).max(lines(&new)) as f32 * line_h + 4.0
            }
            _ => row_h,
        })
        .collect();

    let sel_id = ui.make_persistent_id(("sxs_text", &salt));
    let sel = std::cell::Cell::new(Selection::load(ui, sel_id));
    let text_of = |side: u8| {
        let row = &row;
        move |i: usize| match (i < rows).then(|| row(i)) {
            Some(RowView::Line { old, new, .. }) => if side == 0 { old } else { new }.map(|c| c.text.to_string()),
            _ => None,
        }
    };
    let mut first = 0;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let room = if max_offset > 0.0 { bar_h + 2.0 } else { 0.0 };
        let area = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height((full.height() - room).max(row_h))
            .id_salt(salt);
        first = variable_rows(ui, area, &heights, 0.0, scroll_to, &sel, |ui, i, rect| {
            let width = rect.width();
            let half = ((width - gutter) / 2.0).max(50.0);
            match row(i) {
                RowView::Header { text, index } => {
                    ui.painter().rect_filled(rect, 0.0, colors.hunk_bg);
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink2(vec2(6.0, 1.0)))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    child.label(egui::RichText::new(text).font(font.clone()).color(colors.lineno));
                    child.add_space(16.0);
                    header(&mut child, index, row_h);
                }
                RowView::Line { kind, old, new, current } => {
                    let left = Rect::from_min_size(rect.min, vec2(half, rect.height()));
                    let right = Rect::from_min_max(pos2(left.right() + gutter, rect.top()), rect.max);
                    let (old_bg, new_bg) = match kind {
                        RowKind::Same => (Color32::TRANSPARENT, Color32::TRANSPARENT),
                        RowKind::Changed => (colors.removed_bg, colors.added_bg),
                        RowKind::Removed => (colors.removed_bg, filler),
                        RowKind::Added => (filler, colors.added_bg),
                    };
                    let cells =
                        [(left, old, old_bg, word_bg(&colors, false)), (right, new, new_bg, word_bg(&colors, true))];
                    for (side, (r, cell, bg, word_bg)) in (0u8..).zip(cells) {
                        if bg != Color32::TRANSPARENT {
                            ui.painter().rect_filled(r, 0.0, bg);
                        }
                        let Some(cell) = cell else { continue };
                        let y = r.top() + row_h / 2.0;
                        if let Some(n) = cell.lineno {
                            ui.painter().text(
                                pos2(r.left() + num_w - 6.0, y),
                                egui::Align2::RIGHT_CENTER,
                                n.to_string(),
                                font.clone(),
                                colors.lineno,
                            );
                        }
                        let text_rect = Rect::from_min_max(pos2(r.left() + num_w, r.top()), r.max);
                        let mut job = cell_job(&cell, &font, text_color, word_bg);
                        if wrap {
                            wrap_job(&mut job, per_line, char_w);
                        }
                        let galley = ui.fonts_mut(|f| f.layout_job(job));
                        let at = pos2(text_rect.left() + 6.0 - offset, r.top() + 2.0);
                        let resp = ui.interact(r, sel_id.with((i, side)), Sense::click_and_drag());
                        text_select::track(ui, &sel, side, i, &resp, &galley, at);
                        resp.context_menu(|ui| text_select::menu(ui, &sel.get(), text_of(side), i));
                        let painter = ui.painter().with_clip_rect(text_rect.intersect(ui.clip_rect()));
                        text_select::paint(ui, &painter, &sel.get(), side, i, &galley, at);
                        painter.galley(at, galley, text_color);
                    }
                    if current {
                        let bar = Rect::from_min_max(
                            pos2(left.right() + 2.0, rect.top()),
                            pos2(right.left() - 2.0, rect.bottom()),
                        );
                        ui.painter().rect_filled(bar, 1.0, accent);
                    }
                }
            }
        });
        if max_offset > 0.0 {
            ui.add_space(2.0);
            h_scrollbar(ui, bar_h, text_w, max_offset, h_offset);
        }
    });
    text_select::finish(ui, &sel, full, text_of(sel.get().side));
    sel.get().store(ui, sel_id);
    first
}

/// A horizontal scrollbar for the shared sideways offset of both sides.
fn h_scrollbar(ui: &mut Ui, height: f32, visible: f32, max_offset: f32, offset: &mut f32) {
    let (track, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let content = visible + max_offset;
    let thumb_w = (track.width() * visible / content).clamp(24.0, track.width());
    let travel = (track.width() - thumb_w).max(1.0);
    if let Some(p) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        *offset = (((p.x - track.left() - thumb_w / 2.0) / travel) * max_offset).clamp(0.0, max_offset);
    }
    let x = track.left() + travel * (*offset / max_offset);
    let thumb = Rect::from_min_size(pos2(x, track.top() + 2.0), vec2(thumb_w, height - 4.0));
    let strength = if resp.hovered() || resp.dragged() { 0.6 } else { 0.35 };
    let color = ui.visuals().text_color().gamma_multiply(strength);
    ui.painter().rect_filled(thumb, (height - 4.0) / 2.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitout_core::model::{ChangeKind, DiffLine, Hunk};

    #[test]
    fn wrapping_and_visible_rows() {
        assert_eq!(chars_in("a\tb"), 6);
        assert_eq!(wrapped_lines(0, 80), 1, "an empty line still takes a line");
        assert_eq!(wrapped_lines(80, 80), 1);
        assert_eq!(wrapped_lines(81, 80), 2);
        assert_eq!(chars_per_line(805.0, 8.0), 100);
        assert_eq!(chars_per_line(20.0, 8.0), 10, "never absurdly narrow");

        // heights 10, 30, 10, 10 → tops 0, 10, 40, 50
        let heights = [10.0, 30.0, 10.0, 10.0];
        let tops = [0.0, 10.0, 40.0, 50.0];
        assert_eq!(visible_range(&tops, &heights, 0.0, 15.0), 0..2);
        assert_eq!(visible_range(&tops, &heights, 20.0, 35.0), 1..2, "inside a tall row");
        assert_eq!(visible_range(&tops, &heights, 40.0, 100.0), 2..4, "a row ending at the top is hidden");
        assert_eq!(visible_range(&tops, &heights, 100.0, 120.0), 4..4);
        assert_eq!(visible_range(&[], &[], 0.0, 10.0), 0..0);
    }

    #[test]
    fn a_wrapped_job_takes_the_lines_counted() {
        let ctx = egui::Context::default();
        let font = FontId::monospace(12.5);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
            for len in [1, 39, 40, 41, 120, 333] {
                let text: String = "fn x(a: i32) -> Vec<String> { a.b() } ".chars().cycle().take(len).collect();
                let mut job = LayoutJob::simple_singleline(text.clone(), font.clone(), Color32::WHITE);
                wrap_job(&mut job, 40, char_w);
                let rows = ui.fonts_mut(|f| f.layout_job(job)).rows.len();
                assert_eq!(rows, wrapped_lines(chars_in(&text), 40), "{len} chars");
            }
        });
        out.textures_delta.clear();
    }

    fn diff(lines: &[(LineKind, &str)]) -> FileDiff {
        FileDiff {
            path: "a.rs".into(),
            old_path: None,
            kind: ChangeKind::Modified,
            binary: false,
            truncated: false,
            hunks: vec![Hunk {
                header: "@@".into(),
                old_start: 1,
                old_lines: 0,
                new_start: 1,
                new_lines: 0,
                lines: lines
                    .iter()
                    .map(|(kind, c)| DiffLine {
                        kind: *kind,
                        old_lineno: None,
                        new_lineno: None,
                        content: c.to_string(),
                        no_newline: false,
                    })
                    .collect(),
            }],
        }
    }

    #[test]
    fn split_rows_pair_removed_and_added_runs() {
        use LineKind::*;
        let d = diff(&[
            (Context, "a"),
            (Removed, "let x = 1;"),
            (Removed, "gone"),
            (Added, "let x = 2;"),
            (Context, "b"),
            (Added, "new"),
        ]);
        let rows = split_rows(&d);
        let shape: Vec<String> = rows
            .iter()
            .map(|r| match r {
                SplitRow::Header(h) => format!("H{h}"),
                SplitRow::Line { kind, old, new, .. } => format!("{kind:?}{old:?}{new:?}"),
            })
            .collect();
        assert_eq!(
            shape,
            [
                "H0",
                "SameSome((0, 0))Some((0, 0))",
                "ChangedSome((0, 1))Some((0, 3))",
                "RemovedSome((0, 2))None",
                "SameSome((0, 4))Some((0, 4))",
                "AddedNoneSome((0, 5))",
            ]
        );
        let SplitRow::Line { old_words, new_words, .. } = &rows[2] else { panic!() };
        assert_eq!((&"let x = 1;"[old_words[0].clone()], &"let x = 2;"[new_words[0].clone()]), ("1", "2"));
    }

    fn sections(job: &LayoutJob) -> Vec<(String, bool)> {
        job.sections
            .iter()
            .map(|s| {
                (
                    job.text[s.byte_range.start.0..s.byte_range.end.0].to_string(),
                    s.format.background != Color32::TRANSPARENT,
                )
            })
            .collect()
    }

    #[test]
    fn cell_job_marks_changed_words_across_syntax_spans() {
        let font = FontId::monospace(12.0);
        let spans = [Span { text: "let ".into(), color: [1, 1, 1] }, Span { text: "x = 10;".into(), color: [2, 2, 2] }];
        let words = [2..6, 8..10];
        let cell = Cell { lineno: None, text: "let x = 10;", spans: Some(&spans), words: &words };
        let job = cell_job(&cell, &font, Color32::WHITE, Color32::RED);
        assert_eq!(job.text, "let x = 10;");
        assert_eq!(
            sections(&job),
            [
                ("le".into(), false),
                ("t ".into(), true),
                ("x ".into(), true),
                ("= ".into(), false),
                ("10".into(), true),
                (";".into(), false)
            ]
        );
        // syntax colours survive; spans that do not match the text fall back to one colour
        assert_eq!(job.sections[0].format.color, Color32::from_rgb(1, 1, 1));
        let bad = [Span { text: "nope".into(), color: [9, 9, 9] }];
        let cell = Cell { lineno: None, text: "\tx", spans: Some(&bad), words: &[] };
        let job = cell_job(&cell, &font, Color32::WHITE, Color32::RED);
        assert_eq!(job.text, "    x");
        assert_eq!(job.sections[0].format.color, Color32::WHITE);
        assert_eq!(max_chars(["ab", "\tx"]), 5);
    }
}
