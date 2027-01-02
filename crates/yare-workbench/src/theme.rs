use sweeteditor::{
    EditorRangeEffectStyles, EditorRenderColors, RangeEffectStyle, RangeEffectUnderlineStyle,
};
use yare_plugin::LoadedVscodeTheme;

/// GUI-agnostic unpremultiplied sRGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::from_rgba(0, 0, 0, 0);

    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_argb(argb_val: i32) -> Self {
        let [a, r, g, b] = (argb_val as u32).to_be_bytes();
        Self { r, g, b, a }
    }

    pub const fn to_argb(self) -> i32 {
        argb(self.a, self.r, self.g, self.b)
    }

    pub const fn to_u32_rgba(self) -> u32 {
        u32::from_be_bytes([self.r, self.g, self.b, self.a])
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }
}

pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> i32 {
    u32::from_be_bytes([a, r, g, b]) as i32
}

/// Dynamic GUI-agnostic workbench + editor color palette.
///
/// Populated at runtime from any active external `.yare` / `.vsix` color theme
/// (`WorkbenchTheme::from_vscode_theme`). When no external theme is active,
/// `WorkbenchTheme::default_neutral()` provides a minimal unbranded neutral base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkbenchTheme {
    pub is_light: bool,
    pub bg_chrome: Rgba,
    pub bg_sidebar: Rgba,
    pub bg_editor: Rgba,
    pub bg_gutter: Rgba,
    pub bg_terminal: Rgba,
    pub bg_elevated: Rgba,
    pub bg_input: Rgba,
    pub bg_hover: Rgba,
    pub bg_current_line: Rgba,
    pub bg_list_active: Rgba,
    pub bg_tab_inactive: Rgba,

    pub border_subtle: Rgba,
    pub border_strong: Rgba,

    pub text_bright: Rgba,
    pub text_on_accent: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,

    pub accent_blue: Rgba,
    pub accent_focus: Rgba,
    pub accent_remote: Rgba,
    pub accent_green: Rgba,
    pub accent_amber: Rgba,
    pub accent_red: Rgba,
    pub accent_cyan: Rgba,

    pub editor_foreground: Rgba,
    pub editor_selection_bg: i32,
    pub editor_caret: Rgba,
    pub editor_line_number: Rgba,
    pub editor_line_number_active: Rgba,

    pub scrollbar_track: Rgba,
    pub scrollbar_thumb: Rgba,
    pub scrollbar_thumb_hover: Rgba,
    pub scrollbar_thumb_active: Rgba,
    pub terminal_selection_bg: Rgba,
}

impl Default for WorkbenchTheme {
    fn default() -> Self {
        Self::default_neutral()
    }
}

