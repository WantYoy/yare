use gpui::{Hsla, SharedString, TextSystem};
use yare_workbench::theme::{Rgba, WorkbenchTheme};

/// Converts a GUI-agnostic unpremultiplied [`Rgba`] color into GPUI [`Hsla`].
#[inline]
pub fn rgba_to_hsla(c: Rgba) -> Hsla {
    gpui::Rgba {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: f32::from(c.a) / 255.0,
    }
    .into()
}

/// Converts a packed `0xAARRGGBB` color from SweetEditor / TokenPalette into GPUI [`Hsla`].
#[inline]
pub fn argb_to_hsla(argb_val: i32) -> Hsla {
    rgba_to_hsla(Rgba::from_argb(argb_val))
}

/// Resolves the best available system monospace code font across Windows, Linux, and macOS
/// without bundling multi-megabyte font assets in the binary.
pub fn resolve_monospace_font_family(text_system: &TextSystem) -> SharedString {
    let available = text_system.all_font_names();
    #[cfg(target_os = "windows")]
    let candidates = [
        "Cascadia Mono",
        "Cascadia Code",
        "JetBrains Mono",
        "Consolas",
        "Lucida Console",
        ".ZedMono",
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        "SF Mono",
        "JetBrains Mono",
        "Menlo",
        "Monaco",
        ".ZedMono",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        "JetBrains Mono",
        "Cascadia Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Ubuntu Mono",
        "Noto Sans Mono",
        "Fira Code",
        ".ZedMono",
    ];

    for cand in candidates {
        if available.iter().any(|name| name.eq_ignore_ascii_case(cand)) {
            tracing::info!("GPUI editor monospace font selected: `{cand}`");
            return SharedString::from(cand);
        }
    }
    tracing::info!("GPUI editor monospace font fallback: `monospace`");
    SharedString::from("monospace")
}

/// Resolves a clean proportional UI font family across platforms.
pub fn resolve_ui_font_family(text_system: &TextSystem) -> SharedString {
    let available = text_system.all_font_names();
    #[cfg(target_os = "windows")]
    let candidates = ["Segoe UI", "Inter", "Arial"];
    #[cfg(target_os = "macos")]
    let candidates = [".SystemUIFont", "SF Pro Text", "Helvetica Neue"];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        "Inter",
        "Noto Sans",
        "Ubuntu",
        "Cantarell",
        "DejaVu Sans",
        "Liberation Sans",
    ];

    for cand in candidates {
        if available.iter().any(|name| name.eq_ignore_ascii_case(cand)) {
            return SharedString::from(cand);
        }
    }
    SharedString::from("sans-serif")
}

/// Convenience helper returning GPUI [`Hsla`] colors derived from a [`WorkbenchTheme`].
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct GpuiPalette {
    pub bg_chrome: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_editor: Hsla,
    pub bg_gutter: Hsla,
    pub bg_elevated: Hsla,
    pub bg_hover: Hsla,
    pub bg_current_line: Hsla,
    pub bg_list_active: Hsla,
    pub bg_tab_inactive: Hsla,
    pub border_subtle: Hsla,
    pub border_strong: Hsla,
    pub text_bright: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub accent_blue: Hsla,
    pub accent_cyan: Hsla,
    pub accent_green: Hsla,
    pub accent_amber: Hsla,
    pub accent_red: Hsla,
    pub editor_foreground: Hsla,
    pub editor_caret: Hsla,
    pub editor_line_number: Hsla,
    pub editor_line_number_active: Hsla,
    pub scrollbar_track: Hsla,
    pub scrollbar_thumb: Hsla,
    pub scrollbar_thumb_hover: Hsla,
    pub scrollbar_thumb_active: Hsla,
}

impl From<WorkbenchTheme> for GpuiPalette {
    fn from(t: WorkbenchTheme) -> Self {
        Self {
            bg_chrome: rgba_to_hsla(t.bg_chrome),
            bg_sidebar: rgba_to_hsla(t.bg_sidebar),
            bg_editor: rgba_to_hsla(t.bg_editor),
            bg_gutter: rgba_to_hsla(t.bg_gutter),
            bg_elevated: rgba_to_hsla(t.bg_elevated),
            bg_hover: rgba_to_hsla(t.bg_hover),
            bg_current_line: rgba_to_hsla(t.bg_current_line),
            bg_list_active: rgba_to_hsla(t.bg_list_active),
            bg_tab_inactive: rgba_to_hsla(t.bg_tab_inactive),
            border_subtle: rgba_to_hsla(t.border_subtle),
            border_strong: rgba_to_hsla(t.border_strong),
            text_bright: rgba_to_hsla(t.text_bright),
            text_primary: rgba_to_hsla(t.text_primary),
            text_secondary: rgba_to_hsla(t.text_secondary),
            text_muted: rgba_to_hsla(t.text_muted),
            accent_blue: rgba_to_hsla(t.accent_blue),
            accent_cyan: rgba_to_hsla(t.accent_cyan),
            accent_green: rgba_to_hsla(t.accent_green),
            accent_amber: rgba_to_hsla(t.accent_amber),
            accent_red: rgba_to_hsla(t.accent_red),
            editor_foreground: rgba_to_hsla(t.editor_foreground),
            editor_caret: rgba_to_hsla(t.editor_caret),
            editor_line_number: rgba_to_hsla(t.editor_line_number),
            editor_line_number_active: rgba_to_hsla(t.editor_line_number_active),
            scrollbar_track: rgba_to_hsla(t.scrollbar_track),
            scrollbar_thumb: rgba_to_hsla(t.scrollbar_thumb),
            scrollbar_thumb_hover: rgba_to_hsla(t.scrollbar_thumb_hover),
            scrollbar_thumb_active: rgba_to_hsla(t.scrollbar_thumb_active),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_argb_and_workbench_theme_losslessly() {
        let h = argb_to_hsla(0xFF2F_81F7_u32 as i32);
        assert!((h.a - 1.0).abs() < 1e-4);
        let semi = argb_to_hsla(0x8000_0000_u32 as i32);
        assert!((semi.a - (128.0 / 255.0)).abs() < 1e-3);

        let pal = GpuiPalette::from(WorkbenchTheme::default_neutral());
        assert_eq!(pal.bg_editor.l, 0.0);
        assert!(pal.text_bright.l > 0.95);
    }
}
