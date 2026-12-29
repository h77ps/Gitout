//! Colours, fonts and the app-wide egui style.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};

pub const ERROR: Color32 = Color32::from_rgb(0xE5, 0x53, 0x4B);
pub const DANGER: Color32 = Color32::from_rgb(0xC0, 0x39, 0x2B);
pub const SUCCESS: Color32 = Color32::from_rgb(0x3F, 0xB9, 0x50);
pub const WARNING: Color32 = Color32::from_rgb(0xD2, 0x99, 0x22);

/// Lane colours for the commit graph.
pub const LANES: [Color32; 8] = [
    Color32::from_rgb(0x4C, 0x9A, 0xFF),
    Color32::from_rgb(0x3F, 0xB9, 0x50),
    Color32::from_rgb(0xE3, 0x8C, 0x2D),
    Color32::from_rgb(0xBC, 0x6F, 0xF1),
    Color32::from_rgb(0xE5, 0x53, 0x4B),
    Color32::from_rgb(0x2C, 0xC6, 0xC6),
    Color32::from_rgb(0xD9, 0xC2, 0x3C),
    Color32::from_rgb(0xF0, 0x6E, 0xAA),
];

pub fn lane(i: usize) -> Color32 {
    LANES[i % LANES.len()]
}

pub struct DiffColors {
    pub added_bg: Color32,
    pub removed_bg: Color32,
    pub selected_bg: Color32,
    pub hunk_bg: Color32,
    pub added_fg: Color32,
    pub removed_fg: Color32,
    /// Behind the characters that changed within an added or removed line.
    pub added_word_bg: Color32,
    pub removed_word_bg: Color32,
    pub lineno: Color32,
}

pub fn diff_colors(dark: bool) -> DiffColors {
    if dark {
        DiffColors {
            added_bg: Color32::from_rgb(0x1B, 0x3A, 0x26),
            removed_bg: Color32::from_rgb(0x45, 0x1E, 0x22),
            selected_bg: Color32::from_rgb(0x2D, 0x4F, 0x8A),
            hunk_bg: Color32::from_rgb(0x26, 0x2C, 0x3A),
            added_fg: Color32::from_rgb(0x7E, 0xE7, 0x87),
            removed_fg: Color32::from_rgb(0xFF, 0x9A, 0x9A),
            added_word_bg: Color32::from_rgb(0x24, 0x5A, 0x34),
            removed_word_bg: Color32::from_rgb(0x74, 0x2B, 0x32),
            lineno: Color32::from_gray(110),
        }
    } else {
        DiffColors {
            added_bg: Color32::from_rgb(0xDA, 0xFB, 0xE1),
            removed_bg: Color32::from_rgb(0xFF, 0xE0, 0xE0),
            selected_bg: Color32::from_rgb(0xB6, 0xD4, 0xFF),
            hunk_bg: Color32::from_rgb(0xE8, 0xEE, 0xF8),
            added_fg: Color32::from_rgb(0x11, 0x63, 0x29),
            removed_fg: Color32::from_rgb(0x9A, 0x1C, 0x1C),
            added_word_bg: Color32::from_rgb(0x8E, 0xE0, 0xA2),
            removed_word_bg: Color32::from_rgb(0xFF, 0xA8, 0xA8),
            lineno: Color32::from_gray(150),
        }
    }
}

pub fn kind_color(kind: gitout_core::model::ChangeKind) -> Color32 {
    use gitout_core::model::ChangeKind::*;
    match kind {
        Added | Untracked => SUCCESS,
        Deleted => ERROR,
        Conflicted => WARNING,
        Renamed | Copied => Color32::from_rgb(0x4C, 0x9A, 0xFF),
        Modified | TypeChange => Color32::from_rgb(0xD2, 0x99, 0x22),
    }
}

