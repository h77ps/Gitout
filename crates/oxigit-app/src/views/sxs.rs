//! Side-by-side diff rendering, shared by the diff tool and the diff panes.

use std::ops::Range;

use egui::text::LayoutJob;
use egui::{Color32, FontId, Rect, Sense, TextFormat, Ui, pos2, vec2};
use oxigit_core::model::{FileDiff, LineKind};
use oxigit_core::textdiff::{align_block, word_diff};

pub use oxigit_core::textdiff::RowKind;

use crate::highlight::Span;
use crate::theme;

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

/// Width in characters of the longest line, for horizontal scrolling.
pub fn max_chars<'a>(lines: impl IntoIterator<Item = &'a str>) -> usize {
    lines.into_iter().map(|l| l.chars().count() + l.matches('\t').count() * 3).max().unwrap_or(0)
}

/// Draws `rows` side by side, virtualised. `header` draws extra controls on header rows.
/// Returns the first visible row.
#[allow(clippy::too_many_arguments)]
pub fn show<'a>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    rows: usize,
    max_lineno: u32,
    max_chars: usize,
    scroll_to: Option<usize>,
    h_offset: &mut f32,
    row: impl Fn(usize) -> RowView<'a>,
    mut header: impl FnMut(&mut Ui, usize, f32),
) -> usize {
    let dark = ui.visuals().dark_mode;
    let colors = theme::diff_colors(dark);
    let font = FontId::monospace(12.5);
    let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 4.0;
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    let num_w = char_w * max_lineno.max(1).to_string().len().max(3) as f32 + 12.0;
    let text_color = ui.visuals().text_color();
    let filler = if dark { Color32::from_gray(34) } else { Color32::from_gray(238) };
    let accent = theme::palette(dark).accent;
    let gutter = 8.0;

    // horizontal scrolling (shift+wheel or a trackpad) moves both sides together
    let half = ((ui.available_width() - gutter) / 2.0).max(50.0);
    let max_offset = (max_chars as f32 * char_w + num_w + 24.0 - half).max(0.0);
    if ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
        let dx = ui.input(|i| i.smooth_scroll_delta.x);
        *h_offset = (*h_offset - dx).clamp(0.0, max_offset);
    }
    *h_offset = h_offset.min(max_offset);
    let offset = *h_offset;

    let mut first = 0;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(salt);
        if let Some(r) = scroll_to {
            area = area.vertical_scroll_offset(r.saturating_sub(3) as f32 * row_h);
        }
        area.show_rows(ui, row_h, rows, |ui, range| {
            first = range.start;
            for i in range {
                let width = ui.available_width();
                let half = ((width - gutter) / 2.0).max(50.0);
                match row(i) {
                    RowView::Header { text, index } => {
                        let (rect, _) = ui.allocate_exact_size(vec2(width, row_h), Sense::hover());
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
                        let (rect, _) = ui.allocate_exact_size(vec2(width, row_h), Sense::hover());
                        let left = Rect::from_min_size(rect.min, vec2(half, row_h));
                        let right = Rect::from_min_max(pos2(left.right() + gutter, rect.top()), rect.max);
                        let (old_bg, new_bg) = match kind {
                            RowKind::Same => (Color32::TRANSPARENT, Color32::TRANSPARENT),
                            RowKind::Changed => (colors.removed_bg, colors.added_bg),
                            RowKind::Removed => (colors.removed_bg, filler),
                            RowKind::Added => (filler, colors.added_bg),
                        };
                        let cells = [
                            (left, old, old_bg, colors.removed_fg.gamma_multiply(0.3)),
                            (right, new, new_bg, colors.added_fg.gamma_multiply(0.3)),
                        ];
                        for (r, cell, bg, word_bg) in cells {
                            if bg != Color32::TRANSPARENT {
                                ui.painter().rect_filled(r, 0.0, bg);
                            }
                            let Some(cell) = cell else { continue };
                            let y = r.center().y;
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
                            let galley = ui.fonts_mut(|f| f.layout_job(cell_job(&cell, &font, text_color, word_bg)));
                            ui.painter().with_clip_rect(text_rect.intersect(ui.clip_rect())).galley(
                                pos2(text_rect.left() + 6.0 - offset, y - galley.size().y / 2.0),
                                galley,
                                text_color,
                            );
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
            }
        });
    });
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxigit_core::model::{ChangeKind, DiffLine, Hunk};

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
