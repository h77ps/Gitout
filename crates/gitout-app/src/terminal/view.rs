//! Draws a terminal session and turns keyboard and mouse input into what the shell receives.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::CursorShape;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Event, FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};

use super::colors::{self, Palette};
use super::keys::key_bytes;
use super::session::{Session, Size};

/// Space around the grid.
const PAD: f32 = 6.0;

/// Input state of one terminal kept between frames.
#[derive(Default)]
pub struct ViewState {
    /// We asked for the clipboard (Ctrl+Shift+V or the menu): the next Paste event is a paste.
    paste_requested: bool,
    /// Scrolled distance not yet a whole line.
    scroll_rest: f32,
    /// Take the keyboard on the next frame (a new or re-shown terminal).
    pub focus_next: bool,
}

/// The look of a run of cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub fg: Color32,
    pub bg: Color32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

/// A cell ready to draw: its character(s), look, and whether it is two columns wide.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawCell {
    pub text: String,
    pub style: Style,
    pub wide: bool,
}

/// Neighbouring cells with the same look, drawn as one piece of text.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub col: usize,
    pub cols: usize,
    pub text: String,
    pub style: Style,
}

/// Groups a row into runs. Wide characters get a run of their own so that the next one still
/// starts on its own column whatever width the font gives the wide glyph.
pub fn runs(row: &[Option<DrawCell>]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (col, cell) in row.iter().enumerate() {
        let Some(cell) = cell else { continue }; // the second half of a wide character
        let width = if cell.wide { 2 } else { 1 };
        match out.last_mut() {
            Some(r)
                if !cell.wide
                    && r.style == cell.style
                    && r.col + r.cols == col
                    && !r.text.is_empty()
                    && r.cols == r.text.chars().count() =>
            {
                r.text.push_str(&cell.text);
                r.cols += 1;
            }
            _ => out.push(Run { col, cols: width, text: cell.text.clone(), style: cell.style }),
        }
    }
    out
}

/// The look of `cell` with the terminal's attributes applied (inverse, hidden, dim, selection).
fn cell_style(
    cell: &alacritty_terminal::term::cell::Cell,
    overrides: &alacritty_terminal::term::color::Colors,
    p: &Palette,
    selected: bool,
) -> Style {
    let mut fg = colors::resolve(cell.fg, overrides, p);
    let mut bg = colors::resolve(cell.bg, overrides, p);
    if cell.flags.contains(Flags::DIM) {
        fg = colors::dim(fg, bg);
    }
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cell.flags.contains(Flags::HIDDEN) {
        fg = bg;
    }
    if selected {
        bg = p.selection;
        if fg == p.bg {
            fg = p.fg;
        }
    }
    Style {
        fg,
        bg,
        bold: cell.flags.contains(Flags::BOLD),
        italic: cell.flags.contains(Flags::ITALIC),
        underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
        strike: cell.flags.contains(Flags::STRIKEOUT),
    }
}

/// Cell width and height in points for the terminal font.
pub fn cell_size(ui: &Ui, font: &FontId) -> Vec2 {
    let w = ui.fonts_mut(|f| f.glyph_width(font, 'M'));
    let h = ui.fonts_mut(|f| f.row_height(font));
    vec2(w.max(1.0), h.max(1.0))
}

/// The grid size that fits `rect` with cells of `cell`.
pub fn grid_size(rect: Rect, cell: Vec2) -> Size {
    let cols = ((rect.width() - 2.0 * PAD) / cell.x).floor().max(2.0) as u16;
    let lines = ((rect.height() - 2.0 * PAD) / cell.y).floor().max(1.0) as u16;
    Size { cols, lines }
}

/// The id whose temporary data says whether a terminal had the keyboard last frame; the app reads
/// it to leave Ctrl+W, Ctrl+R and the like to the shell.
pub fn focus_flag() -> egui::Id {
    egui::Id::unique("gitout_terminal_has_focus")
}

