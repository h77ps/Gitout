//! Colours and styling.

use egui::Color32;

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
            lineno: Color32::from_gray(150),
        }
    }
}

pub fn kind_color(kind: oxigit_core::model::ChangeKind) -> Color32 {
    use oxigit_core::model::ChangeKind::*;
    match kind {
        Added | Untracked => SUCCESS,
        Deleted => ERROR,
        Conflicted => WARNING,
        Renamed | Copied => Color32::from_rgb(0x4C, 0x9A, 0xFF),
        Modified | TypeChange => Color32::from_rgb(0xD2, 0x99, 0x22),
    }
}