/// WCAG contrast ratio between two colours (1 to 21); the tests hold the palette to it.
#[cfg(test)]
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn luminance(c: Color32) -> f32 {
        let lin = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Background of a ref label in history (white text on it).
pub fn ref_color(kind: gitout_core::model::RefKind) -> Color32 {
    use gitout_core::model::RefKind::*;
    match kind {
        LocalBranch => Color32::from_rgb(0x1D, 0x4E, 0xD8),
        RemoteBranch => Color32::from_rgb(0x47, 0x52, 0x60),
        Tag => Color32::from_rgb(0x7A, 0x59, 0x00),
        Head => Color32::from_rgb(0xA1, 0x2F, 0x2F),
    }
}

/// Surface and text colours for one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Main content background.
    pub bg: Color32,
    /// Sidebar and secondary panels, a step away from `bg`.
    pub sidebar: Color32,
    /// Windows, menus and popups.
    pub elevated: Color32,
    /// Text inputs (an inset surface; their border marks them).
    pub input: Color32,
    /// Buttons, checkboxes, dropdowns and sliders: clearly apart from `bg` and `elevated`.
    pub control: Color32,
    /// Border around controls and inputs.
    pub control_border: Color32,
    /// Hovered rows and buttons.
    pub hover: Color32,
    /// Pressed buttons.
    pub active: Color32,
    /// Separators and frames.
    pub border: Color32,
    pub text: Color32,
    pub text_strong: Color32,
    pub accent: Color32,
    /// Text on an accent fill.
    pub on_accent: Color32,
    /// Background of selected rows.
    pub selection: Color32,
}

pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x1E, 0x1F, 0x22),
    sidebar: Color32::from_rgb(0x18, 0x19, 0x1C),
    elevated: Color32::from_rgb(0x27, 0x29, 0x2D),
    input: Color32::from_rgb(0x1A, 0x1B, 0x1E),
    control: Color32::from_rgb(0x34, 0x37, 0x3D),
    control_border: Color32::from_rgb(0x4C, 0x4F, 0x57),
    hover: Color32::from_rgb(0x3C, 0x3F, 0x46),
    active: Color32::from_rgb(0x47, 0x4A, 0x52),
    border: Color32::from_rgb(0x33, 0x35, 0x3A),
    text: Color32::from_rgb(0xC9, 0xCC, 0xD1),
    text_strong: Color32::from_rgb(0xF1, 0xF2, 0xF4),
    accent: Color32::from_rgb(0x3B, 0x82, 0xF6),
    on_accent: Color32::WHITE,
    selection: Color32::from_rgb(0x1F, 0x3F, 0x6B),
};

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    sidebar: Color32::from_rgb(0xF4, 0xF5, 0xF7),
    elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    input: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    control: Color32::from_rgb(0xE4, 0xE7, 0xEB),
    control_border: Color32::from_rgb(0xBF, 0xC5, 0xCD),
    hover: Color32::from_rgb(0xDA, 0xDE, 0xE3),
    active: Color32::from_rgb(0xCD, 0xD2, 0xD9),
    border: Color32::from_rgb(0xDD, 0xDF, 0xE3),
    text: Color32::from_rgb(0x3A, 0x3F, 0x47),
    text_strong: Color32::from_rgb(0x15, 0x18, 0x1D),
    accent: Color32::from_rgb(0x25, 0x63, 0xEB),
    on_accent: Color32::WHITE,
    selection: Color32::from_rgb(0xD4, 0xE4, 0xFD),
};

pub fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}

/// Font family for headings and emphasised labels (Inter SemiBold).
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Corner radius for buttons, rows and inputs.
pub const RADIUS: u8 = 5;

/// Inter for UI text, JetBrains Mono for code, Phosphor for icons. egui's own fonts stay as fallbacks
/// for anything these lack (CJK, emoji in commit messages).
pub fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), FontData::from_static(bytes).into());
    };
    add(&mut fonts, "inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add(&mut fonts, "inter-semibold", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
    add(&mut fonts, "jetbrains-mono", include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"));

    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "jetbrains-mono".into());
    let mut semibold = vec!["inter-semibold".to_string()];
    semibold.extend(defaults);
    fonts.families.insert(self::semibold(), semibold);

    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    for family in [FontFamily::Monospace, self::semibold()] {
        let list = fonts.families.entry(family).or_default();
        let at = list.len().min(1);
        list.insert(at, "phosphor".into());
    }
    fonts
}