impl WorkbenchTheme {
    /// Minimal unbranded pure-black base used only when no external `.yare` / `.vsix` theme is active.
    pub const fn default_neutral() -> Self {
        Self {
            is_light: false,
            bg_chrome: Rgba::from_rgb(0x00, 0x00, 0x00),
            bg_sidebar: Rgba::from_rgb(0x00, 0x00, 0x00),
            bg_editor: Rgba::from_rgb(0x00, 0x00, 0x00),
            bg_gutter: Rgba::from_rgb(0x00, 0x00, 0x00),
            bg_terminal: Rgba::from_rgb(0x00, 0x00, 0x00),
            bg_elevated: Rgba::from_rgb(0x07, 0x09, 0x0D),
            bg_input: Rgba::from_rgb(0x0B, 0x0E, 0x14),
            bg_hover: Rgba::from_rgb(0x11, 0x15, 0x1C),
            bg_current_line: Rgba::from_rgb(0x0A, 0x0D, 0x12),
            bg_list_active: Rgba::from_rgb(0x13, 0x29, 0x44),
            bg_tab_inactive: Rgba::from_rgb(0x00, 0x00, 0x00),
            border_subtle: Rgba::from_rgb(0x22, 0x27, 0x30),
            border_strong: Rgba::from_rgb(0x34, 0x3C, 0x4A),
            text_bright: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
            text_on_accent: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
            text_primary: Rgba::from_rgb(0xE2, 0xE8, 0xF0),
            text_secondary: Rgba::from_rgb(0xB4, 0xBF, 0xCE),
            text_muted: Rgba::from_rgb(0x8E, 0x9A, 0xAF),
            accent_blue: Rgba::from_rgb(0x2F, 0x81, 0xF7),
            accent_focus: Rgba::from_rgb(0x3B, 0x8E, 0xEA),
            accent_remote: Rgba::from_rgb(0x13, 0x7A, 0x55),
            accent_green: Rgba::from_rgb(0x63, 0xD4, 0x71),
            accent_amber: Rgba::from_rgb(0xF2, 0xB8, 0x4B),
            accent_red: Rgba::from_rgb(0xFF, 0x6B, 0x6B),
            accent_cyan: Rgba::from_rgb(0x56, 0xD4, 0xDD),
            editor_foreground: Rgba::from_rgb(0xEE, 0xF2, 0xF7),
            editor_selection_bg: argb(0xB8, 0x1D, 0x42, 0x73),
            editor_caret: Rgba::from_rgb(0x58, 0xA6, 0xFF),
            editor_line_number: Rgba::from_rgb(0x76, 0x82, 0x96),
            editor_line_number_active: Rgba::from_rgb(0xD8, 0xE0, 0xEC),
            scrollbar_track: Rgba::TRANSPARENT,
            scrollbar_thumb: Rgba::from_rgba(0x6E, 0x76, 0x81, 0x48),
            scrollbar_thumb_hover: Rgba::from_rgba(0x8B, 0x94, 0x9E, 0x80),
            scrollbar_thumb_active: Rgba::from_rgba(0xB1, 0xBA, 0xC4, 0x99),
            terminal_selection_bg: Rgba::from_rgba(0x1D, 0x42, 0x73, 0xB8),
        }
    }

