//! Selecting text in the diff panes with the mouse, and copying it.
//!
//! The rows are drawn with a painter and only those on screen exist, so egui's label selection
//! (which forgets a selection once an end scrolls away) is not used. A selection is a pair of
//! points, each a row and a column in the text as shown (tabs as four spaces); copying takes the
//! rows' real text, tabs included.

use std::cell::Cell;
use std::ops::Range;

use egui::text::CharIndex;
use egui::{CursorIcon, Event, Galley, Id, Painter, Pos2, Rect, Response, Ui, pos2, vec2};

/// Columns a tab takes on screen (the diff panes show tabs as four spaces).
const TAB: usize = 4;

/// A place in the text: a row of the pane and a column on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub row: usize,
    pub col: usize,
}

impl Point {
    pub fn new(row: usize, col: usize) -> Self {
        Self { row, col }
    }
}

/// The selected text of one pane. `side` tells the two sides of a side-by-side diff apart, so a
/// selection stays on the side it started on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// Where the mouse was pressed.
    pub anchor: Point,
    /// Where it is now, or was released.
    pub head: Point,
    pub side: u8,
    /// The mouse button is still down.
    pub dragging: bool,
}

impl Selection {
    pub fn load(ui: &Ui, id: Id) -> Self {
        ui.data(|d| d.get_temp(id)).unwrap_or_default()
    }

    pub fn store(self, ui: &Ui, id: Id) {
        ui.data_mut(|d| d.insert_temp(id, self));
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn clear(&mut self) {
        self.anchor = self.head;
        self.dragging = false;
    }

    /// The two ends, first one first.
    pub fn ordered(&self) -> (Point, Point) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }

    /// The columns of `row` (`len` columns long) on `side` that are selected, and whether the
    /// selection goes on past the row's end.
    pub fn cols(&self, side: u8, row: usize, len: usize) -> Option<(Range<usize>, bool)> {
        if self.is_empty() || side != self.side {
            return None;
        }
        let (a, b) = self.ordered();
        if row < a.row || row > b.row {
            return None;
        }
        let start = if row == a.row { a.col.min(len) } else { 0 };
        let end = if row == b.row { b.col.min(len) } else { len };
        let more = row < b.row;
        (start < end || more).then_some((start..end.max(start), more))
    }

    /// The selected text; `text_of` gives a row's text, or `None` for a row with none to copy
    /// (a hunk header, or the empty side of a side-by-side row).
    pub fn text(&self, text_of: impl Fn(usize) -> Option<String>) -> String {
        let mut out = String::new();
        if self.is_empty() {
            return out;
        }
        let (a, b) = self.ordered();
        let mut first = true;
        for row in a.row..=b.row {
            let Some(text) = text_of(row) else { continue };
            if !first {
                out.push('\n');
            }
            first = false;
            let start = if row == a.row { byte_at(&text, a.col) } else { 0 };
            let end = if row == b.row { byte_at(&text, b.col) } else { text.len() };
            out.push_str(&text[start..end.max(start)]);
        }
        out
    }
}

/// The byte in `text` where screen column `col` falls; a column inside a tab takes the whole tab.
pub fn byte_at(text: &str, col: usize) -> usize {
    let mut at = 0;
    for (i, c) in text.char_indices() {
        if at >= col {
            return i;
        }
        at += if c == '\t' { TAB } else { 1 };
    }
    text.len()
}

/// Mouse handling for the text of one row, `resp` sensing clicks and drags over the row:
/// a drag selects, Shift extends, a click (or Escape) clears. Call it before [`paint`].
pub fn track(ui: &Ui, sel: &Cell<Selection>, side: u8, row: usize, resp: &Response, galley: &Galley, at: Pos2) {
    let mut s = sel.get();
    let col = |p: Pos2| galley.cursor_from_pos(p - at).index.0;
    let shift = ui.input(|i| i.modifiers.shift);
    if resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.x >= at.x - 2.0) {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
    if resp.drag_started()
        && let Some(p) = ui.input(|i| i.pointer.press_origin())
    {
        let here = Point::new(row, col(p));
        if !shift || s.side != side {
            s.anchor = here;
        }
        s.head = here;
        s.side = side;
        s.dragging = true;
    } else if s.dragging
        && s.side == side
        && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        && p.y >= resp.rect.top()
        && p.y < resp.rect.bottom()
    {
        s.head = Point::new(row, col(p));
    }
    if resp.clicked()
        && let Some(p) = ui.input(|i| i.pointer.interact_pos())
    {
        let here = Point::new(row, col(p));
        if shift && s.side == side {
            s.head = here;
        } else {
            s = Selection { anchor: here, head: here, side, dragging: false };
        }
    }
    sel.set(s);
}

/// Paints the selected part of a row's galley drawn at `at`; call it before painting the text.
pub fn paint(ui: &Ui, painter: &Painter, sel: &Selection, side: u8, row: usize, galley: &Galley, at: Pos2) {
    let len = galley.text().chars().count();
    let Some((range, more)) = sel.cols(side, row, len) else { return };
    let color = ui.visuals().selection.bg_fill;
    let mut start = 0;
    let last = galley.rows.len().saturating_sub(1);
    for (i, r) in galley.rows.iter().enumerate() {
        let n = r.char_count_including_newline().0;
        let (a, b) = (range.start.max(start), range.end.min(start + n));
        // the end of a line that the selection runs past gets a sliver, like a selected newline
        let sliver = if more && i == last { 4.0 } else { 0.0 };
        if a < b || sliver > 0.0 && a <= b {
            let x0 = r.pos.x + r.row.x_offset(CharIndex(a - start));
            let x1 = r.pos.x + r.row.x_offset(CharIndex(b - start)) + sliver;
            let rect = Rect::from_min_max(pos2(x0, r.min_y()), pos2(x1, r.max_y()));
            painter.rect_filled(rect.translate(at.to_vec2()), 0.0, color);
        }
        start += n;
    }
}

