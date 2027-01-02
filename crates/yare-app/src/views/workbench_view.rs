use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, ClipboardItem, Context, CursorStyle, Entity, ExternalPaths, FocusHandle,
    Focusable, KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, Render, Window, div,
    prelude::*, px,
};
use yare_workbench::state::{DialogKind, LspScope, SidebarView};
use yare_workbench::{RepaintNotifier, Workbench, crash};

use crate::elements::sweet_editor::{EditorInputTarget, SweetEditorElement, tick_editor_timers};
use crate::elements::terminal::{TerminalInputTarget, flush_pending_terminal_resizes};
use crate::inputs::InputRegistry;
use crate::measurer::GpuiMeasurerFactory;
use crate::model::{DragSplitter, WorkbenchModel};
use crate::theme::{
    GpuiPalette, resolve_monospace_font_family, resolve_ui_font_family, sync_gpui_component_theme,
};
use crate::views::{
    activity_bar::render_activity_bar,
    bottom_panel::{render_bottom_panel, render_terminal_context_menu},
    connect_modal::render_connect_overlays,
    extension_detail::render_extension_detail,
    file_tree::{render_file_tree, render_file_tree_context_menu, render_fs_dialog},
    lsp_overlays::render_lsp_overlays,
    modals::render_app_modals,
    plugins_view::render_plugins_panel,
    status_bar::{render_status_bar, render_status_bar_dropdown},
    tab_bar::{
        render_breadcrumb_bar, render_find_bar, render_highlighter_conflict_banner, render_tab_bar,
    },
    title_bar::{render_title_bar, render_top_menu_dropdown},
    welcome_view::render_welcome_view,
};

/// Event-driven wakeup bridge from `yare-workbench` background Tokio tasks into GPUI's foreground
/// render loop.
struct GpuiRepaintNotifier {
    wake_tx: std::sync::mpsc::Sender<Option<Duration>>,
    clipboard_tx: Mutex<Option<std::sync::mpsc::Sender<String>>>,
}

impl RepaintNotifier for GpuiRepaintNotifier {
    fn request_repaint(&self) {
        let _ = self.wake_tx.send(None);
    }

    fn request_repaint_after(&self, delay: Duration) {
        let _ = self.wake_tx.send(Some(delay));
    }

    fn copy_text(&self, text: String) {
        if let Ok(guard) = self.clipboard_tx.lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(text);
        }
    }
}

pub struct WorkbenchView {
    pub model: Entity<WorkbenchModel>,
    editor_target: Entity<EditorInputTarget>,
    terminal_target: Entity<TerminalInputTarget>,
    inputs: InputRegistry,
    focus_handle: FocusHandle,
}