    /// Minimal neutral light base used as fallback for omitted keys in light themes (`uiTheme == "vs"`).
    pub const fn default_light_base() -> Self {
        Self {
            is_light: true,
            bg_chrome: Rgba::from_rgb(0xF0, 0xF3, 0xF7),
            bg_sidebar: Rgba::from_rgb(0xF6, 0xF8, 0xFA),
            bg_editor: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
            bg_gutter: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
            bg_terminal: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
            bg_elevated: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
            bg_input: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
            bg_hover: Rgba::from_rgb(0xE9, 0xEE, 0xF4),
            bg_current_line: Rgba::from_rgb(0xF3, 0xF7, 0xFC),
            bg_list_active: Rgba::from_rgb(0xDC, 0xEB, 0xFA),
            bg_tab_inactive: Rgba::from_rgb(0xEE, 0xF2, 0xF6),
            border_subtle: Rgba::from_rgb(0xDF, 0xE5, 0xEC),
            border_strong: Rgba::from_rgb(0xC8, 0xD1, 0xDC),
            text_bright: Rgba::from_rgb(0x11, 0x11, 0x11),
            text_on_accent: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
            text_primary: Rgba::from_rgb(0x1B, 0x21, 0x29),
            text_secondary: Rgba::from_rgb(0x3E, 0x47, 0x52),
            text_muted: Rgba::from_rgb(0x59, 0x63, 0x70),
            accent_blue: Rgba::from_rgb(0x09, 0x69, 0xDA),
            accent_focus: Rgba::from_rgb(0x09, 0x69, 0xDA),
            accent_remote: Rgba::from_rgb(0x11, 0x7A, 0x54),
            accent_green: Rgba::from_rgb(0x1A, 0x7F, 0x37),
            accent_amber: Rgba::from_rgb(0x9A, 0x67, 0x00),
            accent_red: Rgba::from_rgb(0xCF, 0x22, 0x2E),
            accent_cyan: Rgba::from_rgb(0x0B, 0x72, 0x85),
            editor_foreground: Rgba::from_rgb(0x11, 0x15, 0x1C),
            editor_selection_bg: argb(0x80, 0x9C, 0xD0, 0xFF),
            editor_caret: Rgba::from_rgb(0x09, 0x69, 0xDA),
            editor_line_number: Rgba::from_rgb(0x66, 0x70, 0x7D),
            editor_line_number_active: Rgba::from_rgb(0x1B, 0x21, 0x29),
            scrollbar_track: Rgba::TRANSPARENT,
            scrollbar_thumb: Rgba::from_rgba(0x6E, 0x77, 0x81, 0x44),
            scrollbar_thumb_hover: Rgba::from_rgba(0x57, 0x60, 0x6A, 0x78),
            scrollbar_thumb_active: Rgba::from_rgba(0x42, 0x4A, 0x53, 0x99),
            terminal_selection_bg: Rgba::from_rgba(0x9C, 0xD0, 0xFF, 0x90),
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

        let pick_opaque = |keys: &[&str], bg_for_blend: Rgba| -> Option<Rgba> {
            for k in keys {
                if let Some(raw) = vt.colors.get(*k)
                    && let Some(c) = parse_hex_rgba(raw)
                {
                    return Some(blend_over(c, bg_for_blend));
                }
            }
            None
        };

        let pick_raw = |keys: &[&str]| -> Option<Rgba> {
            for k in keys {
                if let Some(raw) = vt.colors.get(*k)
                    && let Some(c) = parse_hex_rgba(raw)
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
            Rgba::from_rgb(0x0B, 0x0B, 0x0B)
        } else {
            Rgba::from_rgb(0xFF, 0xFF, 0xFF)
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
            t.editor_selection_bg = c.to_argb();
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
            text_foreground: self.editor_foreground.to_argb(),
            link_foreground: self.accent_blue.to_argb(),
            active_link_foreground: self.accent_focus.to_argb(),
            codelens_foreground: self.text_muted.to_argb(),
            active_codelens_foreground: self.text_primary.to_argb(),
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
                border_color: self.accent_blue.to_argb(),
                ..Default::default()
            },
            linked_editing_inactive: RangeEffectStyle {
                background_color: if self.is_light {
                    argb(0x18, 0x64, 0x74, 0x8B)
                } else {
                    argb(0x28, 0x64, 0x74, 0x8B)
                },
                border_color: self.border_strong.to_argb(),
                ..Default::default()
            },
            ime_composition: RangeEffectStyle {
                underline_color: self.accent_blue.to_argb(),
                underline_style: RangeEffectUnderlineStyle::Solid as i32,
                ..Default::default()
            },
            diagnostic_error: RangeEffectStyle {
                underline_color: self.accent_red.to_argb(),
                underline_style: RangeEffectUnderlineStyle::Wavy as i32,
                ..Default::default()
            },
            diagnostic_warning: RangeEffectStyle {
                underline_color: self.accent_amber.to_argb(),
                underline_style: RangeEffectUnderlineStyle::Wavy as i32,
                ..Default::default()
            },
            diagnostic_info: RangeEffectStyle {
                underline_color: self.accent_blue.to_argb(),
                underline_style: RangeEffectUnderlineStyle::Solid as i32,
                ..Default::default()
            },
            diagnostic_hint: RangeEffectStyle {
                underline_color: self.text_muted.to_argb(),
                underline_style: RangeEffectUnderlineStyle::Dashed as i32,
                ..Default::default()
            },
        }
    }
}

fn parse_hex_rgba(raw: &str) -> Option<Rgba> {
    let argb_val = yare_syntax::parse_hex_argb(raw)?;
    Some(Rgba::from_argb(argb_val))
}

fn blend_over(fg: Rgba, bg: Rgba) -> Rgba {
    if fg.a == 255 {
        return Rgba::from_rgb(fg.r, fg.g, fg.b);
    }
    let alpha = fg.a as f32 / 255.0;
    let inv = 1.0 - alpha;
    Rgba::from_rgb(
        (fg.r as f32 * alpha + bg.r as f32 * inv).round() as u8,
        (fg.g as f32 * alpha + bg.g as f32 * inv).round() as u8,
        (fg.b as f32 * alpha + bg.b as f32 * inv).round() as u8,
    )
}

fn blend_lerp(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let inv = 1.0 - t;
    Rgba::from_rgb(
        (a.r as f32 * inv + b.r as f32 * t).round() as u8,
        (a.g as f32 * inv + b.g as f32 * t).round() as u8,
        (a.b as f32 * inv + b.b as f32 * t).round() as u8,
    )
}

fn shift_luma(c: Rgba, delta: i16) -> Rgba {
    let clamp = |v: u8| (v as i16 + delta).clamp(0, 255) as u8;
    Rgba::from_rgb(clamp(c.r), clamp(c.g), clamp(c.b))
}

fn srgb_channel_to_linear(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(c: Rgba) -> f32 {
    0.2126 * srgb_channel_to_linear(c.r)
        + 0.7152 * srgb_channel_to_linear(c.g)
        + 0.0722 * srgb_channel_to_linear(c.b)
}

pub fn contrast_ratio(fg: Rgba, bg: Rgba) -> f32 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn ensure_min_contrast(fg: Rgba, bg: Rgba, target: Rgba, min_ratio: f32) -> Rgba {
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
        let dark = WorkbenchTheme::from_vscode_theme(&LoadedVscodeTheme {
            id: "ext::One Dark".into(),
            label: "One Dark".into(),
            ui_theme: "vs-dark".into(),
            colors: dark_colors,
            token_colors: Vec::new(),
        });
        assert!(!dark.is_light);
        assert_eq!(dark.bg_editor, Rgba::from_rgb(0x28, 0x2C, 0x34));
        assert_eq!(dark.bg_sidebar, Rgba::from_rgb(0x21, 0x25, 0x2B));
        assert_eq!(dark.editor_caret, Rgba::from_rgb(0x52, 0x8B, 0xFF));

        let mut light_colors = HashMap::new();
        light_colors.insert("editor.background".into(), "#EFF1F5".into());
        light_colors.insert("editor.foreground".into(), "#4C4F69".into());
        let light = WorkbenchTheme::from_vscode_theme(&LoadedVscodeTheme {
            id: "ext::Light".into(),
            label: "Light".into(),
            ui_theme: "vs".into(),
            colors: light_colors,
            token_colors: Vec::new(),
        });
        assert!(light.is_light);
        assert_eq!(light.bg_editor, Rgba::from_rgb(0xEF, 0xF1, 0xF5));
        assert_eq!(light.editor_foreground, Rgba::from_rgb(0x4C, 0x4F, 0x69));
    }

    #[test]
    fn enforces_comfortable_wcag_contrast_for_muted_and_secondary_text() {
        let dark = WorkbenchTheme::default_neutral();
        assert_eq!(dark.bg_editor, Rgba::from_rgb(0, 0, 0));
        assert!(contrast_ratio(dark.text_muted, dark.bg_sidebar) >= 5.5);
        assert!(contrast_ratio(dark.text_secondary, dark.bg_sidebar) >= 7.0);
        assert!(contrast_ratio(dark.editor_line_number, dark.bg_editor) >= 4.5);

        let light = WorkbenchTheme::default_light_base();
        assert!(contrast_ratio(light.text_muted, light.bg_sidebar) >= 5.5);
        assert!(contrast_ratio(light.text_secondary, light.bg_sidebar) >= 7.0);

        let mut dim_colors = HashMap::new();
        dim_colors.insert("editor.background".into(), "#000000".into());
        dim_colors.insert("sideBar.background".into(), "#000000".into());
        dim_colors.insert("editor.foreground".into(), "#E6EAF0".into());
        dim_colors.insert("descriptionForeground".into(), "#383838".into());
        dim_colors.insert("editorLineNumber.foreground".into(), "#2D2D2D".into());
        let lifted = WorkbenchTheme::from_vscode_theme(&LoadedVscodeTheme {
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
