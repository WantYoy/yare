use gpui::{App, Entity, Hsla, IntoElement, MouseButton, ParentElement, Styled, div, prelude::*, px};
use yare_workbench::state::SidebarView;

use crate::model::WorkbenchModel;
use crate::theme::GpuiPalette;

pub fn render_activity_bar(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> impl IntoElement {
    let st = model.read(cx);
    let sidebar_visible = st.wb.sidebar_visible;
    let sidebar_view = st.wb.sidebar_view;
    let find_open = st.wb.find_bar.open;
    let remote_connected = st.wb.connection_info.is_some();
    let remote_connecting = st.wb.connect_modal.connecting;
    let terminal_visible = st.wb.terminal_visible;
    let settings_open = st.wb.settings_open;
    let lsp_updates = st.wb.count_available_lsp_updates();

    let ext_badge = if lsp_updates > 0 {
        Some(pal.accent_amber)
    } else {
        None
    };
    let remote_badge = if remote_connected {
        Some(pal.accent_remote)
    } else if remote_connecting {
        Some(pal.accent_amber)
    } else {
        None
    };

    let rail_btn = |id: &'static str,
                    glyph: &'static str,
                    active: bool,
                    badge: Option<Hsla>,
                    on_click: Box<dyn Fn(&mut WorkbenchModel) + 'static>| {
        let m = model.clone();
        div()
            .id(id)
            .relative()
            .w(px(46.0))
            .h(px(44.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
            .text_size(px(16.0))
            .text_color(if active {
                pal.text_bright
            } else {
                pal.text_muted
            })
            .when(active, |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.0))
                        .bg(pal.accent_blue),
                )
            })
            .child(glyph)
            .when_some(badge, |el, dot| {
                el.child(
                    div()
                        .absolute()
                        .right(px(9.0))
                        .bottom(px(9.0))
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded_full()
                        .bg(dot)
                        .border_1()
                        .border_color(pal.bg_chrome),
                )
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                m.update(cx, |st, cx| {
                    st.close_transient_menus();
                    on_click(st);
                    cx.notify();
                });
            })
    };

    div()
        .w(px(46.0))
        .h_full()
        .flex_none()
        .bg(pal.bg_chrome)
        .border_r_1()
        .border_color(pal.border_subtle)
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .py(px(4.0))
        // Top group
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .child(rail_btn(
                    "ab_explorer",
                    "⧉",
                    sidebar_visible && sidebar_view == SidebarView::Explorer,
                    None,
                    Box::new(|st| {
                        if st.wb.sidebar_visible && st.wb.sidebar_view == SidebarView::Explorer {
                            st.wb.sidebar_visible = false;
                        } else {
                            st.wb.sidebar_visible = true;
                            st.wb.sidebar_view = SidebarView::Explorer;
                        }
                    }),
                ))
                .child(rail_btn(
                    "ab_search",
                    "⌕",
                    find_open,
                    None,
                    Box::new(|st| {
                        if st.wb.active_tab.is_some() {
                            st.wb.find_bar.open = !st.wb.find_bar.open;
                            st.wb.find_bar.request_focus = st.wb.find_bar.open;
                        } else {
                            st.wb
                                .show_toast("Open a file first to search inside it", false);
                        }
                    }),
                ))
                .child(rail_btn(
                    "ab_plugins",
                    "⊞",
                    sidebar_visible && sidebar_view == SidebarView::Plugins,
                    ext_badge,
                    Box::new(|st| {
                        if st.wb.sidebar_visible && st.wb.sidebar_view == SidebarView::Plugins {
                            st.wb.sidebar_visible = false;
                        } else {
                            st.wb.sidebar_visible = true;
                            st.wb.sidebar_view = SidebarView::Plugins;
                        }
                    }),
                ))
                .child(rail_btn(
                    "ab_remote",
                    "⇄",
                    remote_connected,
                    remote_badge,
                    Box::new(|st| {
                        st.wb.connect_modal.open = true;
                    }),
                ))
                .child(rail_btn(
                    "ab_run",
                    "▷",
                    false,
                    None,
                    Box::new(|st| {
                        if st.wb.connection_info.is_some() {
                            st.wb.quick_run.open = true;
                            st.wb.quick_run.request_focus = true;
                        } else {
                            st.wb.connect_modal.open = true;
                            st.wb.show_toast(
                                "Connect a remote host to run remote commands",
                                false,
                            );
                        }
                    }),
                )),
        )
        // Bottom utility group
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .child(rail_btn(
                    "ab_terminal",
                    ">_",
                    terminal_visible,
                    None,
                    Box::new(|st| {
                        st.wb.terminal_visible = !st.wb.terminal_visible;
                    }),
                ))
                .child(rail_btn(
                    "ab_settings",
                    "⚙",
                    settings_open,
                    None,
                    Box::new(|st| {
                        st.wb.settings_open = !st.wb.settings_open;
                    }),
                )),
        )
}
