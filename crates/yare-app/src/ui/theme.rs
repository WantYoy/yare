use std::sync::{OnceLock, RwLock};

use egui::{Color32, CornerRadius, Pos2, Shape, Stroke, Style, Visuals};
#[cfg(test)]
use sweeteditor::EditorRangeEffectStyles;
use yare_workbench::theme::{Rgba, WorkbenchTheme};

/// Thin egui adapter over the GUI-agnostic [`WorkbenchTheme`].
#[derive(Debug, Clone, Copy)]
pub struct UiTheme {
    #[cfg(test)]
    pub raw: WorkbenchTheme,
    pub is_light: bool,
    pub bg_chrome: Color32,
    pub bg_sidebar: Color32,
    pub bg_editor: Color32,
    pub bg_gutter: Color32,
    pub bg_terminal: Color32,
    pub bg_elevated: Color32,
    pub bg_input: Color32,
    pub bg_hover: Color32,
    pub bg_current_line: Color32,
    pub bg_list_active: Color32,
    pub bg_tab_inactive: Color32,

    pub border_subtle: Color32,
    pub border_strong: Color32,

    pub text_bright: Color32,
    pub text_on_accent: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,

    pub accent_blue: Color32,
    pub accent_focus: Color32,
    pub accent_remote: Color32,
    pub accent_green: Color32,
    pub accent_amber: Color32,
    pub accent_red: Color32,
    pub accent_cyan: Color32,

    pub editor_caret: Color32,
    pub editor_line_number: Color32,
    pub editor_line_number_active: Color32,

    pub scrollbar_track: Color32,
    pub scrollbar_thumb: Color32,
    pub scrollbar_thumb_hover: Color32,
    pub scrollbar_thumb_active: Color32,
    pub terminal_selection_bg: Color32,
}

#[inline]
pub fn rgba_to_color32(c: Rgba) -> Color32 {
    if c.a == 0 {
        Color32::TRANSPARENT
    } else if c.a == 255 {
        Color32::from_rgb(c.r, c.g, c.b)
    } else {
        Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
    }
}

pub fn argb_to_color32(argb_val: i32) -> Color32 {
    rgba_to_color32(Rgba::from_argb(argb_val))
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::from_workbench(WorkbenchTheme::default_neutral())
    }
}

impl UiTheme {
    pub fn from_workbench(raw: WorkbenchTheme) -> Self {
        Self {
            #[cfg(test)]
            raw,
            is_light: raw.is_light,
            bg_chrome: rgba_to_color32(raw.bg_chrome),
            bg_sidebar: rgba_to_color32(raw.bg_sidebar),
            bg_editor: rgba_to_color32(raw.bg_editor),
            bg_gutter: rgba_to_color32(raw.bg_gutter),
            bg_terminal: rgba_to_color32(raw.bg_terminal),
            bg_elevated: rgba_to_color32(raw.bg_elevated),
            bg_input: rgba_to_color32(raw.bg_input),
            bg_hover: rgba_to_color32(raw.bg_hover),
            bg_current_line: rgba_to_color32(raw.bg_current_line),
            bg_list_active: rgba_to_color32(raw.bg_list_active),
            bg_tab_inactive: rgba_to_color32(raw.bg_tab_inactive),
            border_subtle: rgba_to_color32(raw.border_subtle),
            border_strong: rgba_to_color32(raw.border_strong),
            text_bright: rgba_to_color32(raw.text_bright),
            text_on_accent: rgba_to_color32(raw.text_on_accent),
            text_primary: rgba_to_color32(raw.text_primary),
            text_secondary: rgba_to_color32(raw.text_secondary),
            text_muted: rgba_to_color32(raw.text_muted),
            accent_blue: rgba_to_color32(raw.accent_blue),
            accent_focus: rgba_to_color32(raw.accent_focus),
            accent_remote: rgba_to_color32(raw.accent_remote),
            accent_green: rgba_to_color32(raw.accent_green),
            accent_amber: rgba_to_color32(raw.accent_amber),
            accent_red: rgba_to_color32(raw.accent_red),
            accent_cyan: rgba_to_color32(raw.accent_cyan),
            editor_caret: rgba_to_color32(raw.editor_caret),
            editor_line_number: rgba_to_color32(raw.editor_line_number),
            editor_line_number_active: rgba_to_color32(raw.editor_line_number_active),
            scrollbar_track: rgba_to_color32(raw.scrollbar_track),
            scrollbar_thumb: rgba_to_color32(raw.scrollbar_thumb),
            scrollbar_thumb_hover: rgba_to_color32(raw.scrollbar_thumb_hover),
            scrollbar_thumb_active: rgba_to_color32(raw.scrollbar_thumb_active),
            terminal_selection_bg: rgba_to_color32(raw.terminal_selection_bg),
        }
    }

    #[cfg(test)]
    pub fn editor_range_effect_styles(&self) -> EditorRangeEffectStyles {
        self.raw.editor_range_effect_styles()
    }