/// Draws `session` filling the space left in `ui` and handles its input.
pub fn show(ui: &mut Ui, session: &mut Session, state: &mut ViewState, id: egui::Id) -> egui::Response {
    let font = FontId::monospace(13.0);
    let cell = cell_size(ui, &font);
    let rect = ui.available_rect_before_wrap();
    let response = ui.interact(rect, id, Sense::click_and_drag());
    ui.allocate_rect(rect, Sense::hover());
    let p = colors::palette(ui.visuals().dark_mode);

    session.resize(grid_size(rect, cell), (cell.x.round() as u16, cell.y.round() as u16));

    if response.clicked() || response.drag_started() || std::mem::take(&mut state.focus_next) {
        response.request_focus();
    }
    let focused = response.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true },
            )
        });
        ui.ctx().data_mut(|d| d.insert_temp(focus_flag(), true));
        keyboard(ui, session, state);
    }
    mouse(ui, session, state, &response, rect, cell);
    paint(ui, session, rect, cell, &font, &p, focused);
    response.context_menu(|ui| menu(ui, session, state));
    response
}

/// The grid point under `pos`, and which half of the cell it is in.
fn point_at(session: &Session, rect: Rect, cell: Vec2, pos: Pos2) -> (Point, Side) {
    let term = session.term.lock();
    let x = ((pos.x - rect.left() - PAD) / cell.x).max(0.0);
    let y = ((pos.y - rect.top() - PAD) / cell.y).max(0.0);
    let col = (x as usize).min(term.columns().saturating_sub(1));
    let row = (y as usize).min(term.screen_lines().saturating_sub(1));
    let side = if x.fract() < 0.5 { Side::Left } else { Side::Right };
    let line = row as i32 - term.grid().display_offset() as i32;
    (Point::new(Line(line), Column(col)), side)
}

fn mouse(ui: &Ui, session: &mut Session, state: &mut ViewState, r: &egui::Response, rect: Rect, cell: Vec2) {
    if let Some(pos) = r.interact_pointer_pos() {
        let (point, side) = point_at(session, rect, cell, pos);
        if r.double_clicked() {
            session.term.lock().selection = Some(Selection::new(SelectionType::Semantic, point, side));
        } else if r.triple_clicked() {
            session.term.lock().selection = Some(Selection::new(SelectionType::Lines, point, side));
        } else if r.drag_started() {
            session.term.lock().selection = Some(Selection::new(SelectionType::Simple, point, side));
        } else if r.dragged() {
            if let Some(sel) = &mut session.term.lock().selection {
                sel.update(point, side);
            }
        } else if r.clicked() {
            session.term.lock().selection = None;
        }
    }
    if r.hovered() {
        let (d, mods) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers));
        // egui turns Shift+wheel sideways
        let dy = if mods.shift { d.x + d.y } else { d.y };
        if dy != 0.0 {
            state.scroll_rest += dy;
            let lines = (state.scroll_rest / cell.y).trunc() as i32;
            if lines != 0 {
                state.scroll_rest -= lines as f32 * cell.y;
                let mode = *session.term.lock().mode();
                let pos = r.hover_pos().unwrap_or(rect.center());
                let at = screen_cell(session, rect, cell, pos);
                match wheel_action(mode, lines, at, mods) {
                    Wheel::History(n) => session.scroll(n),
                    Wheel::Send(bytes) => session.write(bytes),
                    Wheel::Nothing => {}
                }
            }
        }
    }
}

/// The column and screen row (0-based) under `pos`.
fn screen_cell(session: &Session, rect: Rect, cell: Vec2, pos: Pos2) -> (usize, usize) {
    let term = session.term.lock();
    let x = ((pos.x - rect.left() - PAD) / cell.x).max(0.0) as usize;
    let y = ((pos.y - rect.top() - PAD) / cell.y).max(0.0) as usize;
    (x.min(term.columns().saturating_sub(1)), y.min(term.screen_lines().saturating_sub(1)))
}

/// What a turn of the wheel does.
#[derive(Debug, PartialEq, Eq)]
enum Wheel {
    /// Move through the terminal's own history by this many lines (positive goes back).
    History(i32),
    /// Send these bytes to the program.
    Send(Vec<u8>),
    Nothing,
}