impl WorkbenchView {
    pub fn new(
        startup_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text_system = cx.text_system().clone();
        let font_family = resolve_monospace_font_family(&text_system);
        let ui_font_family = resolve_ui_font_family(&text_system);

        let (wake_tx, wake_rx) = std::sync::mpsc::channel::<Option<Duration>>();
        let (clip_tx, clip_rx) = std::sync::mpsc::channel::<String>();
        let notifier = Arc::new(GpuiRepaintNotifier {
            wake_tx,
            clipboard_tx: Mutex::new(Some(clip_tx)),
        });
        let measurer_factory = Arc::new(GpuiMeasurerFactory::new(
            text_system,
            font_family.clone(),
        ));

        let wb = Workbench::new(notifier, measurer_factory, startup_paths);
        sync_gpui_component_theme(wb.active_theme, &ui_font_family, &font_family, cx);

        let model = cx.new(|_| WorkbenchModel::new(wb, font_family, ui_font_family));
        let editor_focus = cx.focus_handle();
        let terminal_focus = cx.focus_handle();
        let editor_target = cx.new(|_| EditorInputTarget::new(model.clone(), editor_focus.clone()));
        let terminal_target =
            cx.new(|_| TerminalInputTarget::new(model.clone(), terminal_focus.clone()));
        let inputs = InputRegistry::new(model.clone(), window, cx);
        let focus_handle = cx.focus_handle();

        // Re-render WorkbenchView whenever WorkbenchModel notifies
        cx.observe(&model, |_, _, cx| cx.notify()).detach();

        if !model.read(cx).wb.tabs.is_empty() {
            window.focus(&editor_focus, cx);
        } else {
            window.focus(&focus_handle, cx);
        }

        // Background pump bridging Tokio events, debounced syntax/LSP, transport upgrades,
        // mouse-dwell hover, terminal resize debounce, and caret blink.
        let model_weak = model.downgrade();
        let editor_focus_bg = editor_focus.clone();
        cx.spawn(async move |view_weak, cx| {
            let mut tick_count: u64 = 0;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;
                tick_count = tick_count.wrapping_add(1);

                let mut woke = false;
                while wake_rx.try_recv().is_ok() {
                    woke = true;
                }
                let mut clips = Vec::new();
                while let Ok(c) = clip_rx.try_recv() {
                    clips.push(c);
                }

                let keep_going = cx.update(|cx| {
                    for text in clips {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    let Some(model_ent) = model_weak.upgrade() else {
                        return false;
                    };
                    let mut should_notify = woke;
                    model_ent.update(cx, |m, cx| {
                        let _ = crash::run_guarded("Workbench background tick", || {
                            let prev_tabs = m.wb.tabs.len();
                            let prev_rev = m.wb.theme_revision;
                            let prev_toast = m.wb.toast.is_some();

                            m.wb.drain_events();

                            // Reflect live Relay -> P2P QUIC upgrades
                            if let Some(backend) = &m.wb.backend {
                                let live_info = backend.connection_info();
                                if m.wb
                                    .connection_info
                                    .as_ref()
                                    .is_some_and(|prev| prev.label != live_info.label)
                                {
                                    let label = live_info.label.clone();
                                    m.wb.connection_info = Some(live_info);
                                    m.wb.relay_upgrade_poll_until = None;
                                    if label.starts_with("⚡ P2P:") {
                                        m.wb.show_toast(
                                            format!("Upgraded to Direct P2P QUIC ({label})"),
                                            false,
                                        );
                                    }
                                    should_notify = true;
                                } else if let Some(dl) = m.wb.relay_upgrade_poll_until
                                    && Instant::now() >= dl
                                {
                                    m.wb.relay_upgrade_poll_until = None;
                                }
                            }

                            m.wb.refresh_debounced_syntax();
                            m.wb.sync_tabs_to_lsp();

                            // Workspace symbol query debounce (140ms)
                            if m.wb.workspace_symbol.open
                                && let Some(changed_at) = m.wb.workspace_symbol.query_changed_at
                                && changed_at.elapsed() >= Duration::from_millis(140)
                            {
                                m.wb.workspace_symbol.query_changed_at = None;
                                if let Some(scope) = m.wb.workspace_symbol.scope
                                    && m.wb.workspace_symbol.query
                                        != m.wb.workspace_symbol.last_queried
                                {
                                    let q = m.wb.workspace_symbol.query.clone();
                                    m.wb.dispatch_workspace_symbol_query(scope, q);
                                    should_notify = true;
                                }
                            }

                            // Expire transient toast after 4 seconds
                            if let Some(t) = &m.wb.toast
                                && t.created_at.elapsed() >= Duration::from_secs(4)
                            {
                                m.wb.toast = None;
                                should_notify = true;
                            }

                            if tick_editor_timers(m, cx) {
                                should_notify = true;
                            }
                            flush_pending_terminal_resizes(m);

                            if m.wb.tabs.len() != prev_tabs
                                || m.wb.theme_revision != prev_rev
                                || m.wb.toast.is_some() != prev_toast
                            {
                                should_notify = true;
                            }
                        });

                        // Capture any panic reports caught in background/UI guarded blocks
                        let reports = crash::take_pending_reports();
                        if !reports.is_empty() {
                            for r in reports {
                                if m.wb.crash_reports.len() >= 16 {
                                    m.wb.crash_reports.remove(0);
                                }
                                m.wb.crash_reports.push(r);
                            }
                            m.wb.crash_modal_open = true;
                            should_notify = true;
                        }

                        // Gentle caret blink cadence (~512ms) when editor has an open tab
                        if tick_count.is_multiple_of(16) && m.wb.active_tab.is_some() {
                            let _ = &editor_focus_bg;
                            should_notify = true;
                        }

                        if should_notify {
                            cx.notify();
                        }
                    });
                    if should_notify
                        && let Some(view) = view_weak.upgrade()
                    {
                        view.update(cx, |_, cx| cx.notify());
                    }
                    true
                });
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        Self {
            model,
            editor_target,
            terminal_target,
            inputs,
            focus_handle,
        }
    }

    /// Gracefully shuts down local LSP servers and disconnects any remote session on window close.
    pub fn shutdown_model(model: &Entity<WorkbenchModel>, cx: &mut App) {
        model.update(cx, |m, _| {
            m.wb.shutdown_lsp_scope(LspScope::Local);
            m.wb.disconnect();
        });
    }

    fn handle_global_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let mods = ks.modifiers;
        let primary = mods.control || mods.platform;
        let key = ks.key.as_str();
        let editor_focused = self.editor_target.read(cx).focus_handle.is_focused(window);

        self.model.update(cx, |m, cx| {
            // Escape closes active popovers/modals cleanly
            if key == "escape" && !primary && !mods.alt {
                if m.open_top_menu.is_some()
                    || m.open_status_menu.is_some()
                    || m.file_tree_context.is_some()
                    || m.terminal_context.is_some()
                {
                    m.close_transient_menus();
                    cx.notify();
                    return;
                }
                if m.wb.rename_modal.open {
                    m.wb.rename_modal.open = false;
                    cx.notify();
                    return;
                }
                if m.wb.symbol_outline.open {
                    m.wb.symbol_outline.open = false;
                    cx.notify();
                    return;
                }
                if m.wb.workspace_symbol.open {
                    m.wb.workspace_symbol.open = false;
                    cx.notify();
                    return;
                }
                if m.wb.call_hierarchy.open {
                    m.wb.call_hierarchy.open = false;
                    cx.notify();
                    return;
                }
                if m.wb.quick_run.open {
                    m.wb.quick_run.open = false;
                    cx.notify();
                    return;
                }
                if m.wb.path_prompt.is_some() {
                    m.wb.path_prompt = None;
                    cx.notify();
                    return;
                }
                if m.wb.connect_modal.open && m.wb.connect_modal.pending_host_key.is_none() {
                    m.wb.connect_modal.open = false;
                    cx.notify();
                    return;
                }
                if m.wb.settings_open {
                    m.wb.settings_open = false;
                    cx.notify();
                    return;
                }
                if m.wb.find_bar.open {
                    m.wb.find_bar.open = false;
                    m.wb.find_bar.last_state = None;
                    if let Some(i) = m.wb.active_tab
                        && let Some(t) = m.wb.tabs.get_mut(i)
                    {
                        let _ = t.editor.clear_search();
                        t.render_model = None;
                    }
                    cx.notify();
                    return;
                }
            }

            // Up/Down navigation for open Symbol Outline / Workspace Symbols / Call Hierarchy
            if !primary && !mods.alt && (key == "down" || key == "up") {
                if m.wb.symbol_outline.open {
                    let q = m.wb.symbol_outline.query.trim().to_ascii_lowercase();
                    let len = m
                        .wb
                        .symbol_outline
                        .symbols
                        .iter()
                        .filter(|s| {
                            q.is_empty()
                                || s.name.to_ascii_lowercase().contains(&q)
                                || s.container_name
                                    .as_deref()
                                    .is_some_and(|c| c.to_ascii_lowercase().contains(&q))
                        })
                        .count();
                    if len > 0 {
                        m.wb.symbol_outline.selected = if key == "down" {
                            (m.wb.symbol_outline.selected + 1) % len
                        } else if m.wb.symbol_outline.selected == 0 {
                            len - 1
                        } else {
                            m.wb.symbol_outline.selected - 1
                        };
                        cx.notify();
                        return;
                    }
                }
                if m.wb.workspace_symbol.open && !m.wb.workspace_symbol.results.is_empty() {
                    let len = m.wb.workspace_symbol.results.len();
                    m.wb.workspace_symbol.selected = if key == "down" {
                        (m.wb.workspace_symbol.selected + 1) % len
                    } else if m.wb.workspace_symbol.selected == 0 {
                        len - 1
                    } else {
                        m.wb.workspace_symbol.selected - 1
                    };
                    cx.notify();
                    return;
                }
                if m.wb.call_hierarchy.open && !m.wb.call_hierarchy.calls.is_empty() {
                    let len = m.wb.call_hierarchy.calls.len();
                    m.wb.call_hierarchy.selected = if key == "down" {
                        (m.wb.call_hierarchy.selected + 1) % len
                    } else if m.wb.call_hierarchy.selected == 0 {
                        len - 1
                    } else {
                        m.wb.call_hierarchy.selected - 1
                    };
                    cx.notify();
                    return;
                }
            }

            // Global IDE shortcuts
            if (key == "f5" || (primary && mods.shift && key == "r"))
                && m.wb.connection_info.is_some()
            {
                m.wb.quick_run.open = true;
                m.wb.quick_run.request_focus = true;
                cx.notify();
                return;
            }
            if primary && !mods.alt && (key == "`" || (!mods.shift && key == "j")) {
                m.wb.terminal_visible = !m.wb.terminal_visible;
                cx.notify();
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "b" {
                m.wb.sidebar_visible = !m.wb.sidebar_visible;
                cx.notify();
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "n" {
                m.wb.extension_detail = None;
                m.wb.create_untitled_tab();
                m.wb.pending_editor_focus = true;
                cx.notify();
                return;
            }
            if primary && mods.shift && !mods.alt && key == "o" && !editor_focused {
                m.wb.spawn_file_dialog(DialogKind::OpenFolder);
                cx.notify();
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "o" {
                m.wb.spawn_file_dialog(DialogKind::OpenFile);
                cx.notify();
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "t" && !editor_focused {
                m.wb.open_workspace_symbols();
                cx.notify();
                return;
            }
            if primary && mods.shift && !mods.alt && key == "s" && !editor_focused {
                if let Some(idx) = m.wb.active_tab {
                    m.wb.spawn_file_dialog(DialogKind::SaveAs { tab_index: idx });
                    cx.notify();
                }
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "s" && !editor_focused {
                if let Some(idx) = m.wb.active_tab {
                    m.wb.request_save_tab(idx);
                    cx.notify();
                }
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "w" {
                if let Some(idx) = m.wb.active_tab {
                    m.wb.request_close_tab(idx);
                    cx.notify();
                }
                return;
            }
            if primary && mods.shift && !mods.alt && key == "x" {
                if m.wb.sidebar_visible && m.wb.sidebar_view == SidebarView::Plugins {
                    m.wb.sidebar_visible = false;
                } else {
                    m.wb.sidebar_visible = true;
                    m.wb.sidebar_view = SidebarView::Plugins;
                }
                cx.notify();
                return;
            }
            if mods.alt && !primary && !mods.shift && key == "z" {
                m.wb.toggle_word_wrap();
                cx.notify();
            }
        });
    }

    fn handle_splitter_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            let Some(drag) = m.active_splitter else {
                return;
            };
            match drag {
                DragSplitter::Sidebar {
                    start_x,
                    start_width,
                } => {
                    let dx = f32::from(ev.position.x) as i32 - start_x;
                    m.sidebar_width = (start_width + dx).clamp(170, 520) as f32;
                    cx.notify();
                }
                DragSplitter::BottomPanel {
                    start_y,
                    start_height,
                } => {
                    let dy = start_y - f32::from(ev.position.y) as i32;
                    m.bottom_height = (start_height + dy).clamp(110, 520) as f32;
                    cx.notify();
                }
            }
        });
    }

    fn handle_splitter_up(&mut self, _ev: &MouseUpEvent, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            if m.active_splitter.take().is_some() {
                cx.notify();
            }
        });
    }
}

impl Focusable for WorkbenchView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for WorkbenchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 1. Sync external theme into gpui-component global Theme whenever theme_revision changes
        //    and record the current client-decorated frame shadow inset for overlay positioning.
        let win_pad = gpui_component::window_paddings(window);
        let (theme_changed, wt, ui_font, mono_font, focus_ed, focus_term) =
            self.model.update(cx, |m, _| {
                m.frame_inset = gpui::point(win_pad.left, win_pad.top);
                let changed = m.applied_theme_revision != m.wb.theme_revision;
                if changed {
                    m.applied_theme_revision = m.wb.theme_revision;
                }
                let f_ed = std::mem::take(&mut m.wb.pending_editor_focus);
                let f_term = std::mem::take(&mut m.wb.pending_terminal_focus);
                (
                    changed,
                    m.wb.active_theme,
                    m.ui_font_family.clone(),
                    m.font_family.clone(),
                    f_ed,
                    f_term,
                )
            });
        if theme_changed {
            sync_gpui_component_theme(wt, &ui_font, &mono_font, cx);
        }

        // 2. Sync programmatic string updates & one-shot focus flags into native Inputs
        self.inputs.sync_from_model(&self.model, window, cx);

        if focus_ed {
            let ef = self.editor_target.read(cx).focus_handle.clone();
            window.focus(&ef, cx);
        } else if focus_term {
            let tf = self.terminal_target.read(cx).focus_handle.clone();
            window.focus(&tf, cx);
        }

        let pal = GpuiPalette::from(wt);
        let st = self.model.read(cx);
        let sidebar_visible = st.wb.sidebar_visible;
        let sidebar_view = st.wb.sidebar_view;
        let sidebar_width = st.sidebar_width;
        let terminal_visible = st.wb.terminal_visible;
        let bottom_height = st.bottom_height;
        let has_ext_detail = st.wb.extension_detail.is_some();
        let has_active_tab = st
            .wb
            .active_tab
            .is_some_and(|i| i < st.wb.tabs.len());

        let editor_focus = self.editor_target.read(cx).focus_handle.clone();

        // Sidebar panel + vertical resize splitter
        let sidebar_el: Option<AnyElement> = if sidebar_visible {
            let content: AnyElement = match sidebar_view {
                SidebarView::Explorer => {
                    render_file_tree(&self.model, &self.inputs, &editor_focus, pal, cx)
                        .into_any_element()
                }
                SidebarView::Plugins => {
                    render_plugins_panel(&self.model, &self.inputs, pal, cx).into_any_element()
                }
            };
            let m_drag = self.model.clone();
            Some(
                div()
                    .h_full()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .w(px(sidebar_width))
                            .h_full()
                            .flex_none()
                            .bg(pal.bg_sidebar)
                            .overflow_hidden()
                            .child(content),
                    )
                    .child(
                        div()
                            .id("yare_sidebar_splitter")
                            .w(px(4.0))
                            .h_full()
                            .flex_none()
                            .cursor(CursorStyle::ResizeLeftRight)
                            .bg(pal.border_subtle)
                            .hover(move |s| s.bg(pal.accent_blue))
                            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                                cx.stop_propagation();
                                m_drag.update(cx, |m, _| {
                                    m.active_splitter = Some(DragSplitter::Sidebar {
                                        start_x: f32::from(ev.position.x) as i32,
                                        start_width: m.sidebar_width as i32,
                                    });
                                });
                            }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        // Central editor / extension detail / welcome area
        let central_body: AnyElement = if has_ext_detail {
            render_extension_detail(&self.model, &self.inputs, pal, cx)
                .unwrap_or_else(|| div().into_any_element())
        } else if has_active_tab {
            let et_down_l = self.editor_target.clone();
            let et_down_r = self.editor_target.clone();
            let et_move = self.editor_target.clone();
            let et_up = self.editor_target.clone();
            let et_up_out = self.editor_target.clone();
            let et_scroll = self.editor_target.clone();
            let et_key = self.editor_target.clone();

            div()
                .flex_1()
                .w_full()
                .min_h_0()
                .flex()
                .flex_col()
                .children(render_breadcrumb_bar(&self.model, pal, cx))
                .children(render_highlighter_conflict_banner(&self.model, pal, cx))
                .children(render_find_bar(&self.model, &self.inputs, pal, cx))
                .child(
                    div()
                        .id("yare_editor_canvas_host")
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .track_focus(&editor_focus)
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            et_down_l.update(cx, |t, cx| t.handle_mouse_down(ev, window, cx));
                        })
                        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                            et_down_r.update(cx, |t, cx| t.handle_mouse_down(ev, window, cx));
                        })
                        .on_mouse_move(move |ev, window, cx| {
                            et_move.update(cx, |t, cx| t.handle_mouse_move(ev, window, cx));
                        })
                        .on_mouse_up(MouseButton::Left, move |ev, window, cx| {
                            et_up.update(cx, |t, cx| t.handle_mouse_up(ev, window, cx));
                        })
                        .on_mouse_up_out(MouseButton::Left, move |ev, window, cx| {
                            et_up_out.update(cx, |t, cx| t.handle_mouse_up(ev, window, cx));
                        })
                        .on_scroll(move |ev, window, cx| {
                            et_scroll.update(cx, |t, cx| t.handle_scroll(ev, window, cx));
                        })
                        .on_key_down(move |ev, window, cx| {
                            et_key.update(cx, |t, cx| t.handle_key_down(ev, window, cx));
                        })
                        .child(SweetEditorElement {
                            model: self.model.clone(),
                            input_target: self.editor_target.clone(),
                        }),
                )
                .into_any_element()
        } else {
            render_welcome_view(&self.model, pal, cx).into_any_element()
        };

        // Bottom collapsible panel (Problems / References / Terminal) + horizontal resize splitter
        let bottom_panel_el: Option<AnyElement> = if terminal_visible {
            let m_drag = self.model.clone();
            Some(
                div()
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("yare_bottom_splitter")
                            .w_full()
                            .h(px(4.0))
                            .flex_none()
                            .cursor(CursorStyle::ResizeUpDown)
                            .bg(pal.border_subtle)
                            .hover(move |s| s.bg(pal.accent_blue))
                            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                                cx.stop_propagation();
                                m_drag.update(cx, |m, _| {
                                    m.active_splitter = Some(DragSplitter::BottomPanel {
                                        start_y: f32::from(ev.position.y) as i32,
                                        start_height: m.bottom_height as i32,
                                    });
                                });
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(bottom_height))
                            .flex_none()
                            .child(render_bottom_panel(
                                &self.model,
                                &self.terminal_target,
                                pal,
                                cx,
                            )),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        // Collect floating popovers, context menus, LSP overlays, and modals in z-order
        let mut floating: Vec<AnyElement> = Vec::new();
        if let Some(el) = render_top_menu_dropdown(&self.model, pal, cx) {
            floating.push(el);
        }
        if let Some(el) = render_status_bar_dropdown(&self.model, pal, cx) {
            floating.push(el);
        }
        if let Some(el) = render_file_tree_context_menu(&self.model, pal, cx) {
            floating.push(el);
        }
        if let Some(el) = render_terminal_context_menu(&self.model, pal, cx) {
            floating.push(el);
        }
        floating.extend(render_lsp_overlays(&self.model, &self.inputs, pal, cx));
        if let Some(el) = render_fs_dialog(&self.model, &self.inputs, pal, cx) {
            floating.push(el);
        }
        floating.extend(render_app_modals(&self.model, &self.inputs, pal, cx));
        floating.extend(render_connect_overlays(&self.model, &self.inputs, pal, cx));

        let m_dismiss = self.model.clone();
        let m_drop = self.model.clone();

        div()
            .id("yare_workbench_root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(pal.bg_editor)
            .font_family(ui_font)
            .text_color(pal.text_primary)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_global_key_down))
            .on_mouse_move(cx.listener(|view, ev, _, cx| view.handle_splitter_move(ev, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, ev, _, cx| view.handle_splitter_up(ev, cx)),
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_dismiss.update(cx, |m, cx| {
                    if m.open_top_menu.is_some()
                        || m.open_status_menu.is_some()
                        || m.file_tree_context.is_some()
                        || m.terminal_context.is_some()
                    {
                        m.close_transient_menus();
                        cx.notify();
                    }
                });
            })
            .on_drop(move |paths: &ExternalPaths, _, cx| {
                m_drop.update(cx, |m, cx| {
                    for p in paths.paths() {
                        m.wb.open_local_path_auto(p);
                    }
                    cx.notify();
                });
            })
            // 1. Frameless integrated custom TitleBar
            .child(render_title_bar(&self.model, pal, cx))
            // 2. Main workspace row: ActivityBar | Sidebar | (Tabs + Editor/Detail/Welcome + BottomPanel)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(render_activity_bar(&self.model, pal, cx))
                    .children(sidebar_el)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .children(render_tab_bar(&self.model, &editor_focus, pal, cx))
                            .child(central_body)
                            .children(bottom_panel_el),
                    ),
            )
            // 3. Bottom Status Bar
            .child(render_status_bar(&self.model, pal, cx))
            // 4. Floating overlays & modals
            .children(floating)
    }
}