    pub fn apply_to_egui(&self, ctx: &egui::Context) {
        let mut visuals = if self.is_light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        visuals.panel_fill = self.bg_chrome;
        visuals.window_fill = self.bg_elevated;
        visuals.extreme_bg_color = self.bg_input;
        visuals.faint_bg_color = self.bg_current_line;
        visuals.weak_text_color = Some(self.text_muted);
        visuals.window_stroke = Stroke::new(1.0, self.border_strong);
        visuals.window_corner_radius = CornerRadius::same(6);
        visuals.menu_corner_radius = CornerRadius::same(4);
        visuals.selection.bg_fill = self.bg_list_active;
        visuals.selection.stroke = Stroke::new(1.0, self.accent_focus);

        visuals.widgets.noninteractive.bg_fill = self.bg_chrome;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border_subtle);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text_primary);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(3);

        let inactive_fill = shift_luma(self.bg_elevated, if self.is_light { -8 } else { 8 });
        let hovered_fill = shift_luma(self.bg_elevated, if self.is_light { -16 } else { 18 });
        let active_fill = shift_luma(self.bg_elevated, if self.is_light { -24 } else { 24 });

        visuals.widgets.inactive.bg_fill = inactive_fill;
        visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border_strong);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.text_primary);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(3);

        visuals.widgets.hovered.bg_fill = hovered_fill;
        visuals.widgets.hovered.weak_bg_fill = self.bg_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.border_strong);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.text_bright);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(3);

        visuals.widgets.active.bg_fill = active_fill;
        visuals.widgets.active.weak_bg_fill = self.bg_list_active;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, self.accent_focus);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.text_bright);
        visuals.widgets.active.corner_radius = CornerRadius::same(3);

        visuals.widgets.open.bg_fill = self.bg_hover;
        visuals.widgets.open.weak_bg_fill = self.bg_hover;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, self.border_strong);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, self.text_bright);
        visuals.widgets.open.corner_radius = CornerRadius::same(3);

        let mut style = Style {
            visuals,
            ..Style::default()
        };
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
        style.spacing.scroll = egui::style::ScrollStyle::thin();

        let egui_theme = if self.is_light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        };
        ctx.set_style_of(egui_theme, style);
        ctx.set_theme(egui_theme);
    }
}

fn shift_luma(c: Color32, delta: i16) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    let clamp = |v: u8| (v as i16 + delta).clamp(0, 255) as u8;
    Color32::from_rgb(clamp(r), clamp(g), clamp(b))
}

static ACTIVE_THEME: OnceLock<RwLock<UiTheme>> = OnceLock::new();

pub fn current() -> UiTheme {
    *ACTIVE_THEME
        .get_or_init(|| RwLock::new(UiTheme::default()))
        .read()
        .expect("theme lock poisoned")
}

pub fn set_active_theme(ctx: &egui::Context, theme: UiTheme) {
    *ACTIVE_THEME
        .get_or_init(|| RwLock::new(UiTheme::default()))
        .write()
        .expect("theme lock poisoned") = theme;
    theme.apply_to_egui(ctx);
}

pub fn apply_egui_theme(ctx: &egui::Context) {
    current().apply_to_egui(ctx);
}

#[cfg(test)]
pub fn editor_range_effect_styles() -> EditorRangeEffectStyles {
    current().editor_range_effect_styles()
}

/// Paints a crisp vector chevron (`>` collapsed, `∨` expanded) centered at `center`.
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

pub fn bg_chrome() -> Color32 { current().bg_chrome }
pub fn bg_sidebar() -> Color32 { current().bg_sidebar }
pub fn bg_editor() -> Color32 { current().bg_editor }
pub fn bg_gutter() -> Color32 { current().bg_gutter }
pub fn bg_terminal() -> Color32 { current().bg_terminal }
pub fn bg_elevated() -> Color32 { current().bg_elevated }
pub fn bg_hover() -> Color32 { current().bg_hover }
pub fn bg_current_line() -> Color32 { current().bg_current_line }
pub fn bg_list_active() -> Color32 { current().bg_list_active }
pub fn border_subtle() -> Color32 { current().border_subtle }
pub fn border_strong() -> Color32 { current().border_strong }
pub fn text_bright() -> Color32 { current().text_bright }
pub fn text_on_accent() -> Color32 { current().text_on_accent }
pub fn text_primary() -> Color32 { current().text_primary }
pub fn text_secondary() -> Color32 { current().text_secondary }
pub fn text_muted() -> Color32 { current().text_muted }
pub fn accent_blue() -> Color32 { current().accent_blue }
pub fn accent_remote() -> Color32 { current().accent_remote }
pub fn accent_green() -> Color32 { current().accent_green }
pub fn accent_amber() -> Color32 { current().accent_amber }
pub fn accent_red() -> Color32 { current().accent_red }
pub fn accent_cyan() -> Color32 { current().accent_cyan }
pub fn editor_caret() -> Color32 { current().editor_caret }
pub fn editor_line_number() -> Color32 { current().editor_line_number }
pub fn editor_line_number_active() -> Color32 { current().editor_line_number_active }
pub fn scrollbar_track() -> Color32 { current().scrollbar_track }
pub fn scrollbar_thumb() -> Color32 { current().scrollbar_thumb }
pub fn scrollbar_thumb_hover() -> Color32 { current().scrollbar_thumb_hover }
pub fn scrollbar_thumb_active() -> Color32 { current().scrollbar_thumb_active }
pub fn terminal_selection_bg() -> Color32 { current().terminal_selection_bg }
