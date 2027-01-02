use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, Entity, FontWeight, IntoElement, MouseButton, ParentElement, Styled, div,
    prelude::*, px,
};
use yare_workbench::state::DialogKind;

use crate::model::WorkbenchModel;
use crate::theme::GpuiPalette;

pub fn render_welcome_view(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> impl IntoElement {
    let st = model.read(cx);
    let recent = st.wb.config.recent_workspaces.clone();
    let mono = st.font_family.clone();

    let action_link = |id: &'static str,
                       label: &'static str,
                       shortcut: &'static str,
                       color: gpui::Hsla,
                       on_click: Box<dyn Fn(&mut WorkbenchModel) + 'static>| {
        let m = model.clone();
        div()
            .id(id)
            .py(px(3.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .cursor_pointer()
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(color)
                    .hover(|s| s.underline())
                    .child(label),
            )
            .when(!shortcut.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.text_muted)
                        .child(shortcut),
                )
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m.update(cx, |st, cx| {
                    on_click(st);
                    cx.notify();
                });
            })
    };

    let recent_rows: Vec<AnyElement> = recent
        .iter()
        .take(5)
        .enumerate()
        .map(|(i, ws)| {
            let name = Path::new(ws)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(ws.as_str())
                .to_string();
            let ws_path = ws.clone();
            let ws_disp = ws.clone();
            let m = model.clone();
            div()
                .id(("welcome_recent", i))
                .py(px(2.0))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(pal.accent_blue)
                        .hover(|s| s.underline())
                        .child(name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(11.0))
                        .text_color(pal.text_muted)
                        .child(ws_disp),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m.update(cx, |st, cx| {
                        st.wb.open_local_folder(PathBuf::from(&ws_path));
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    let shortcuts: Vec<AnyElement> = [
        ("Save File", "Ctrl+S"),
        ("LSP Completion", "Ctrl+Space"),
        ("Go to Definition", "F12 / Ctrl+Click"),
        ("Hover / Diagnostics", "Ctrl+K"),
        ("Format Document", "Shift+Alt+F"),
        ("Find / Replace", "Ctrl+F / Ctrl+H"),
        ("Toggle Side Bar / Panel", "Ctrl+B / Ctrl+`"),
    ]
    .into_iter()
    .map(|(desc, keys)| {
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .py(px(3.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(pal.text_secondary)
                    .child(desc),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded(px(3.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .font_family(mono.clone())
                    .text_size(px(10.5))
                    .text_color(pal.text_primary)
                    .child(keys),
            )
            .into_any_element()
    })
    .collect();

    div()
        .id("yare_welcome_scroll")
        .flex_1()
        .w_full()
        .h_full()
        .overflow_y_scroll()
        .bg(pal.bg_editor)
        .flex()
        .justify_center()
        .px(px(36.0))
        .py(px(48.0))
        .child(
            div()
                .w(px(640.0))
                .max_w_full()
                .flex()
                .flex_col()
                .gap(px(24.0))
                // Header
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(32.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(pal.text_bright)
                                .child("yare"),
                        )
                        .child(
                            div()
                                .text_size(px(14.5))
                                .text_color(pal.text_secondary)
                                .child("Fast native text & zero-cache remote code editor"),
                        ),
                )
                // Two columns
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .gap(px(36.0))
                        // Left: Start + Recent
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .mb(px(4.0))
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(pal.text_primary)
                                        .child("Start"),
                                )
                                .child(action_link(
                                    "wl_new",
                                    "New Text File...",
                                    "Ctrl+N",
                                    pal.accent_blue,
                                    Box::new(|st| st.wb.create_untitled_tab()),
                                ))
                                .child(action_link(
                                    "wl_open_file",
                                    "Open Local File...",
                                    "Ctrl+O",
                                    pal.accent_blue,
                                    Box::new(|st| st.wb.spawn_file_dialog(DialogKind::OpenFile)),
                                ))
                                .child(action_link(
                                    "wl_open_folder",
                                    "Open Local Folder...",
                                    "Ctrl+Shift+O",
                                    pal.accent_blue,
                                    Box::new(|st| st.wb.spawn_file_dialog(DialogKind::OpenFolder)),
                                ))
                                .child(div().h(px(4.0)))
                                .child(action_link(
                                    "wl_remote",
                                    "Connect Remote Host (SSH / Relay)...",
                                    "",
                                    pal.accent_cyan,
                                    Box::new(|st| st.wb.connect_modal.open = true),
                                ))
                                .when(!recent_rows.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .mt(px(14.0))
                                            .mb(px(4.0))
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(pal.text_primary)
                                            .child("Recent Workspaces"),
                                    )
                                    .children(recent_rows)
                                }),
                        )
                        // Right: Shortcuts
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .mb(px(6.0))
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(pal.text_primary)
                                        .child("Shortcuts"),
                                )
                                .children(shortcuts),
                        ),
                )
                // Tip card
                .child(
                    div()
                        .w_full()
                        .px(px(14.0))
                        .py(px(10.0))
                        .rounded(px(4.0))
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border_subtle)
                        .text_size(px(12.0))
                        .text_color(pal.text_secondary)
                        .child("Tip: Drag & drop any file, folder, or .yare / .vsix package into this window — or press Ctrl+Shift+X to install SweetLine / TextMate grammars, themes, and snippets."),
                ),
        )
}