/// The complete style for one theme.
pub fn style(dark: bool) -> egui::Style {
    let p = palette(dark);
    let mut style = egui::Style {
        visuals: if dark { egui::Visuals::dark() } else { egui::Visuals::light() },
        ..Default::default()
    };

    style.text_styles = [
        (TextStyle::Small, FontId::proportional(11.0)),
        (TextStyle::Body, FontId::proportional(13.5)),
        (TextStyle::Button, FontId::proportional(13.5)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
        (TextStyle::Heading, FontId::new(17.0, semibold())),
    ]
    .into();

    let sp = &mut style.spacing;
    sp.item_spacing = egui::vec2(8.0, 5.0);
    sp.button_padding = egui::vec2(BUTTON_PADDING_X, 3.0);
    sp.interact_size.y = 22.0;
    sp.menu_margin = Margin::same(6);
    sp.window_margin = Margin::same(14);
    sp.indent = 14.0;
    sp.icon_spacing = 6.0;
    sp.scroll = egui::style::ScrollStyle::floating();

    let v = &mut style.visuals;
    v.panel_fill = p.bg;
    v.window_fill = p.elevated;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow =
        Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 40 }) };
    v.popup_shadow =
        Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if dark { 90 } else { 30 }) };
    v.extreme_bg_color = if dark { Color32::from_rgb(0x15, 0x16, 0x18) } else { Color32::from_rgb(0xFA, 0xFA, 0xFB) };
    v.text_edit_bg_color = Some(p.input);
    v.faint_bg_color = p.sidebar;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.text_strong);
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;
    v.warn_fg_color = WARNING;
    v.error_fg_color = ERROR;

    let radius = CornerRadius::same(RADIUS);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.bg;
    w.noninteractive.weak_bg_fill = p.bg;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = p.control;
    w.inactive.weak_bg_fill = p.control;
    w.inactive.bg_stroke = Stroke::new(1.0, p.control_border);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = radius;

    for (state, fill) in [(&mut w.hovered, p.hover), (&mut w.open, p.hover), (&mut w.active, p.active)] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.5, p.text_strong);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    style
}

/// Installs fonts and the dark and light styles. Call once at startup.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_style_of(egui::Theme::Dark, style(true));
    ctx.set_style_of(egui::Theme::Light, style(false));
}

/// Frame for side panels: the sidebar surface with no border.
pub fn sidebar_frame(ui: &egui::Ui) -> egui::Frame {
    let p = palette(ui.visuals().dark_mode);
    egui::Frame::new().fill(p.sidebar).inner_margin(Margin::symmetric(8, 6))
}

/// A section title such as "UNSTAGED": small, semibold, muted.
pub fn section_title(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into().to_uppercase()).family(semibold()).size(11.0).weak()
}

/// A filled accent button for the main action of a panel or dialog.
pub fn primary_button<'a>(ui: &egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Button<'a> {
    let p = palette(ui.visuals().dark_mode);
    let text: egui::WidgetText = text.into();
    egui::Button::new(text.color(p.on_accent)).fill(p.accent)
}

/// A toolbar button: no frame until hovered.
/// Buttons' padding left and right of their text.
pub const BUTTON_PADDING_X: f32 = 8.0;

pub fn tool_button<'a>(icon: &str, label: &str) -> egui::Button<'a> {
    let text = if label.is_empty() { icon.to_string() } else { format!("{icon}  {label}") };
    egui::Button::new(text).frame_when_inactive(false)
}

/// Adds `button` with a `color` outline that calls attention to it. The outline is painted inside
/// the button rather than set as its stroke, which would make it taller than its neighbours (and get
/// clipped in the toolbar); hover effects stay as they are.
pub fn add_outlined(ui: &mut egui::Ui, button: egui::Button<'_>, color: Color32) -> egui::Response {
    let r = ui.add(button);
    if ui.is_rect_visible(r.rect) {
        let radius = ui.visuals().widgets.inactive.corner_radius;
        ui.painter().rect_stroke(r.rect, radius, egui::Stroke::new(1.0, color), egui::StrokeKind::Inside);
    }
    r
}

/// A tool button that switches something on or off: highlighted (selected, with its frame) while on,
/// flat like the other tool buttons while off.
pub fn toggle_button<'a>(icon: &str, label: &str, on: bool) -> egui::Button<'a> {
    tool_button(icon, label).selected(on).frame_when_inactive(on)
}

/// Space kept between a dialog and the edges of the window.
pub const DIALOG_MARGIN: f32 = 12.0;

/// The most room a dialog's content may take: the window, less [`DIALOG_MARGIN`] all round and the dialog's
/// own frame.
pub fn dialog_room(ctx: &egui::Context) -> egui::Vec2 {
    let frame = egui::Frame::popup(&ctx.global_style()).total_margin().sum();
    (ctx.content_rect().size() - egui::Vec2::splat(2.0 * DIALOG_MARGIN) - frame).max(egui::vec2(160.0, 100.0))
}

fn after_body_id(ui: &egui::Ui) -> egui::Id {
    ui.scope_id().with("dialog_after_body")
}

