use std::sync::{OnceLock, RwLock};

use egui::{Color32, CornerRadius, Pos2, Shape, Stroke, Style, Visuals};
use sweeteditor::{
    EditorRangeEffectStyles, EditorRenderColors, RangeEffectStyle, RangeEffectUnderlineStyle,
};
use yare_plugin::LoadedVscodeTheme;

/// Dynamic UI color palette.
///
/// Populated at runtime from any active external VS Code `.vsix` color theme
/// (`UiTheme::from_vscode_theme`). When no `.vsix` theme is active, `UiTheme::default_neutral()`
/// provides a minimal unbranded neutral surface hierarchy.
#[derive(Debug, Clone, Copy)]
pub struct UiTheme {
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

    pub editor_foreground: Color32,
    pub editor_selection_bg: i32,
    pub editor_caret: Color32,
    pub editor_line_number: Color32,
    pub editor_line_number_active: Color32,

    pub scrollbar_track: Color32,
    pub scrollbar_thumb: Color32,
    pub scrollbar_thumb_hover: Color32,
    pub scrollbar_thumb_active: Color32,
    pub terminal_selection_bg: Color32,
}

const fn rgba_const(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let pr = ((r as u16 * a as u16 + 127) / 255) as u8;
    let pg = ((g as u16 * a as u16 + 127) / 255) as u8;
    let pb = ((b as u16 * a as u16 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(pr, pg, pb, a)
}

pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> i32 {
    u32::from_be_bytes([a, r, g, b]) as i32
}

pub fn argb_to_color32(argb_val: i32) -> Color32 {
    let [a, r, g, b] = (argb_val as u32).to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn color32_to_argb(c: Color32) -> i32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    argb(a, r, g, b)
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::default_neutral()
    }
}

impl UiTheme {
    /// Minimal unbranded pure-black base used only when no external `.yare` / `.vsix` theme is active.
    pub const fn default_neutral() -> Self {
        Self {
            is_light: false,
            bg_chrome: Color32::from_rgb(0x00, 0x00, 0x00),
            bg_sidebar: Color32::from_rgb(0x00, 0x00, 0x00),
            bg_editor: Color32::from_rgb(0x00, 0x00, 0x00),
            bg_gutter: Color32::from_rgb(0x00, 0x00, 0x00),
            bg_terminal: Color32::from_rgb(0x00, 0x00, 0x00),
            bg_elevated: Color32::from_rgb(0x07, 0x09, 0x0D),
            bg_input: Color32::from_rgb(0x0B, 0x0E, 0x14),
            bg_hover: Color32::from_rgb(0x11, 0x15, 0x1C),
            bg_current_line: Color32::from_rgb(0x0A, 0x0D, 0x12),
            bg_list_active: Color32::from_rgb(0x13, 0x29, 0x44),
            bg_tab_inactive: Color32::from_rgb(0x00, 0x00, 0x00),
            border_subtle: Color32::from_rgb(0x22, 0x27, 0x30),
            border_strong: Color32::from_rgb(0x34, 0x3C, 0x4A),
            text_bright: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text_on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text_primary: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            text_secondary: Color32::from_rgb(0xB4, 0xBF, 0xCE),
            text_muted: Color32::from_rgb(0x8E, 0x9A, 0xAF),
            accent_blue: Color32::from_rgb(0x2F, 0x81, 0xF7),
            accent_focus: Color32::from_rgb(0x3B, 0x8E, 0xEA),
            accent_remote: Color32::from_rgb(0x13, 0x7A, 0x55),
            accent_green: Color32::from_rgb(0x63, 0xD4, 0x71),
            accent_amber: Color32::from_rgb(0xF2, 0xB8, 0x4B),
            accent_red: Color32::from_rgb(0xFF, 0x6B, 0x6B),
            accent_cyan: Color32::from_rgb(0x56, 0xD4, 0xDD),
            editor_foreground: Color32::from_rgb(0xEE, 0xF2, 0xF7),
            editor_selection_bg: argb(0xB8, 0x1D, 0x42, 0x73),
            editor_caret: Color32::from_rgb(0x58, 0xA6, 0xFF),
            editor_line_number: Color32::from_rgb(0x76, 0x82, 0x96),
            editor_line_number_active: Color32::from_rgb(0xD8, 0xE0, 0xEC),
            scrollbar_track: Color32::TRANSPARENT,
            scrollbar_thumb: rgba_const(0x6E, 0x76, 0x81, 0x48),
            scrollbar_thumb_hover: rgba_const(0x8B, 0x94, 0x9E, 0x80),
            scrollbar_thumb_active: rgba_const(0xB1, 0xBA, 0xC4, 0x99),
            terminal_selection_bg: rgba_const(0x1D, 0x42, 0x73, 0xB8),
        }
    }

    /// Minimal neutral light base used as fallback for omitted keys in light themes (`uiTheme == "vs"`).
    const fn default_light_base() -> Self {
        Self {
            is_light: true,
            bg_chrome: Color32::from_rgb(0xF0, 0xF3, 0xF7),
            bg_sidebar: Color32::from_rgb(0xF6, 0xF8, 0xFA),
            bg_editor: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_gutter: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_terminal: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_input: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_hover: Color32::from_rgb(0xE9, 0xEE, 0xF4),
            bg_current_line: Color32::from_rgb(0xF3, 0xF7, 0xFC),
            bg_list_active: Color32::from_rgb(0xDC, 0xEB, 0xFA),
            bg_tab_inactive: Color32::from_rgb(0xEE, 0xF2, 0xF6),
            border_subtle: Color32::from_rgb(0xDF, 0xE5, 0xEC),
            border_strong: Color32::from_rgb(0xC8, 0xD1, 0xDC),
            text_bright: Color32::from_rgb(0x11, 0x11, 0x11),
            text_on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text_primary: Color32::from_rgb(0x1B, 0x21, 0x29),
            text_secondary: Color32::from_rgb(0x3E, 0x47, 0x52),
            text_muted: Color32::from_rgb(0x59, 0x63, 0x70),
            accent_blue: Color32::from_rgb(0x09, 0x69, 0xDA),
            accent_focus: Color32::from_rgb(0x09, 0x69, 0xDA),
            accent_remote: Color32::from_rgb(0x11, 0x7A, 0x54),
            accent_green: Color32::from_rgb(0x1A, 0x7F, 0x37),
            accent_amber: Color32::from_rgb(0x9A, 0x67, 0x00),
            accent_red: Color32::from_rgb(0xCF, 0x22, 0x2E),
            accent_cyan: Color32::from_rgb(0x0B, 0x72, 0x85),
            editor_foreground: Color32::from_rgb(0x11, 0x15, 0x1C),
            editor_selection_bg: argb(0x80, 0x9C, 0xD0, 0xFF),
            editor_caret: Color32::from_rgb(0x09, 0x69, 0xDA),
            editor_line_number: Color32::from_rgb(0x66, 0x70, 0x7D),
            editor_line_number_active: Color32::from_rgb(0x1B, 0x21, 0x29),
            scrollbar_track: Color32::TRANSPARENT,
            scrollbar_thumb: rgba_const(0x6E, 0x77, 0x81, 0x44),
            scrollbar_thumb_hover: rgba_const(0x57, 0x60, 0x6A, 0x78),
            scrollbar_thumb_active: rgba_const(0x42, 0x4A, 0x53, 0x99),
            terminal_selection_bg: rgba_const(0x9C, 0xD0, 0xFF, 0x90),
        }
    }

    /// Builds a complete workbench + editor UI palette dynamically from a loaded VS Code `.vsix` theme.
    pub fn from_vscode_theme(vt: &LoadedVscodeTheme) -> Self {
        let is_light =
            vt.ui_theme.eq_ignore_ascii_case("vs") || vt.ui_theme.eq_ignore_ascii_case("hc-light");
        let mut t = if is_light {
            Self::default_light_base()
        } else {
            Self::default_neutral()
        };

        let pick_opaque = |keys: &[&str], bg_for_blend: Color32| -> Option<Color32> {
            for k in keys {
                if let Some(raw) = vt.colors.get(*k)
                    && let Some(c) = parse_hex_color32(raw)
                {
                    return Some(blend_over(c, bg_for_blend));
                }
            }
            None
        };

        let pick_raw = |keys: &[&str]| -> Option<Color32> {
            for k in keys {
                if let Some(raw) = vt.colors.get(*k)
                    && let Some(c) = parse_hex_color32(raw)
                {
                    return Some(c);
                }
            }
            None
        };

        if let Some(c) = pick_opaque(&["editor.background"], t.bg_editor) {
            t.bg_editor = c;
            t.bg_gutter = c;
            t.bg_terminal = c;
        }
        if let Some(c) = pick_opaque(&["editorGutter.background"], t.bg_editor) {
            t.bg_gutter = c;
        }
        if let Some(c) = pick_opaque(&["sideBar.background"], t.bg_editor) {
            t.bg_sidebar = c;
            t.bg_chrome = c;
        }
        if let Some(c) = pick_opaque(
            &[
                "activityBar.background",
                "titleBar.activeBackground",
                "sideBar.background",
            ],
            t.bg_sidebar,
        ) {
            t.bg_chrome = c;
        }
        if let Some(c) = pick_opaque(
            &[
                "tab.inactiveBackground",
                "editorGroupHeader.tabsBackground",
                "sideBar.background",
            ],
            t.bg_chrome,
        ) {
            t.bg_tab_inactive = c;
        }
        if let Some(c) = pick_opaque(&["terminal.background", "panel.background"], t.bg_editor) {
            t.bg_terminal = c;
        }
        if let Some(c) = pick_opaque(
            &[
                "editorWidget.background",
                "menu.background",
                "dropdown.background",
                "sideBar.background",
            ],
            t.bg_editor,
        ) {
            t.bg_elevated = c;
        }
        if let Some(c) = pick_opaque(&["input.background"], t.bg_elevated) {
            t.bg_input = c;
        }
        if let Some(c) = pick_opaque(&["list.hoverBackground"], t.bg_sidebar) {
            t.bg_hover = c;
        } else {
            t.bg_hover = shift_luma(t.bg_sidebar, if is_light { -14 } else { 14 });
        }
        if let Some(c) = pick_opaque(&["editor.lineHighlightBackground"], t.bg_editor) {
            t.bg_current_line = c;
        } else {
            t.bg_current_line = shift_luma(t.bg_editor, if is_light { -10 } else { 10 });
        }
        if let Some(c) = pick_opaque(
            &[
                "list.activeSelectionBackground",
                "list.inactiveSelectionBackground",
            ],
            t.bg_sidebar,
        ) {
            t.bg_list_active = c;
        }

        if let Some(c) = pick_opaque(
            &[
                "sideBar.border",
                "panel.border",
                "editorGroup.border",
                "tab.border",
            ],
            t.bg_chrome,
        ) {
            t.border_subtle = c;
        } else {
            t.border_subtle = shift_luma(t.bg_chrome, if is_light { -20 } else { 18 });
        }
        if let Some(c) = pick_opaque(
            &["input.border", "editorWidget.border", "contrastBorder"],
            t.bg_elevated,
        ) {
            t.border_strong = c;
        } else {
            t.border_strong = shift_luma(t.border_subtle, if is_light { -18 } else { 18 });
        }

        if let Some(c) = pick_opaque(&["editor.foreground", "foreground"], t.bg_editor) {
            t.editor_foreground = c;
            t.text_primary = c;
        }
        if let Some(c) = pick_opaque(&["sideBar.foreground", "foreground"], t.bg_sidebar) {
            t.text_primary = c;
        }
        if let Some(c) = pick_opaque(&["descriptionForeground"], t.bg_sidebar) {
            t.text_secondary = ensure_min_contrast(c, t.bg_sidebar, t.text_primary, 7.0);
        } else {
            t.text_secondary = ensure_min_contrast(
                blend_lerp(t.text_primary, t.bg_sidebar, 0.22),
                t.bg_sidebar,
                t.text_primary,
                7.0,
            );
        }
        // Keep `text_muted` clearly legible on both pure-black and light surfaces instead of
        // inheriting overly dim `editorLineNumber.foreground` values.
        let muted_seed = blend_lerp(t.text_primary, t.bg_sidebar, 0.36);
        t.text_muted = ensure_min_contrast(muted_seed, t.bg_sidebar, t.text_primary, 5.5);

        if let Some(c) = pick_opaque(&["editorLineNumber.foreground"], t.bg_editor) {
            t.editor_line_number = ensure_min_contrast(c, t.bg_editor, t.editor_foreground, 4.5);
        } else {
            t.editor_line_number =
                ensure_min_contrast(t.text_muted, t.bg_editor, t.editor_foreground, 4.5);
        }
        if let Some(c) = pick_opaque(&["editorLineNumber.activeForeground"], t.bg_editor) {
            t.editor_line_number_active = c;
        } else {
            t.editor_line_number_active = t.text_primary;
        }
        t.text_bright = if is_light {
            Color32::from_rgb(0x0B, 0x0B, 0x0B)
        } else {
            Color32::from_rgb(0xFF, 0xFF, 0xFF)
        };

        if let Some(c) = pick_opaque(&["button.background", "focusBorder"], t.bg_chrome) {
            t.accent_blue = c;
        }
        if let Some(c) = pick_opaque(&["focusBorder", "button.background"], t.bg_chrome) {
            t.accent_focus = c;
        }
        if let Some(c) = pick_opaque(&["statusBarItem.remoteBackground"], t.bg_chrome) {
            t.accent_remote = c;
        }
        if let Some(c) = pick_opaque(&["editorCursor.foreground"], t.bg_editor) {
            t.editor_caret = c;
        } else {
            t.editor_caret = t.accent_blue;
        }
        if let Some(c) = pick_raw(&["editor.selectionBackground"]) {
            t.editor_selection_bg = color32_to_argb(c);
            t.terminal_selection_bg = c;
        }
        if let Some(c) = pick_raw(&["scrollbarSlider.background"]) {
            t.scrollbar_thumb = c;
        }
        if let Some(c) = pick_raw(&["scrollbarSlider.hoverBackground"]) {
            t.scrollbar_thumb_hover = c;
        }
        if let Some(c) = pick_raw(&["scrollbarSlider.activeBackground"]) {
            t.scrollbar_thumb_active = c;
        }
        if let Some(c) = pick_opaque(&["editorError.foreground", "terminal.ansiRed"], t.bg_editor) {
            t.accent_red = c;
        }
        if let Some(c) = pick_opaque(
            &["editorWarning.foreground", "terminal.ansiYellow"],
            t.bg_editor,
        ) {
            t.accent_amber = c;
        }
        if let Some(c) = pick_opaque(
            &["gitDecoration.addedResourceForeground", "terminal.ansiGreen"],
            t.bg_editor,
        ) {
            t.accent_green = c;
        }
        if let Some(c) = pick_opaque(&["terminal.ansiCyan"], t.bg_editor) {
            t.accent_cyan = c;
        }

        t
    }

    pub fn editor_render_colors(&self) -> EditorRenderColors {
        EditorRenderColors {
            text_foreground: color32_to_argb(self.editor_foreground),
            link_foreground: color32_to_argb(self.accent_blue),
            active_link_foreground: color32_to_argb(self.accent_focus),
            codelens_foreground: color32_to_argb(self.text_muted),
            active_codelens_foreground: color32_to_argb(self.text_primary),
            diff_added_line_background: argb(0x28, 0x2E, 0xA0, 0x43),
            diff_removed_line_background: argb(0x28, 0xF8, 0x51, 0x49),
            diff_added_gutter_background: argb(0x90, 0x2E, 0xA0, 0x43),
            diff_removed_gutter_background: argb(0x90, 0xF8, 0x51, 0x49),
        }
    }

    pub fn editor_range_effect_styles(&self) -> EditorRangeEffectStyles {
        EditorRangeEffectStyles {
            selection: RangeEffectStyle {
                background_color: self.editor_selection_bg,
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
            document_highlight_text: RangeEffectStyle {
                background_color: if self.is_light {
                    argb(0x28, 0x3A, 0x6B, 0xB8)
                } else {
                    argb(0x38, 0x57, 0x7A, 0xA8)
                },
                ..Default::default()
            },
            document_highlight_read: RangeEffectStyle {
                background_color: if self.is_light {
                    argb(0x2E, 0x25, 0x72, 0xC8)
                } else {
                    argb(0x40, 0x3B, 0x82, 0xF6)
                },
                border_color: if self.is_light {
                    argb(0x66, 0x25, 0x72, 0xC8)
                } else {
                    argb(0x66, 0x60, 0xA5, 0xFA)
                },
                ..Default::default()
            },
            document_highlight_write: RangeEffectStyle {
                background_color: if self.is_light {
                    argb(0x34, 0xC2, 0x6B, 0x1A)
                } else {
                    argb(0x48, 0xD9, 0x77, 0x06)
                },
                border_color: if self.is_light {
                    argb(0x88, 0xC2, 0x6B, 0x1A)
                } else {
                    argb(0x88, 0xF5, 0x9E, 0x0B)
                },
                ..Default::default()
            },
            bracket_match: RangeEffectStyle {
                background_color: argb(0x40, 0x00, 0x64, 0x00),
                border_color: argb(0xCC, 0x88, 0x88, 0x88),
                ..Default::default()
            },
            linked_editing_active: RangeEffectStyle {
                background_color: if self.is_light {
                    argb(0x30, 0x00, 0x66, 0xCC)
                } else {
                    argb(0x44, 0x3B, 0x82, 0xF6)
                },
                border_color: color32_to_argb(self.accent_blue),
                ..Default::default()
            },
            linked_editing_inactive: RangeEffectStyle {
                background_color: if self.is_light {
                    argb(0x18, 0x64, 0x74, 0x8B)
                } else {
                    argb(0x28, 0x64, 0x74, 0x8B)
                },
                border_color: color32_to_argb(self.border_strong),
                ..Default::default()
            },
            ime_composition: RangeEffectStyle {
                underline_color: color32_to_argb(self.accent_blue),
                underline_style: RangeEffectUnderlineStyle::Solid as i32,
                ..Default::default()
            },
            diagnostic_error: RangeEffectStyle {
                underline_color: color32_to_argb(self.accent_red),
                underline_style: RangeEffectUnderlineStyle::Wavy as i32,
                ..Default::default()
            },
            diagnostic_warning: RangeEffectStyle {
                underline_color: color32_to_argb(self.accent_amber),
                underline_style: RangeEffectUnderlineStyle::Wavy as i32,
                ..Default::default()
            },
            diagnostic_info: RangeEffectStyle {
                underline_color: color32_to_argb(self.accent_blue),
                underline_style: RangeEffectUnderlineStyle::Solid as i32,
                ..Default::default()
            },
            diagnostic_hint: RangeEffectStyle {
                underline_color: color32_to_argb(self.text_muted),
                underline_style: RangeEffectUnderlineStyle::Dashed as i32,
                ..Default::default()
            },
        }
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

static ACTIVE_THEME: OnceLock<RwLock<UiTheme>> = OnceLock::new();

pub fn current() -> UiTheme {
    *ACTIVE_THEME
        .get_or_init(|| RwLock::new(UiTheme::default_neutral()))
        .read()
        .expect("theme lock poisoned")
}

pub fn set_active_theme(ctx: &egui::Context, theme: UiTheme) {
    *ACTIVE_THEME
        .get_or_init(|| RwLock::new(UiTheme::default_neutral()))
        .write()
        .expect("theme lock poisoned") = theme;
    theme.apply_to_egui(ctx);
}

pub fn apply_egui_theme(ctx: &egui::Context) {
    current().apply_to_egui(ctx);
}

pub fn editor_render_colors() -> EditorRenderColors {
    current().editor_render_colors()
}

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

fn parse_hex_color32(raw: &str) -> Option<Color32> {
    let argb_val = yare_syntax::parse_hex_argb(raw)?;
    Some(argb_to_color32(argb_val))
}

fn blend_over(fg: Color32, bg: Color32) -> Color32 {
    let [fr, fg_g, fb, fa] = fg.to_srgba_unmultiplied();
    if fa == 255 {
        return Color32::from_rgb(fr, fg_g, fb);
    }
    let [br, bg_g, bb, _] = bg.to_srgba_unmultiplied();
    let alpha = fa as f32 / 255.0;
    let inv = 1.0 - alpha;
    Color32::from_rgb(
        (fr as f32 * alpha + br as f32 * inv).round() as u8,
        (fg_g as f32 * alpha + bg_g as f32 * inv).round() as u8,
        (fb as f32 * alpha + bb as f32 * inv).round() as u8,
    )
}

fn blend_lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let [ar, ag, ab, _] = a.to_srgba_unmultiplied();
    let [br, bg, bb, _] = b.to_srgba_unmultiplied();
    let inv = 1.0 - t;
    Color32::from_rgb(
        (ar as f32 * inv + br as f32 * t).round() as u8,
        (ag as f32 * inv + bg as f32 * t).round() as u8,
        (ab as f32 * inv + bb as f32 * t).round() as u8,
    )
}

fn shift_luma(c: Color32, delta: i16) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    let clamp = |v: u8| (v as i16 + delta).clamp(0, 255) as u8;
    Color32::from_rgb(clamp(r), clamp(g), clamp(b))
}

fn srgb_channel_to_linear(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(c: Color32) -> f32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    0.2126 * srgb_channel_to_linear(r)
        + 0.7152 * srgb_channel_to_linear(g)
        + 0.0722 * srgb_channel_to_linear(b)
}

pub fn contrast_ratio(fg: Color32, bg: Color32) -> f32 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Nudges `fg` toward `target` (typically primary text) until it meets at least `min_ratio`
/// WCAG 2.1 contrast against `bg`, preventing eye-straining low-contrast labels on any theme.
fn ensure_min_contrast(fg: Color32, bg: Color32, target: Color32, min_ratio: f32) -> Color32 {
    if contrast_ratio(fg, bg) >= min_ratio || contrast_ratio(target, bg) <= contrast_ratio(fg, bg) {
        return fg;
    }
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut best = target;
    for _ in 0..10 {
        let mid = 0.5 * (lo + hi);
        let cand = blend_lerp(fg, target, mid);
        if contrast_ratio(cand, bg) >= min_ratio {
            best = cand;
            hi = mid;
        } else {
            lo = mid;
        }
    }
    best
}

// Live theme color accessors used across all UI widgets so switching any `.vsix` theme
// repaints the entire workbench instantaneously.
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn maps_dark_and_light_vscode_themes_dynamically() {
        let mut dark_colors = HashMap::new();
        dark_colors.insert("editor.background".into(), "#282C34".into());
        dark_colors.insert("editor.foreground".into(), "#ABB2BF".into());
        dark_colors.insert("sideBar.background".into(), "#21252B".into());
        dark_colors.insert("editorCursor.foreground".into(), "#528BFF".into());
        let dark = UiTheme::from_vscode_theme(&LoadedVscodeTheme {
            id: "ext::One Dark".into(),
            label: "One Dark".into(),
            ui_theme: "vs-dark".into(),
            colors: dark_colors,
            token_colors: Vec::new(),
        });
        assert!(!dark.is_light);
        assert_eq!(dark.bg_editor, Color32::from_rgb(0x28, 0x2C, 0x34));
        assert_eq!(dark.bg_sidebar, Color32::from_rgb(0x21, 0x25, 0x2B));
        assert_eq!(dark.editor_caret, Color32::from_rgb(0x52, 0x8B, 0xFF));

        let mut light_colors = HashMap::new();
        light_colors.insert("editor.background".into(), "#EFF1F5".into());
        light_colors.insert("editor.foreground".into(), "#4C4F69".into());
        let light = UiTheme::from_vscode_theme(&LoadedVscodeTheme {
            id: "ext::Light".into(),
            label: "Light".into(),
            ui_theme: "vs".into(),
            colors: light_colors,
            token_colors: Vec::new(),
        });
        assert!(light.is_light);
        assert_eq!(light.bg_editor, Color32::from_rgb(0xEF, 0xF1, 0xF5));
        assert_eq!(light.editor_foreground, Color32::from_rgb(0x4C, 0x4F, 0x69));
    }

    #[test]
    fn enforces_comfortable_wcag_contrast_for_muted_and_secondary_text() {
        let dark = UiTheme::default_neutral();
        assert_eq!(dark.bg_editor, Color32::from_rgb(0, 0, 0));
        assert!(
            contrast_ratio(dark.text_muted, dark.bg_sidebar) >= 5.5,
            "dark text_muted contrast too low: {}",
            contrast_ratio(dark.text_muted, dark.bg_sidebar)
        );
        assert!(
            contrast_ratio(dark.text_secondary, dark.bg_sidebar) >= 7.0,
            "dark text_secondary contrast too low: {}",
            contrast_ratio(dark.text_secondary, dark.bg_sidebar)
        );
        assert!(
            contrast_ratio(dark.editor_line_number, dark.bg_editor) >= 4.5,
            "dark line number contrast too low: {}",
            contrast_ratio(dark.editor_line_number, dark.bg_editor)
        );

        let light = UiTheme::default_light_base();
        assert!(
            contrast_ratio(light.text_muted, light.bg_sidebar) >= 5.5,
            "light text_muted contrast too low: {}",
            contrast_ratio(light.text_muted, light.bg_sidebar)
        );
        assert!(
            contrast_ratio(light.text_secondary, light.bg_sidebar) >= 7.0,
            "light text_secondary contrast too low: {}",
            contrast_ratio(light.text_secondary, light.bg_sidebar)
        );

        // Even an external theme with an intentionally ultra-dim `#333333` line number must still
        // lift UI `text_muted` and `descriptionForeground` to comfortable contrast!
        let mut dim_colors = HashMap::new();
        dim_colors.insert("editor.background".into(), "#000000".into());
        dim_colors.insert("sideBar.background".into(), "#000000".into());
        dim_colors.insert("editor.foreground".into(), "#E6EAF0".into());
        dim_colors.insert("descriptionForeground".into(), "#383838".into());
        dim_colors.insert("editorLineNumber.foreground".into(), "#2D2D2D".into());
        let lifted = UiTheme::from_vscode_theme(&LoadedVscodeTheme {
            id: "ext::Dim".into(),
            label: "Dim".into(),
            ui_theme: "vs-dark".into(),
            colors: dim_colors,
            token_colors: Vec::new(),
        });
        assert!(contrast_ratio(lifted.text_muted, lifted.bg_sidebar) >= 5.5);
        assert!(contrast_ratio(lifted.text_secondary, lifted.bg_sidebar) >= 7.0);
        assert!(contrast_ratio(lifted.editor_line_number, lifted.bg_editor) >= 4.5);
    }
}
