use egui::{Color32, CornerRadius, Stroke, Style, Visuals};
use sweeteditor::{
    EditorRangeEffectStyles, EditorRenderColors, RangeEffectStyle, RangeEffectUnderlineStyle,
};

pub const BG_EDITOR: Color32 = Color32::from_rgb(0x14, 0x17, 0x20);
pub const BG_GUTTER: Color32 = Color32::from_rgb(0x16, 0x1A, 0x24);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(0x18, 0x1C, 0x26);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x1D, 0x22, 0x2F);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x25, 0x2B, 0x3B);
pub const BG_CURRENT_LINE: Color32 = Color32::from_rgb(0x1C, 0x21, 0x2F);
pub const BG_TERMINAL: Color32 = Color32::from_rgb(0x11, 0x14, 0x1C);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x2A, 0x31, 0x42);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x3B, 0x44, 0x5C);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xD6, 0xDE, 0xEB);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x88, 0x93, 0xAD);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x5A, 0x64, 0x7E);

pub const ACCENT_BLUE: Color32 = Color32::from_rgb(0x7A, 0xA2, 0xF7);
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(0x9E, 0xCE, 0x6A);
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(0xE0, 0xAF, 0x68);
pub const ACCENT_RED: Color32 = Color32::from_rgb(0xF7, 0x76, 0x8E);
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(0x7D, 0xCF, 0xFF);

pub const SCROLLBAR_TRACK: Color32 = Color32::from_rgba_premultiplied(0x18, 0x1C, 0x26, 0x90);
pub const SCROLLBAR_THUMB: Color32 = Color32::from_rgba_premultiplied(0x46, 0x51, 0x6B, 0xB0);
pub const SCROLLBAR_THUMB_ACTIVE: Color32 = Color32::from_rgba_premultiplied(0x7A, 0xA2, 0xF7, 0xD0);

pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> i32 {
    u32::from_be_bytes([a, r, g, b]) as i32
}

pub fn argb_to_color32(argb_val: i32) -> Color32 {
    let [a, r, g, b] = (argb_val as u32).to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn editor_render_colors() -> EditorRenderColors {
    EditorRenderColors {
        text_foreground: argb(0xFF, 0xD6, 0xDE, 0xEB),
        link_foreground: argb(0xFF, 0x7A, 0xA2, 0xF7),
        active_link_foreground: argb(0xFF, 0x7D, 0xCF, 0xFF),
        codelens_foreground: argb(0xFF, 0x67, 0x72, 0x89),
        active_codelens_foreground: argb(0xFF, 0xA9, 0xB1, 0xD6),
        diff_added_line_background: argb(0x28, 0x9E, 0xCE, 0x6A),
        diff_removed_line_background: argb(0x28, 0xF7, 0x76, 0x8E),
        diff_added_gutter_background: argb(0x50, 0x9E, 0xCE, 0x6A),
        diff_removed_gutter_background: argb(0x50, 0xF7, 0x76, 0x8E),
    }
}

pub fn editor_range_effect_styles() -> EditorRangeEffectStyles {
    EditorRangeEffectStyles {
        selection: RangeEffectStyle {
            background_color: argb(0x66, 0x3D, 0x59, 0xA1),
            ..Default::default()
        },
        search_match: RangeEffectStyle {
            background_color: argb(0x48, 0xE0, 0xAF, 0x68),
            border_color: argb(0x99, 0xE0, 0xAF, 0x68),
            ..Default::default()
        },
        search_current: RangeEffectStyle {
            background_color: argb(0x78, 0xFF, 0x9E, 0x64),
            border_color: argb(0xFF, 0xFF, 0x9E, 0x64),
            ..Default::default()
        },
        bracket_match: RangeEffectStyle {
            background_color: argb(0x38, 0x7A, 0xA2, 0xF7),
            border_color: argb(0xAA, 0x7A, 0xA2, 0xF7),
            ..Default::default()
        },
        ime_composition: RangeEffectStyle {
            underline_color: argb(0xFF, 0x7D, 0xCF, 0xFF),
            underline_style: RangeEffectUnderlineStyle::Solid as i32,
            ..Default::default()
        },
        diagnostic_error: RangeEffectStyle {
            underline_color: argb(0xFF, 0xF7, 0x76, 0x8E),
            underline_style: RangeEffectUnderlineStyle::Wavy as i32,
            ..Default::default()
        },
        diagnostic_warning: RangeEffectStyle {
            underline_color: argb(0xFF, 0xE0, 0xAF, 0x68),
            underline_style: RangeEffectUnderlineStyle::Wavy as i32,
            ..Default::default()
        },
        diagnostic_info: RangeEffectStyle {
            underline_color: argb(0xFF, 0x7A, 0xA2, 0xF7),
            underline_style: RangeEffectUnderlineStyle::Solid as i32,
            ..Default::default()
        },
        diagnostic_hint: RangeEffectStyle {
            underline_color: argb(0xFF, 0x88, 0x93, 0xAD),
            underline_style: RangeEffectUnderlineStyle::Dashed as i32,
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn apply_egui_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_SIDEBAR;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = BG_EDITOR;
    visuals.faint_bg_color = BG_CURRENT_LINE;
    visuals.window_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0x3D, 0x59, 0xA1, 0xB0);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_BLUE);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_PANEL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x2D, 0x35, 0x4A);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x26, 0x2D, 0x3E);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_BLUE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);

    visuals.widgets.active.bg_fill = Color32::from_rgb(0x35, 0x40, 0x5B);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT_BLUE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);

    let mut style = Style {
        visuals,
        ..Style::default()
    };
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}
