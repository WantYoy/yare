use gpui::{
    AnyElement, App, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled,
    TextSystem, div, px,
};
use gpui_component::theme::{Theme, ThemeMode};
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

/// Complete GPUI [`Hsla`] color palette derived from a [`WorkbenchTheme`] (loaded from external
/// `.yare` / `.vsix` themes or minimal neutral fallback).
#[derive(Debug, Clone, Copy)]
pub struct GpuiPalette {
    pub is_light: bool,
    pub bg_chrome: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_editor: Hsla,
    pub bg_gutter: Hsla,
    pub bg_terminal: Hsla,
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
    pub text_on_accent: Hsla,
    pub accent_blue: Hsla,
    pub accent_remote: Hsla,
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
    pub terminal_selection_bg: Hsla,
}

impl From<WorkbenchTheme> for GpuiPalette {
    fn from(t: WorkbenchTheme) -> Self {
        let terminal_selection_bg = if t.is_light {
            rgba_to_hsla(Rgba::from_rgba(0x09, 0x69, 0xDA, 0x48))
        } else {
            rgba_to_hsla(Rgba::from_rgba(0x26, 0x4F, 0x78, 0xB8))
        };
        Self {
            is_light: t.is_light,
            bg_chrome: rgba_to_hsla(t.bg_chrome),
            bg_sidebar: rgba_to_hsla(t.bg_sidebar),
            bg_editor: rgba_to_hsla(t.bg_editor),
            bg_gutter: rgba_to_hsla(t.bg_gutter),
            bg_terminal: rgba_to_hsla(t.bg_terminal),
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
            text_on_accent: rgba_to_hsla(t.text_on_accent),
            accent_blue: rgba_to_hsla(t.accent_blue),
            accent_remote: rgba_to_hsla(t.accent_remote),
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
            terminal_selection_bg,
        }
    }
}