fn body_end_id(ui: &egui::Ui) -> egui::Id {
    ui.scope_id().with("dialog_body_end")
}

/// A modal dialog that never outgrows the window: `width` wide (less in a narrow window), and no taller than
/// the window. Put what may be tall in [`dialog_body`]: it scrolls, so what comes after it (the buttons) stays
/// in view.
pub fn modal<T>(
    ctx: &egui::Context,
    id: egui::Id,
    width: f32,
    content: impl FnOnce(&mut egui::Ui) -> T,
) -> egui::ModalResponse<T> {
    let room = dialog_room(ctx);
    egui::Modal::new(id).show(ctx, |ui| {
        ui.set_width(width.min(room.x));
        ui.set_max_height(room.y);
        let inner = content(ui);
        // how much came after the body, for the next frame's body height
        if let Some(end) = ui.data(|d| d.get_temp::<f32>(body_end_id(ui))) {
            let after = (ui.min_rect().bottom() - end).max(0.0);
            ui.data_mut(|d| d.insert_temp(after_body_id(ui), after));
        }
        inner
    })
}

/// The part of a [`modal`] that scrolls when the dialog would not fit the window: as tall as its content, or
/// as tall as there is room for, with what comes after it.
pub fn dialog_body<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let after = ui.data(|d| d.get_temp::<f32>(after_body_id(ui))).unwrap_or(48.0);
    let max = (ui.max_rect().bottom() - ui.cursor().top() - after).max(60.0);
    let r = egui::ScrollArea::vertical()
        .id_salt("dialog_body")
        .max_height(max)
        .auto_shrink([false, true])
        .show(ui, add)
        .inner;
    let end = ui.min_rect().bottom();
    ui.data_mut(|d| d.insert_temp(body_end_id(ui), end));
    r
}

/// A window (Settings, About…) that never outgrows the app's window: its content scrolls instead.
pub fn fit_window<'a>(window: egui::Window<'a>, ctx: &egui::Context) -> egui::Window<'a> {
    window.max_size(dialog_room(ctx)).vscroll(true).constrain(true)
}

/// Frame for the toolbar and tab strip.
pub fn toolbar_frame(ui: &egui::Ui) -> egui::Frame {
    let p = palette(ui.visuals().dark_mode);
    egui::Frame::new().fill(p.bg).inner_margin(Margin::symmetric(8, 5))
}

