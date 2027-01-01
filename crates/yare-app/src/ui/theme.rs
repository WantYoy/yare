use egui::{Color32, CornerRadius, Pos2, Shape, Stroke, Style, Visuals};
use sweeteditor::{
    EditorRangeEffectStyles, EditorRenderColors, RangeEffectStyle, RangeEffectUnderlineStyle,
};

// VS Code Dark Modern surface hierarchy
pub const BG_CHROME: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);
pub const BG_EDITOR: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x1F);
pub const BG_GUTTER: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x1F);
pub const BG_TERMINAL: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x1F);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x25, 0x25, 0x26);
pub const BG_INPUT: Color32 = Color32::from_rgb(0x31, 0x31, 0x31);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x2A, 0x2D, 0x2E);
pub const BG_CURRENT_LINE: Color32 = Color32::from_rgb(0x28, 0x28, 0x28);
pub const BG_LIST_ACTIVE: Color32 = Color32::from_rgb(0x04, 0x39, 0x5E);
pub const BG_TAB_INACTIVE: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);

// VS Code Dark Modern hairline borders
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x2B, 0x2B, 0x2B);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x3C, 0x3C, 0x3C);

// VS Code typography colors
pub const TEXT_BRIGHT: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xCC, 0xCC, 0xCC);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x9D, 0x9D, 0x9D);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x6E, 0x76, 0x81);

// VS Code signature accents
pub const ACCENT_BLUE: Color32 = Color32::from_rgb(0x00, 0x78, 0xD4);
pub const ACCENT_FOCUS: Color32 = Color32::from_rgb(0x00, 0x7F, 0xD4);
pub const ACCENT_REMOTE: Color32 = Color32::from_rgb(0x16, 0x82, 0x5D);
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(0x89, 0xD1, 0x85);
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(0xE2, 0xC0, 0x8D);
pub const ACCENT_RED: Color32 = Color32::from_rgb(0xF1, 0x4C, 0x4C);
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(0x4E, 0xC9, 0xB0);