/// While dragging past the top or bottom of the scroll area `ui` is in, scrolls it and moves the
/// selection's end to the first or last row shown (`shown`).
pub fn follow_pointer(ui: &mut Ui, sel: &Cell<Selection>, shown: Range<usize>) {
    let mut s = sel.get();
    if !s.dragging || shown.is_empty() {
        return;
    }
    let Some(p) = ui.input(|i| i.pointer.interact_pos()) else { return };
    let clip = ui.clip_rect();
    if p.y < clip.top() {
        ui.scroll_with_delta(vec2(0.0, (clip.top() - p.y).min(60.0)));
        s.head = Point::new(shown.start, 0);
    } else if p.y > clip.bottom() {
        ui.scroll_with_delta(vec2(0.0, -(p.y - clip.bottom()).min(60.0)));
        s.head = Point::new(shown.end - 1, usize::MAX);
    } else {
        return;
    }
    ui.ctx().request_repaint();
    sel.set(s);
}

/// End of a pane's frame: the drag ends with the button, Escape or a press elsewhere in the same
/// window clears (a press in a menu over it does not), and Ctrl+C copies.
pub fn finish(ui: &Ui, sel: &Cell<Selection>, pane: Rect, text_of: impl Fn(usize) -> Option<String>) {
    let mut s = sel.get();
    if !ui.input(|i| i.pointer.primary_down()) {
        s.dragging = false;
    }
    let pressed_elsewhere = ui
        .input(|i| i.pointer.any_pressed().then(|| i.pointer.press_origin()).flatten())
        .is_some_and(|p| !pane.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
    if pressed_elsewhere || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        s.clear();
    }
    let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
    if copy && !s.is_empty() && ui.memory(|m| m.focused().is_none()) {
        ui.copy_text(s.text(&text_of));
    }
    sel.set(s);
}

/// "Copy" and "Copy line" for a row's right-click menu.
pub fn menu(ui: &mut Ui, sel: &Selection, text_of: impl Fn(usize) -> Option<String>, row: usize) {
    if ui.add_enabled(!sel.is_empty(), egui::Button::new("Copy").shortcut_text("Ctrl+C")).clicked() {
        ui.copy_text(sel.text(&text_of));
    }
    if let Some(line) = text_of(row)
        && ui.button("Copy line").clicked()
    {
        ui.copy_text(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sel(a: (usize, usize), b: (usize, usize)) -> Selection {
        Selection { anchor: Point::new(a.0, a.1), head: Point::new(b.0, b.1), side: 0, dragging: false }
    }

    const ROWS: [Option<&str>; 5] = [None, Some("fn main() {"), Some("\tlet x = 1;"), Some(""), Some("}")];

    fn text_of(row: usize) -> Option<String> {
        ROWS.get(row).copied().flatten().map(str::to_string)
    }

    #[test]
    fn copies_the_rows_between_the_ends_in_either_direction() {
        let want = "main() {\n\tlet x = 1;\n\n}";
        assert_eq!(sel((1, 3), (4, 1)).text(text_of), want);
        assert_eq!(sel((4, 1), (1, 3)).text(text_of), want, "dragged upwards");
        // a header row in the middle or at the start adds nothing, not even a line break
        assert_eq!(sel((0, 0), (1, 2)).text(text_of), "fn");
        assert_eq!(sel((2, 0), (2, 0)).text(text_of), "", "nothing selected");
        // ending at the start of a row copies the line break before it
        assert_eq!(sel((1, 0), (2, 0)).text(text_of), "fn main() {\n");
        // an end past the row's end, as when dragging below the pane
        assert_eq!(sel((3, 0), (4, usize::MAX)).text(text_of), "\n}");
    }

    #[test]
    fn columns_count_a_tab_as_four_and_copy_keeps_the_tab() {
        assert_eq!(byte_at("\tlet", 0), 0);
        assert_eq!(byte_at("\tlet", 2), 1, "a column inside the tab takes the tab");
        assert_eq!(byte_at("\tlet", 4), 1);
        assert_eq!(byte_at("\tlet", 5), 2);
        assert_eq!(byte_at("é!", 1), 2, "columns are characters, not bytes");
        assert_eq!(byte_at("ab", 99), 2);
        assert_eq!(sel((2, 4), (2, 7)).text(text_of), "let");
        assert_eq!(sel((2, 1), (2, 7)).text(text_of), "let", "the tab's columns after its start");
        assert_eq!(sel((2, 0), (2, 7)).text(text_of), "\tlet");
    }

    #[test]
    fn cols_of_each_row_for_painting() {
        let s = sel((1, 3), (3, 0));
        assert_eq!(s.cols(0, 0, 10), None, "before the selection");
        assert_eq!(s.cols(0, 1, 11), Some((3..11, true)));
        assert_eq!(s.cols(0, 2, 14), Some((0..14, true)));
        assert_eq!(s.cols(0, 3, 5), None, "ends at the start of the row");
        assert_eq!(s.cols(1, 1, 11), None, "the other side");
        assert_eq!(sel((2, 0), (3, 2)).cols(0, 3, 0), None, "an empty last row has nothing to paint");
        assert_eq!(sel((2, 0), (4, 2)).cols(0, 3, 0), Some((0..0, true)), "an empty row in between");
    }
}