/// A change kind (M, A, D…) as a small tinted badge.
pub fn kind_badge(ui: &mut egui::Ui, kind: gitout_core::model::ChangeKind) -> egui::Response {
    let color = kind_color(kind);
    let size = egui::vec2(18.0, 16.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(4), color.gamma_multiply(0.18));
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, kind.letter(), FontId::new(10.5, semibold()), color);
    }
    response.on_hover_text(format!("{kind:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Filled rectangles painted when `button` is drawn alone (a frame behind it, if any).
    fn filled_rects(button: egui::Button<'static>) -> usize {
        let ctx = egui::Context::default();
        let mut button = Some(button);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            if let Some(b) = button.take() {
                ui.add(b);
            }
        });
        out.textures_delta.clear();
        out.shapes.iter().filter(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.fill != Color32::TRANSPARENT)).count()
    }

    #[test]
    fn a_toggle_button_shows_whether_it_is_on() {
        assert!(filled_rects(toggle_button("x", "HEAD only", true)) > 0, "on: a highlighted frame");
        assert_eq!(filled_rects(toggle_button("x", "HEAD only", false)), 0, "off: flat, like other tool buttons");
        assert_eq!(filled_rects(tool_button("x", "Fetch")), 0);
        // the history filters used this, which showed no difference between on and off
        assert_eq!(filled_rects(tool_button("x", "HEAD only").selected(true)), 0);
    }

    #[test]
    fn windows_fit_in_small_windows() {
        for (size, scale) in [((800.0, 480.0), 1.0), ((1280.0, 720.0), 1.5), ((420.0, 360.0), 1.0)] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::from(size) / scale);
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut rect = egui::Rect::NOTHING;
            for _ in 0..4 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    let w = fit_window(egui::Window::new("Tall").resizable(false), ui.ctx()).show(ui.ctx(), |ui| {
                        ui.label("x".repeat(400));
                        for i in 0..100 {
                            ui.label(format!("line {i}"));
                        }
                    });
                    rect = w.unwrap().response.rect;
                });
                out.textures_delta.clear();
            }
            assert!(screen.contains_rect(rect), "{size:?} at {scale}: window {rect:?} in {screen:?}");
        }
    }

    #[test]
    fn an_outlined_tool_button_is_as_tall_as_the_others() {
        let ctx = egui::Context::default();
        let mut heights = (0.0, 0.0);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.horizontal(|ui| {
                let plain = ui.add(tool_button("x", "Fetch"));
                let outlined = add_outlined(ui, tool_button("x", "Update submodules"), WARNING);
                heights = (plain.rect.height(), outlined.rect.height());
            });
        });
        out.textures_delta.clear();
        assert_eq!(heights.0, heights.1, "the outline must not change the layout (the toolbar clips it)");
    }

    #[test]
    fn controls_stand_out_from_dialogs_and_panels_and_text_is_readable() {
        for (name, p) in [("dark", DARK), ("light", LIGHT)] {
            for surface in [p.elevated, p.bg] {
                assert!(contrast(p.control, surface) >= 1.2, "{name}: control fill vs surface");
                assert!(contrast(p.control_border, surface) >= 1.7, "{name}: control border vs surface");
            }
            assert!(contrast(p.control_border, p.input) >= 1.7, "{name}: input border");
            for fill in [p.control, p.input, p.hover, p.active, p.elevated, p.bg] {
                assert!(contrast(p.text, fill) >= 4.5, "{name}: text on {fill:?}");
            }
        }
    }

    #[test]
    fn changed_characters_stand_out_from_their_line_and_stay_readable() {
        for (name, p, dark) in [("dark", DARK, true), ("light", LIGHT, false)] {
            let c = diff_colors(dark);
            for (line, word) in [(c.added_bg, c.added_word_bg), (c.removed_bg, c.removed_word_bg)] {
                assert!(contrast(word, line) >= 1.35, "{name}: {word:?} on line {line:?}: {}", contrast(word, line));
                assert!(contrast(p.text, word) >= 4.5, "{name}: text on {word:?}: {}", contrast(p.text, word));
            }
        }
    }

    #[test]
    fn ref_labels_are_readable() {
        use gitout_core::model::RefKind::*;
        for kind in [LocalBranch, RemoteBranch, Tag, Head] {
            assert!(contrast(Color32::WHITE, ref_color(kind)) >= 5.5, "{kind:?}");
        }
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
    }

    #[test]
    fn fonts_put_text_first_and_icons_as_fallback() {
        let f = fonts();
        for (family, first) in [
            (FontFamily::Proportional, "inter"),
            (FontFamily::Monospace, "jetbrains-mono"),
            (semibold(), "inter-semibold"),
        ] {
            let list = &f.families[&family];
            assert_eq!(list[0], first, "{family:?}");
            assert_eq!(list[1], "phosphor", "{family:?}");
        }
    }

    #[test]
    fn styles_use_their_palette() {
        for dark in [true, false] {
            let s = style(dark);
            let p = palette(dark);
            assert_eq!(s.visuals.dark_mode, dark);
            assert_eq!(s.visuals.panel_fill, p.bg);
            assert_eq!(s.visuals.selection.bg_fill, p.selection);
        }
    }

    #[test]
    fn text_fonts_have_no_glyphs_where_the_icons_live() {
        // Inter ships private-use glyphs that would shadow Phosphor's codepoints (the branch icon
        // rendered as "å"). The bundled copies are subset to drop U+E000-F8FF; this guards that.
        use egui_phosphor::regular as icon;
        let mut f = fonts();
        for name in ["inter", "inter-semibold", "jetbrains-mono"] {
            f.families.insert(FontFamily::Name(name.into()), vec![name.into()]);
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(f);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.fonts_mut(|fonts| {
                for name in ["inter", "inter-semibold", "jetbrains-mono"] {
                    let id = FontId::new(14.0, FontFamily::Name(name.into()));
                    assert!(fonts.has_glyph(&id, 'a'), "{name} lost its text glyphs");
                    for i in
                        [icon::GIT_BRANCH, icon::ARCHIVE, icon::BOX_ARROW_UP, icon::TREE_VIEW, icon::ARROW_CLOCKWISE]
                    {
                        assert!(!fonts.has_glyph(&id, i.chars().next().unwrap()), "{name} shadows {i:?}");
                    }
                }
            });
        });
        out.textures_delta.clear();
    }
}