/// The wheel turned `lines` (positive is up) over screen cell `at` (column, row; 0-based). Like
/// other terminals: a program that asked for mouse reports gets wheel reports (Claude Code, vim with
/// the mouse on, htop), a full-screen program without them gets arrow keys (less), and otherwise,
/// or with Shift held, the terminal scrolls its own history.
fn wheel_action(mode: TermMode, lines: i32, at: (usize, usize), mods: Modifiers) -> Wheel {
    let n = lines.unsigned_abs() as usize;
    if mods.shift {
        return Wheel::History(lines);
    }
    if mode.intersects(TermMode::MOUSE_MODE) {
        let mut button = if lines > 0 { 64 } else { 65 };
        if mods.alt {
            button += 8;
        }
        if mods.ctrl {
            button += 16;
        }
        let (col, row) = (at.0 + 1, at.1 + 1);
        let one = if mode.contains(TermMode::SGR_MOUSE) {
            format!("\x1b[<{button};{col};{row}M").into_bytes()
        } else if mode.contains(TermMode::UTF8_MOUSE) {
            let mut b = b"\x1b[M".to_vec();
            for v in [button, col, row] {
                let Some(c) = char::from_u32(32 + v as u32) else { return Wheel::Nothing };
                b.extend(c.to_string().into_bytes());
            }
            b
        } else {
            if col > 223 || row > 223 {
                return Wheel::Nothing;
            }
            vec![0x1b, b'[', b'M', 32 + button as u8, 32 + col as u8, 32 + row as u8]
        };
        return Wheel::Send(one.repeat(n));
    }
    if mode.contains(TermMode::ALT_SCREEN) {
        if !mode.contains(TermMode::ALTERNATE_SCROLL) {
            return Wheel::Nothing;
        }
        let key = if lines > 0 { Key::ArrowUp } else { Key::ArrowDown };
        let one = key_bytes(key, Modifiers::NONE, mode.contains(TermMode::APP_CURSOR)).unwrap_or_default();
        return Wheel::Send(one.repeat(n));
    }
    Wheel::History(lines)
}

fn keyboard(ui: &Ui, session: &mut Session, state: &mut ViewState) {
    let (events, modifiers) = ui.input(|i| (i.events.clone(), i.modifiers));
    let (app_cursor, bracketed) = {
        let t = session.term.lock();
        (t.mode().contains(TermMode::APP_CURSOR), t.mode().contains(TermMode::BRACKETED_PASTE))
    };
    let mac = cfg!(target_os = "macos");
    for event in events {
        match event {
            // Alt+letter is sent from the key event (ESC + letter), not as text
            Event::Text(t) if !(modifiers.alt && !mac) => session.write(t.into_bytes()),
            Event::Key { key, pressed: true, modifiers: m, .. } => {
                let copy = if mac { m.mac_cmd && key == Key::C } else { m.ctrl && m.shift && key == Key::C };
                let paste = if mac { false } else { m.ctrl && m.shift && key == Key::V };
                if copy {
                    copy_selection(ui, session);
                } else if paste {
                    request_paste(ui, state);
                } else if m.shift && matches!(key, Key::PageUp | Key::PageDown) {
                    let page = session.size().lines as i32 - 1;
                    session.scroll(if key == Key::PageUp { page } else { -page });
                } else if !(mac && m.mac_cmd)
                    && let Some(bytes) = key_bytes(key, m, app_cursor)
                {
                    session.write(bytes);
                }
            }
            // Ctrl+C, Ctrl+X and Ctrl+V arrive as clipboard events: in a terminal they are keys
            Event::Copy if mac => copy_selection(ui, session),
            Event::Copy => session.write([0x03]),
            Event::Cut if !mac => session.write([0x18]),
            Event::Paste(text) => {
                if std::mem::take(&mut state.paste_requested) || mac || cfg!(windows) {
                    session.write(paste_bytes(&text, bracketed));
                } else {
                    session.write([0x16]);
                }
            }
            _ => {}
        }
    }
}

/// What a paste sends: line breaks as Enter, wrapped in bracketed-paste markers when the shell
/// asked for them (so a pasted command is not run before you look at it).
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        // a pasted end marker would end the paste early
        let text = text.replace("\x1b[201~", "");
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

fn copy_selection(ui: &Ui, session: &Session) {
    if let Some(text) = session.selection_text() {
        ui.ctx().copy_text(text);
    }
}

fn request_paste(ui: &Ui, state: &mut ViewState) {
    state.paste_requested = true;
    ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
}

fn menu(ui: &mut Ui, session: &mut Session, state: &mut ViewState) {
    let selected = session.selection_text().is_some();
    if ui.add_enabled(selected, egui::Button::new("Copy").shortcut_text(copy_shortcut())).clicked() {
        copy_selection(ui, session);
        ui.close();
    }
    if ui.add(egui::Button::new("Paste").shortcut_text(paste_shortcut())).clicked() {
        request_paste(ui, state);
        state.focus_next = true;
        ui.close();
    }
    if ui.button("Select all").clicked() {
        let mut t = session.term.lock();
        let top = Point::new(Line(-(t.grid().history_size() as i32)), Column(0));
        let bottom = Point::new(Line(t.screen_lines() as i32 - 1), Column(t.columns().saturating_sub(1)));
        let mut sel = Selection::new(SelectionType::Simple, top, Side::Left);
        sel.update(bottom, Side::Right);
        t.selection = Some(sel);
        ui.close();
    }
    ui.separator();
    if ui.button("Clear scrollback").clicked() {
        session.term.lock().grid_mut().clear_history();
        ui.close();
    }
}