/// Synchronizes the active [`WorkbenchTheme`] into `gpui-component`'s global [`Theme`] so built-in
/// controls (`Input`, `TitleBar`, focus borders, scrollbars) blend seamlessly with external themes.
pub fn sync_gpui_component_theme(
    wt: WorkbenchTheme,
    ui_font: &SharedString,
    mono_font: &SharedString,
    cx: &mut App,
) {
    let mode = if wt.is_light {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    Theme::change(mode, None, cx);
    let pal = GpuiPalette::from(wt);
    let theme = Theme::global_mut(cx);
    theme.font_family = ui_font.clone();
    theme.mono_font_family = mono_font.clone();
    theme.focus_ring = false;
    theme.colors.background = pal.bg_editor;
    theme.colors.foreground = pal.text_primary;
    theme.colors.border = pal.border_strong;
    theme.colors.input = pal.border_strong;
    theme.colors.muted = pal.bg_elevated;
    theme.colors.muted_foreground = pal.text_muted;
    theme.colors.primary = pal.accent_blue;
    theme.colors.primary_foreground = pal.text_on_accent;
    theme.colors.secondary = pal.bg_elevated;
    theme.colors.secondary_foreground = pal.text_primary;
    theme.colors.accent = pal.bg_hover;
    theme.colors.accent_foreground = pal.text_bright;
    theme.colors.selection = pal.bg_list_active;
    theme.colors.caret = pal.editor_caret;
    theme.colors.ring = pal.accent_blue;
    theme.colors.title_bar = pal.bg_chrome;
    theme.colors.title_bar_border = pal.border_subtle;
}

/// Lightweight native GPUI Markdown block renderer used for both Extension READMEs and LSP Hover.
pub fn render_markdown_blocks(
    markdown: &str,
    pal: GpuiPalette,
    mono_font: &SharedString,
) -> Vec<AnyElement> {
    let mut blocks: Vec<AnyElement> = Vec::new();
    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut code_buf = String::new();

    for raw_line in markdown.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();

        if let Some(rest) = trimmed.strip_prefix("```") {
            if in_code_block {
                blocks.push(render_code_block(&code_lang, &code_buf, pal, mono_font));
                code_buf.clear();
                code_lang.clear();
                in_code_block = false;
            } else {
                in_code_block = true;
                code_lang = rest.trim().to_string();
            }
            continue;
        }

        if in_code_block {
            if !code_buf.is_empty() {
                code_buf.push('\n');
            }
            code_buf.push_str(line);
            continue;
        }

        if trimmed.is_empty() {
            blocks.push(div().h(px(6.0)).into_any_element());
            continue;
        }

        if (trimmed.starts_with("<!--") && trimmed.ends_with("-->"))
            || (trimmed.starts_with('<') && trimmed.ends_with('>') && !trimmed.contains(' '))
        {
            continue;
        }

        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            blocks.push(
                div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(4.0))
                    .bg(pal.border_subtle)
                    .into_any_element(),
            );
            continue;
        }

        if let Some(h) = trimmed.strip_prefix("#### ") {
            blocks.push(
                div()
                    .mt(px(6.0))
                    .mb(px(2.0))
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text_bright)
                    .child(strip_md_inline(h))
                    .into_any_element(),
            );
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            blocks.push(
                div()
                    .mt(px(8.0))
                    .mb(px(3.0))
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text_bright)
                    .child(strip_md_inline(h))
                    .into_any_element(),
            );
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("## ") {
            blocks.push(
                div()
                    .mt(px(10.0))
                    .mb(px(4.0))
                    .pb(px(3.0))
                    .border_b_1()
                    .border_color(pal.border_subtle)
                    .text_size(px(16.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(pal.text_bright)
                    .child(strip_md_inline(h))
                    .into_any_element(),
            );
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("# ") {
            blocks.push(
                div()
                    .mt(px(4.0))
                    .mb(px(6.0))
                    .pb(px(4.0))
                    .border_b_1()
                    .border_color(pal.border_subtle)
                    .text_size(px(19.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(pal.text_bright)
                    .child(strip_md_inline(h))
                    .into_any_element(),
            );
            continue;
        }

        if let Some(q) = trimmed.strip_prefix('>') {
            let clean = strip_md_inline(q.trim());
            blocks.push(
                div()
                    .my(px(2.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .bg(pal.bg_elevated)
                    .border_l_2()
                    .border_color(pal.accent_blue)
                    .text_size(px(12.5))
                    .text_color(pal.text_secondary)
                    .child(clean)
                    .into_any_element(),
            );
            continue;
        }

        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            blocks.push(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(6.0))
                    .pl(px(8.0))
                    .child(div().text_size(px(12.5)).text_color(pal.accent_blue).child("•"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .text_color(pal.text_primary)
                            .child(strip_md_inline(item)),
                    )
                    .into_any_element(),
            );
            continue;
        }

        if let Some((num, rest)) = split_ordered_list(trimmed) {
            blocks.push(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(6.0))
                    .pl(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(pal.text_secondary)
                            .child(format!("{num}.")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .text_color(pal.text_primary)
                            .child(strip_md_inline(rest)),
                    )
                    .into_any_element(),
            );
            continue;
        }

        let cleaned = strip_md_inline(trimmed);
        if !cleaned.is_empty() {
            blocks.push(
                div()
                    .text_size(px(12.5))
                    .text_color(pal.text_primary)
                    .child(cleaned)
                    .into_any_element(),
            );
        }
    }

    if in_code_block && !code_buf.is_empty() {
        blocks.push(render_code_block(&code_lang, &code_buf, pal, mono_font));
    }

    blocks
}

fn render_code_block(
    lang: &str,
    code: &str,
    pal: GpuiPalette,
    mono_font: &SharedString,
) -> AnyElement {
    let mut box_el = div()
        .w_full()
        .my(px(4.0))
        .p(px(8.0))
        .rounded(px(4.0))
        .bg(pal.bg_elevated)
        .border_1()
        .border_color(pal.border_strong)
        .flex()
        .flex_col()
        .gap(px(2.0));
    if !lang.is_empty() {
        box_el = box_el.child(
            div()
                .font_family(mono_font.clone())
                .text_size(px(10.0))
                .text_color(pal.text_muted)
                .child(lang.to_string()),
        );
    }
    box_el
        .child(
            div()
                .font_family(mono_font.clone())
                .text_size(px(11.5))
                .text_color(pal.text_primary)
                .child(code.to_string()),
        )
        .into_any_element()
}

fn split_ordered_list(line: &str) -> Option<(&str, &str)> {
    let dot = line.find(". ")?;
    let num = &line[..dot];
    if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
        Some((num, line[dot + 2..].trim()))
    } else {
        None
    }
}

pub fn strip_md_inline(s: &str) -> String {
    let no_html = strip_html_tags(s);
    // Strip markdown images `![alt](url)` and turn `[label](url)` into `label`
    let mut out = String::with_capacity(no_html.len());
    let bytes = no_html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'!'
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'['
            && let Some(close_br) = no_html[i + 2..].find("](")
        {
            let url_start = i + 2 + close_br + 2;
            if let Some(close_paren) = no_html[url_start..].find(')') {
                i = url_start + close_paren + 1;
                continue;
            }
        }
        if bytes[i] == b'['
            && let Some(close_br) = no_html[i + 1..].find("](")
        {
            let label = &no_html[i + 1..i + 1 + close_br];
            let url_start = i + 1 + close_br + 2;
            if let Some(close_paren) = no_html[url_start..].find(')') {
                out.push_str(label);
                i = url_start + close_paren + 1;
                continue;
            }
        }
        let ch = no_html[i..].chars().next().unwrap();
        if ch != '`' {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out.replace("**", "").trim().to_string()
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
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