const fn rgba_const(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let pr = ((r as u16 * a as u16 + 127) / 255) as u8;
    let pg = ((g as u16 * a as u16 + 127) / 255) as u8;
    let pb = ((b as u16 * a as u16 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(pr, pg, pb, a)
}

pub const SCROLLBAR_TRACK: Color32 = Color32::TRANSPARENT;
pub const SCROLLBAR_THUMB: Color32 = rgba_const(0x79, 0x79, 0x79, 0x58);
pub const SCROLLBAR_THUMB_HOVER: Color32 = rgba_const(0x79, 0x79, 0x79, 0x90);
pub const SCROLLBAR_THUMB_ACTIVE: Color32 = rgba_const(0xBF, 0xBF, 0xBF, 0x80);
pub const TERMINAL_SELECTION_BG: Color32 = rgba_const(0x26, 0x4F, 0x78, 0xB8);

pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> i32 {
    u32::from_be_bytes([a, r, g, b]) as i32
}

pub fn argb_to_color32(argb_val: i32) -> Color32 {
    let [a, r, g, b] = (argb_val as u32).to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn editor_render_colors() -> EditorRenderColors {
    EditorRenderColors {
        text_foreground: argb(0xFF, 0xD4, 0xD4, 0xD4),
        link_foreground: argb(0xFF, 0x37, 0x94, 0xFF),
        active_link_foreground: argb(0xFF, 0x58, 0xA6, 0xFF),
        codelens_foreground: argb(0xFF, 0x99, 0x99, 0x99),
        active_codelens_foreground: argb(0xFF, 0xCC, 0xCC, 0xCC),
        diff_added_line_background: argb(0x28, 0x2E, 0xA0, 0x43),
        diff_removed_line_background: argb(0x28, 0xF8, 0x51, 0x49),
        diff_added_gutter_background: argb(0x90, 0x2E, 0xA0, 0x43),
        diff_removed_gutter_background: argb(0x90, 0xF8, 0x51, 0x49),
    }
}

pub fn editor_range_effect_styles() -> EditorRangeEffectStyles {
    EditorRangeEffectStyles {
        selection: RangeEffectStyle {
            background_color: argb(0xA0, 0x26, 0x4F, 0x78),
            ..Default::default()
        },
        search_match: RangeEffectStyle {
            background_color: argb(0x55, 0xEA, 0x5C, 0x00),
            border_color: argb(0x99, 0xEA, 0x5C, 0x00),
            ..Default::default()
        },
        search_current: RangeEffectStyle {
            background_color: argb(0x90, 0x51, 0x5C, 0x6A),
            border_color: argb(0xFF, 0xEA, 0x5C, 0x00),
            ..Default::default()
        },
        bracket_match: RangeEffectStyle {
            background_color: argb(0x40, 0x00, 0x64, 0x00),
            border_color: argb(0xCC, 0x88, 0x88, 0x88),
            ..Default::default()
        },
        ime_composition: RangeEffectStyle {
            underline_color: argb(0xFF, 0x00, 0x78, 0xD4),
            underline_style: RangeEffectUnderlineStyle::Solid as i32,
            ..Default::default()
        },
        diagnostic_error: RangeEffectStyle {
            underline_color: argb(0xFF, 0xF1, 0x4C, 0x4C),
            underline_style: RangeEffectUnderlineStyle::Wavy as i32,
            ..Default::default()
        },
        diagnostic_warning: RangeEffectStyle {
            underline_color: argb(0xFF, 0xCC, 0xA7, 0x00),
            underline_style: RangeEffectUnderlineStyle::Wavy as i32,
            ..Default::default()
        },
        diagnostic_info: RangeEffectStyle {
            underline_color: argb(0xFF, 0x37, 0x94, 0xFF),
            underline_style: RangeEffectUnderlineStyle::Solid as i32,
            ..Default::default()
        },
        diagnostic_hint: RangeEffectStyle {
            underline_color: argb(0xFF, 0x85, 0x85, 0x85),
            underline_style: RangeEffectUnderlineStyle::Dashed as i32,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Paints a crisp VS Code-style vector chevron (`>` collapsed, `∨` expanded) centered at `center`.
pub fn paint_chevron(
    painter: &egui::Painter,
    center: Pos2,
    expanded: bool,
    size: f32,
    color: Color32,
) {
    let half = size * 0.5;
    let pts = if expanded {
        vec![
            Pos2::new(center.x - half, center.y - half * 0.45),
            Pos2::new(center.x, center.y + half * 0.55),
            Pos2::new(center.x + half, center.y - half * 0.45),
        ]
    } else {
        vec![
            Pos2::new(center.x - half * 0.45, center.y - half),
            Pos2::new(center.x + half * 0.55, center.y),
            Pos2::new(center.x - half * 0.45, center.y + half),
        ]
    };
    painter.add(Shape::line(pts, Stroke::new(1.45, color)));
}

/// Paints a crisp minimalist folded-corner document outline icon centered at `center`.
pub fn paint_file_outline_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let w = 4.2;
    let h = 5.4;
    let fold = 2.6;
    let left = center.x - w;
    let right = center.x + w;
    let top = center.y - h;
    let bottom = center.y + h;
    let stroke = Stroke::new(1.1, color);
    painter.add(Shape::line(
        vec![
            Pos2::new(left, top),
            Pos2::new(right - fold, top),
            Pos2::new(right, top + fold),
            Pos2::new(right, bottom),
            Pos2::new(left, bottom),
            Pos2::new(left, top),
        ],
        stroke,
    ));
    painter.add(Shape::line(
        vec![
            Pos2::new(right - fold, top),
            Pos2::new(right - fold, top + fold),
            Pos2::new(right, top + fold),
        ],
        stroke,
    ));
}

/// Returns a short language/file-type badge tag and VS Code-style semantic accent color.
/// Returns `("", TEXT_MUTED)` for generic files so the caller can render a clean vector file icon.
pub fn file_badge(name: &str) -> (&'static str, Color32) {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        ".gitignore" | ".gitmodules" | ".gitattributes" => {
            return ("GIT", Color32::from_rgb(0xF1, 0x4C, 0x4C));
        }
        ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" => {
            return ("SH", Color32::from_rgb(0x89, 0xE0, 0x51));
        }
        "cargo.lock" | "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" => {
            return ("LCK", Color32::from_rgb(0x8A, 0x8A, 0x8A));
        }
        "dockerfile" => return ("DKR", Color32::from_rgb(0x38, 0x9B, 0xED)),
        "makefile" => return ("MK", Color32::from_rgb(0xE2, 0xC0, 0x8D)),
        _ => {}
    }

    let ext = lower
        .rsplit('.')
        .next()
        .filter(|_| lower.contains('.'));
    match ext {
        Some("rs") => ("RS", Color32::from_rgb(0xDE, 0xA5, 0x84)),
        Some("py" | "pyi") => ("PY", Color32::from_rgb(0x51, 0x9A, 0xBA)),
        Some("ts" | "tsx") => ("TS", Color32::from_rgb(0x31, 0x78, 0xC6)),
        Some("js" | "jsx" | "mjs" | "cjs") => ("JS", Color32::from_rgb(0xF1, 0xE0, 0x5A)),
        Some("json" | "jsonc") => ("{}", Color32::from_rgb(0xCB, 0xCB, 0x41)),
        Some("toml") => ("TML", Color32::from_rgb(0x9C, 0xDC, 0xFE)),
        Some("yaml" | "yml") => ("YML", Color32::from_rgb(0xC5, 0x86, 0xC0)),
        Some("ini" | "conf" | "cfg") => ("CFG", Color32::from_rgb(0x9C, 0xDC, 0xFE)),
        Some("md" | "markdown") => ("MD", Color32::from_rgb(0x51, 0x9A, 0xBA)),
        Some("c") => ("C", Color32::from_rgb(0x55, 0x99, 0xFF)),
        Some("h") => ("H", Color32::from_rgb(0xA0, 0x74, 0xC4)),
        Some("cpp" | "cc" | "cxx" | "hpp") => ("C+", Color32::from_rgb(0xF3, 0x4B, 0x7D)),
        Some("go") => ("GO", Color32::from_rgb(0x00, 0xAD, 0xD8)),
        Some("sh" | "bash" | "zsh" | "ps1" | "bat") => ("SH", Color32::from_rgb(0x89, 0xE0, 0x51)),
        Some("html" | "htm") => ("<>", Color32::from_rgb(0xE3, 0x4C, 0x26)),
        Some("css" | "scss") => ("#", Color32::from_rgb(0x56, 0x3D, 0x7C)),
        Some("lock") => ("LCK", Color32::from_rgb(0x8A, 0x8A, 0x8A)),
        Some("txt" | "log") => ("TXT", Color32::from_rgb(0x9D, 0x9D, 0x9D)),
        _ => ("", TEXT_SECONDARY),
    }
}

pub fn apply_egui_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_CHROME;
    visuals.window_fill = BG_ELEVATED;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.faint_bg_color = BG_CURRENT_LINE;
    visuals.window_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.window_corner_radius = CornerRadius::same(6);
    visuals.menu_corner_radius = CornerRadius::same(4);
    visuals.selection.bg_fill = BG_LIST_ACTIVE;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_FOCUS);

    visuals.widgets.noninteractive.bg_fill = BG_CHROME;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(3);

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x2D, 0x2D, 0x2D);
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(3);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x38, 0x38, 0x38);
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x52, 0x52, 0x52));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT_BRIGHT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(3);

    visuals.widgets.active.bg_fill = Color32::from_rgb(0x3E, 0x3E, 0x42);
    visuals.widgets.active.weak_bg_fill = BG_LIST_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT_FOCUS);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT_BRIGHT);
    visuals.widgets.active.corner_radius = CornerRadius::same(3);

    visuals.widgets.open.bg_fill = BG_HOVER;
    visuals.widgets.open.weak_bg_fill = BG_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT_BRIGHT);
    visuals.widgets.open.corner_radius = CornerRadius::same(3);

    let mut style = Style {
        visuals,
        ..Style::default()
    };
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}