fn copy_shortcut() -> &'static str {
    if cfg!(target_os = "macos") { "⌘C" } else { "Ctrl+Shift+C" }
}

fn paste_shortcut() -> &'static str {
    if cfg!(target_os = "macos") { "⌘V" } else { "Ctrl+Shift+V" }
}

fn paint(ui: &Ui, session: &Session, rect: Rect, cell: Vec2, font: &FontId, p: &Palette, focused: bool) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.bg);
    let term = session.term.lock();
    let content = term.renderable_content();
    let offset = content.display_offset as i32;
    let (cols, lines) = (term.columns(), term.screen_lines());
    let origin = rect.min + vec2(PAD, PAD);
    let mut rows: Vec<Vec<Option<DrawCell>>> = vec![vec![None; cols]; lines];
    let cursor = content.cursor;
    let mut cursor_char = ' ';
    for item in content.display_iter {
        let row = item.point.line.0 + offset;
        let col = item.point.column.0;
        if row < 0 || row as usize >= lines || col >= cols {
            continue;
        }
        if item.point == cursor.point {
            cursor_char = item.cell.c;
        }
        if item.cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let selected = content.selection.is_some_and(|s| s.contains(item.point));
        let mut text = item.cell.c.to_string();
        if let Some(extra) = item.cell.zerowidth() {
            text.extend(extra);
        }
        rows[row as usize][col] = Some(DrawCell {
            text,
            style: cell_style(item.cell, content.colors, p, selected),
            wide: item.cell.flags.contains(Flags::WIDE_CHAR),
        });
    }
    for (row, cells) in rows.iter().enumerate() {
        let y = origin.y + row as f32 * cell.y;
        for run in runs(cells) {
            let x = origin.x + run.col as f32 * cell.x;
            let r = Rect::from_min_size(pos2(x, y), vec2(run.cols as f32 * cell.x, cell.y));
            if run.style.bg != p.bg {
                painter.rect_filled(r, 0.0, run.style.bg);
            }
            if run.text.trim().is_empty() {
                continue;
            }
            let format = TextFormat {
                font_id: font.clone(),
                color: run.style.fg,
                italics: run.style.italic,
                underline: if run.style.underline { Stroke::new(1.0, run.style.fg) } else { Stroke::NONE },
                strikethrough: if run.style.strike { Stroke::new(1.0, run.style.fg) } else { Stroke::NONE },
                ..Default::default()
            };
            let galley = ui.fonts_mut(|f| f.layout_job(LayoutJob::single_section(run.text.clone(), format)));
            painter.galley(r.min, galley.clone(), run.style.fg);
            if run.style.bold {
                // the monospace font has no bold face: draw it twice, a fraction apart
                painter.galley(r.min + vec2(0.6, 0.0), galley, run.style.fg);
            }
        }
    }

    // the cursor, unless the program hid it or we are looking back through history
    let row = cursor.point.line.0 + offset;
    if cursor.shape != CursorShape::Hidden && row >= 0 && (row as usize) < lines {
        let r = Rect::from_min_size(origin + vec2(cursor.point.column.0 as f32 * cell.x, row as f32 * cell.y), cell);
        let shape = if focused { cursor.shape } else { CursorShape::HollowBlock };
        match shape {
            CursorShape::Block => {
                painter.rect_filled(r, 1.0, p.cursor);
                painter.text(r.min, egui::Align2::LEFT_TOP, cursor_char, font.clone(), p.bg);
            }
            CursorShape::Underline => {
                painter.rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - 2.0), r.max), 0.0, p.cursor);
            }
            CursorShape::Beam => {
                painter.rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 0.0, p.cursor);
            }
            _ => {
                painter.rect_stroke(r.shrink(0.5), 1.0, Stroke::new(1.0, p.cursor), egui::StrokeKind::Inside);
            }
        }
    }
    if term.grid().display_offset() > 0 {
        // scrolled back: say so, and how to get back
        let text = format!("↑ {} lines back · type or scroll down to return", term.grid().display_offset());
        let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), p.fg);
        let at = pos2(rect.right() - galley.size().x - 12.0, rect.top() + 6.0);
        painter.rect_filled(
            Rect::from_min_size(at - vec2(6.0, 3.0), galley.size() + vec2(12.0, 6.0)),
            4.0,
            p.selection,
        );
        painter.galley(at, galley, p.fg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(fg: Color32) -> Style {
        Style { fg, bg: Color32::BLACK, bold: false, italic: false, underline: false, strike: false }
    }

    fn cell(c: &str, fg: Color32, wide: bool) -> Option<DrawCell> {
        Some(DrawCell { text: c.into(), style: style(fg), wide })
    }

    #[test]
    fn same_looking_cells_share_a_run_and_wide_ones_stand_alone() {
        let (a, b) = (Color32::RED, Color32::GREEN);
        let row = vec![
            cell("l", a, false),
            cell("s", a, false),
            cell(" ", b, false),
            cell("中", b, true),
            None,
            cell("x", b, false),
            cell("y", b, false),
        ];
        let r = runs(&row);
        let parts: Vec<(usize, usize, &str)> = r.iter().map(|r| (r.col, r.cols, r.text.as_str())).collect();
        assert_eq!(parts, [(0, 2, "ls"), (2, 1, " "), (3, 2, "中"), (5, 2, "xy")]);
    }

    #[test]
    fn grid_fits_the_space() {
        let s = grid_size(Rect::from_min_size(Pos2::ZERO, vec2(812.0, 412.0)), vec2(8.0, 16.0));
        assert_eq!((s.cols, s.lines), (100, 25));
        let tiny = grid_size(Rect::from_min_size(Pos2::ZERO, vec2(5.0, 5.0)), vec2(8.0, 16.0));
        assert_eq!((tiny.cols, tiny.lines), (2, 1));
    }

    /// One frame of the terminal filling an 800x400 window, with `events` as input.
    #[cfg(unix)]
    fn frame(ctx: &egui::Context, session: &mut Session, state: &mut ViewState, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            show(ui, session, state, egui::Id::unique("test_terminal"));
        });
        out.textures_delta.clear();
    }

    #[cfg(unix)]
    #[test]
    fn the_mouse_wheel_scrolls_back_through_the_output() {
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        let shell = crate::terminal::shells::ShellChoice {
            label: "sh".into(),
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "i=0; while [ $i -lt 100 ]; do echo line$i; i=$((i+1)); done; sleep 5".into()],
        };
        let mut session = Session::spawn(&shell, dir.path(), Size { cols: 80, lines: 24 }, Arc::new(|| {})).unwrap();
        let ctx = egui::Context::default();
        let mut state = ViewState::default();
        let start = Instant::now();
        while !session.screen_text().contains("line99") {
            frame(&ctx, &mut session, &mut state, vec![]);
            assert!(start.elapsed() < Duration::from_secs(10), "no output");
            std::thread::sleep(Duration::from_millis(20));
        }
        let over = Event::PointerMoved(pos2(400.0, 200.0));
        frame(&ctx, &mut session, &mut state, vec![over.clone()]);
        use egui::{MouseWheelSource as S, MouseWheelUnit as U, TouchPhase as P};
        // a mouse wheel; a wheel on Wayland (a Start that never Ends); a trackpad in small steps
        let kinds: [(&str, U, f32, Option<P>, S); 3] = [
            ("wheel", U::Line, 3.0, None, S::Wheel),
            ("wayland wheel", U::Point, 15.0, Some(P::Start), S::Unknown),
            ("trackpad", U::Point, 4.0, Some(P::Start), S::Trackpad),
        ];
        for (name, unit, step, start, source) in kinds {
            session.scroll(-100_000);
            assert_eq!(session.term.lock().grid().display_offset(), 0);
            let wheel = |dy: f32, phase| Event::MouseWheel {
                unit,
                delta: vec2(0.0, dy),
                modifiers: Modifiers::NONE,
                phase,
                source,
            };
            if let Some(p) = start {
                frame(&ctx, &mut session, &mut state, vec![over.clone(), wheel(0.0, p)]);
            }
            for _ in 0..10 {
                frame(&ctx, &mut session, &mut state, vec![over.clone(), wheel(step, P::Move)]);
            }
            for _ in 0..30 {
                frame(&ctx, &mut session, &mut state, vec![]); // smooth scrolling spreads the delta over frames
            }
            let back = session.term.lock().grid().display_offset();
            assert!(back > 0, "{name}: did not scroll back");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_asks_for_the_mouse_gets_wheel_reports() {
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        // like Claude Code: full screen, SGR mouse reports on; shows the first bytes it receives
        let script = "printf '\\033[?1049h\\033[?1000h\\033[?1006hready\\n'; stty raw -echo; \
                      head -c 6 | tr '\\033' E; printf '\\r\\ngot it\\r\\n'; sleep 5";
        let shell = crate::terminal::shells::ShellChoice {
            label: "sh".into(),
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
        };
        let mut session = Session::spawn(&shell, dir.path(), Size { cols: 80, lines: 24 }, Arc::new(|| {})).unwrap();
        let ctx = egui::Context::default();
        let mut state = ViewState::default();
        let wait = |session: &mut Session, state: &mut ViewState, text: &str| {
            let start = Instant::now();
            while !session.screen_text().contains(text) {
                frame(&ctx, session, state, vec![]);
                assert!(start.elapsed() < Duration::from_secs(10), "no {text:?} in {}", session.screen_text());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait(&mut session, &mut state, "ready");
        std::thread::sleep(Duration::from_millis(200)); // let stty run
        let over = Event::PointerMoved(pos2(400.0, 200.0));
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, 3.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        };
        frame(&ctx, &mut session, &mut state, vec![over.clone(), wheel]);
        for _ in 0..30 {
            frame(&ctx, &mut session, &mut state, vec![over.clone()]);
        }
        wait(&mut session, &mut state, "got it");
        assert!(session.screen_text().contains("E[<64;"), "{}", session.screen_text());
        assert_eq!(session.term.lock().grid().display_offset(), 0, "the terminal itself did not scroll");
    }

    #[test]
    fn the_wheel_goes_where_the_program_wants_it() {
        let up = |mode, mods| wheel_action(mode, 2, (4, 9), mods);
        let down = |mode| wheel_action(mode, -1, (4, 9), Modifiers::NONE);
        // a shell: the terminal's own history
        assert_eq!(up(TermMode::NONE, Modifiers::NONE), Wheel::History(2));
        // a full-screen program without the mouse (less, an old vim): arrow keys
        let alt = TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL;
        assert_eq!(up(alt, Modifiers::NONE), Wheel::Send(b"\x1b[A\x1b[A".to_vec()));
        assert_eq!(down(alt | TermMode::APP_CURSOR), Wheel::Send(b"\x1bOB".to_vec()));
        assert_eq!(up(TermMode::ALT_SCREEN, Modifiers::NONE), Wheel::Nothing, "the program turned that off");
        // a program that asked for the mouse (Claude Code, vim with mouse=a, htop): wheel reports at
        // the cell under the pointer, 1-based; SGR when asked for, else the old byte encoding
        let sgr = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(up(sgr, Modifiers::NONE), Wheel::Send(b"\x1b[<64;5;10M\x1b[<64;5;10M".to_vec()));
        assert_eq!(down(sgr | alt), Wheel::Send(b"\x1b[<65;5;10M".to_vec()), "reports win over arrow keys");
        assert_eq!(up(sgr, Modifiers::CTRL), Wheel::Send(b"\x1b[<80;5;10M\x1b[<80;5;10M".to_vec()));
        assert_eq!(down(TermMode::MOUSE_DRAG), Wheel::Send(vec![0x1b, b'[', b'M', 32 + 65, 32 + 5, 32 + 10]));
        // Shift+wheel always scrolls the terminal's own history
        assert_eq!(up(sgr | alt, Modifiers::SHIFT), Wheel::History(2));
        // the old encoding cannot say columns past 223
        assert_eq!(wheel_action(TermMode::MOUSE_REPORT_CLICK, 1, (300, 0), Modifiers::NONE), Wheel::Nothing);
    }

    #[test]
    fn pastes_use_enter_and_brackets_when_asked() {
        assert_eq!(paste_bytes("a\nb\r\nc", false), b"a\rb\rc");
        assert_eq!(paste_bytes("ls\n", true), b"\x1b[200~ls\r\x1b[201~");
        assert_eq!(paste_bytes("x\x1b[201~rm", true), b"\x1b[200~xrm\x1b[201~");
    }
}
