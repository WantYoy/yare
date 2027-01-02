#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod editor_element;
mod measurer;
mod platform;
mod theme;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    App, Bounds, Context, ElementId, Entity, FocusHandle, Focusable, MouseButton, Render,
    SharedString, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use yare_remote::EntryKind;
use yare_syntax::GrammarBackend;
use yare_workbench::state::{DialogKind, TabSource};
use yare_workbench::{RepaintNotifier, Workbench, crash};

use crate::editor_element::{EditorHostState, SweetEditorElement};
use crate::measurer::GpuiMeasurerFactory;
use crate::theme::{GpuiPalette, resolve_monospace_font_family, resolve_ui_font_family};

/// Event-driven wakeup bridge from `yare-workbench` background Tokio tasks into GPUI's foreground
/// render loop (zero polling while idle).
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

struct WorkbenchShell {
    editor_host: Entity<EditorHostState>,
    focus_handle: FocusHandle,
}

impl WorkbenchShell {
    fn new(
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

        let mut wb = Workbench::new(notifier, measurer_factory, startup_paths);
        if wb.tabs.is_empty() {
            // Open a clean starter scratch buffer so selection, folding, and CJK IME can be
            // tested immediately even when launched without CLI file arguments.
            let sample = "\
#if defined(TARGET_AMD64) || defined(TARGET_ARM64)
#include \"vxsort/do_vxsort.h\"
#define USE_VXSORT
#else
// yare GPUI + SweetEditor PoC
// Try selecting `vxsort`, folding blocks (Ctrl+Shift+[ / ]), scrolling, and Chinese IME input!
#endif

fn main() {
    let greeting = \"你好，GPUI + SweetEditor!\";
    for i in 0..5 {
        println!(\"{greeting} #{i}\");
    }
}
";
            wb.create_editor_tab(
                TabSource::Untitled { index: 1 },
                sample.to_string(),
                false,
            );
            wb.next_untitled_id = 2;
        }

        let editor_focus = cx.focus_handle();
        let editor_host = cx.new(|_| EditorHostState {
            workbench: wb,
            font_family,
            ui_font_family,
            focus_handle: editor_focus.clone(),
            last_canvas_bounds: None,
            last_pointer_pos: None,
        });

        // Focus the editor immediately on launch.
        window.focus(&editor_focus, cx);

        // Background pump bridging `Workbench` wakeups, caret blink, and debounced syntax refreshes.
        let host_weak = editor_host.downgrade();
        cx.spawn(async move |shell_weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;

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
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    }
                    let Some(host_entity) = host_weak.upgrade() else {
                        return false;
                    };
                    let mut should_notify = woke;
                    host_entity.update(cx, |host, cx| {
                        let prev_tabs = host.workbench.tabs.len();
                        let prev_rev = host.workbench.theme_revision;
                        host.workbench.drain_events();
                        host.workbench.refresh_debounced_syntax();
                        host.workbench.sync_tabs_to_lsp();
                        if host.workbench.tabs.len() != prev_tabs
                            || host.workbench.theme_revision != prev_rev
                        {
                            should_notify = true;
                        }
                        if should_notify {
                            cx.notify();
                        }
                    });
                    if should_notify
                        && let Some(shell) = shell_weak.upgrade()
                    {
                        shell.update(cx, |_, cx| cx.notify());
                    }
                    true
                });
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        let focus_handle = cx.focus_handle();
        Self {
            editor_host,
            focus_handle,
        }
    }

    fn render_top_bar(&self, pal: GpuiPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let host = self.editor_host.read(cx);
        let tabs_meta: Vec<(usize, String, bool, bool)> = host
            .workbench
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| (i, t.title.clone(), t.dirty, host.workbench.active_tab == Some(i)))
            .collect();
        let wrap_on = host.workbench.config.editor.wrap_lines;
        let host_entity = self.editor_host.clone();

        div()
            .h(px(36.0))
            .w_full()
            .bg(pal.bg_chrome)
            .border_b_1()
            .border_color(pal.border_subtle)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.accent_cyan)
                            .pr_2()
                            .child("yare · GPUI"),
                    )
                    .children(tabs_meta.into_iter().map(|(idx, title, dirty, active)| {
                        let select_host = host_entity.clone();
                        let close_host = host_entity.clone();
                        let label = if dirty {
                            format!("{title} •")
                        } else {
                            title
                        };
                        div()
                            .id(ElementId::Name(format!("gpui_tab_{idx}").into()))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(if active {
                                pal.bg_editor
                            } else {
                                pal.bg_tab_inactive
                            })
                            .border_1()
                            .border_color(if active {
                                pal.border_strong
                            } else {
                                gpui::Hsla::transparent_black()
                            })
                            .text_xs()
                            .text_color(if active {
                                pal.text_bright
                            } else {
                                pal.text_secondary
                            })
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |_, _, window, cx| {
                                    let focus = select_host.read(cx).focus_handle.clone();
                                    select_host.update(cx, |h, cx| {
                                        h.workbench.active_tab = Some(idx);
                                        if let Some(tab) = h.workbench.tabs.get_mut(idx) {
                                            tab.render_model = None;
                                        }
                                        cx.notify();
                                    });
                                    window.focus(&focus, cx);
                                    cx.notify();
                                }),
                            )
                            .child(label)
                            .child(
                                div()
                                    .id(ElementId::Name(format!("gpui_tab_close_{idx}").into()))
                                    .px(px(3.0))
                                    .rounded(px(3.0))
                                    .text_color(pal.text_muted)
                                    .hover(|s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |_, _, _, cx| {
                                            cx.stop_propagation();
                                            close_host.update(cx, |h, cx| {
                                                h.workbench.close_tab_immediate(idx);
                                                cx.notify();
                                            });
                                            cx.notify();
                                        }),
                                    )
                                    .child("×"),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(top_action_btn(
                        "open_file",
                        "Open File",
                        pal,
                        cx.listener({
                            let h = host_entity.clone();
                            move |_, _, _, cx| {
                                h.update(cx, |st, _| {
                                    st.workbench.spawn_file_dialog(DialogKind::OpenFile);
                                });
                            }
                        }),
                    ))
                    .child(top_action_btn(
                        "open_folder",
                        "Open Folder",
                        pal,
                        cx.listener({
                            let h = host_entity.clone();
                            move |_, _, _, cx| {
                                h.update(cx, |st, _| {
                                    st.workbench.spawn_file_dialog(DialogKind::OpenFolder);
                                });
                            }
                        }),
                    ))
                    .child(top_action_btn(
                        "toggle_wrap",
                        if wrap_on { "Wrap: On" } else { "Wrap: Off" },
                        pal,
                        cx.listener({
                            let h = host_entity.clone();
                            move |_, _, _, cx| {
                                h.update(cx, |st, cx| {
                                    st.workbench.toggle_word_wrap();
                                    cx.notify();
                                });
                                cx.notify();
                            }
                        }),
                    ))
                    .child(top_action_btn(
                        "fold_all",
                        "Fold All",
                        pal,
                        cx.listener({
                            let h = host_entity.clone();
                            move |_, _, _, cx| {
                                h.update(cx, |st, cx| {
                                    if let Some(tab) = st.active_tab_mut() {
                                        let _ = tab.editor.fold_all();
                                        tab.render_model = None;
                                    }
                                    cx.notify();
                                });
                                cx.notify();
                            }
                        }),
                    ))
                    .child(top_action_btn(
                        "unfold_all",
                        "Unfold",
                        pal,
                        cx.listener({
                            let h = host_entity.clone();
                            move |_, _, _, cx| {
                                h.update(cx, |st, cx| {
                                    if let Some(tab) = st.active_tab_mut() {
                                        let _ = tab.editor.unfold_all();
                                        tab.render_model = None;
                                    }
                                    cx.notify();
                                });
                                cx.notify();
                            }
                        }),
                    )),
            )
    }

    fn render_sidebar(
        &self,
        pal: GpuiPalette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let host = self.editor_host.read(cx);
        let root = host.workbench.local_tree.root_dir.clone();
        if root.is_empty() {
            return None;
        }
        let entries = host
            .workbench
            .local_tree
            .children
            .get(&root)
            .cloned()
            .unwrap_or_default();
        let host_entity = self.editor_host.clone();

        Some(
            div()
                .w(px(240.0))
                .h_full()
                .bg(pal.bg_sidebar)
                .border_r_1()
                .border_color(pal.border_subtle)
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .border_b_1()
                        .border_color(pal.border_subtle)
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(pal.text_secondary)
                        .child(SharedString::from(
                            std::path::Path::new(&root)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&root)
                                .to_string(),
                        )),
                )
                .child(
                    div()
                        .id("gpui_sidebar_files")
                        .flex_1()
                        .overflow_y_scroll()
                        .p_1()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .children(entries.into_iter().take(200).enumerate().map(|(i, entry)| {
                            let is_dir = entry.kind == EntryKind::Directory;
                            let path = entry.path.clone();
                            let h = host_entity.clone();
                            let prefix = if is_dir { "▸ " } else { "  " };
                            div()
                                .id(ElementId::Name(format!("gpui_tree_{i}").into()))
                                .px_2()
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(if is_dir {
                                    pal.text_secondary
                                } else {
                                    pal.text_primary
                                })
                                .hover(|s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_, _, window, cx| {
                                        let focus = h.read(cx).focus_handle.clone();
                                        h.update(cx, |st, cx| {
                                            if is_dir {
                                                st.workbench.open_local_folder(PathBuf::from(&path));
                                            } else {
                                                st.workbench.open_local_file(PathBuf::from(&path));
                                            }
                                            cx.notify();
                                        });
                                        window.focus(&focus, cx);
                                        cx.notify();
                                    }),
                                )
                                .child(format!("{prefix}{}", entry.name))
                        })),
                ),
        )
    }

    fn render_status_bar(&self, pal: GpuiPalette, cx: &Context<Self>) -> impl IntoElement {
        let host = self.editor_host.read(cx);
        let font_size = host.workbench.config.editor.font_size;
        let tab_size = host.workbench.config.editor.tab_size;
        let theme_label = host
            .workbench
            .resolved_active_theme_id()
            .and_then(|id| {
                host.workbench
                    .plugins
                    .all_themes()
                    .into_iter()
                    .find(|t| t.id == id)
                    .map(|t| t.label)
            })
            .unwrap_or_else(|| "Minimal Default".to_string());

        let (left_info, right_info) = if let Some(tab) = host.active_tab() {
            let pos = tab.editor.cursor_position();
            let sel_len = tab.editor.selected_text().chars().count();
            let engine = match tab.active_grammar_engine {
                Some(GrammarBackend::SweetLine) => "SweetLine",
                Some(GrammarBackend::TextMate) => "TextMate",
                None => "Plain",
            };
            let sel_suffix = if sel_len > 0 {
                format!("  ({sel_len} selected)")
            } else {
                String::new()
            };
            (
                format!("{}  ·  {} [{}]", tab.path, tab.language_name, engine),
                format!(
                    "Ln {}, Col {}{}  ·  Spaces: {}  ·  {}px  ·  Theme: {}",
                    pos.line + 1,
                    pos.column + 1,
                    sel_suffix,
                    tab_size,
                    font_size as i32,
                    theme_label
                ),
            )
        } else {
            (
                "No open file".to_string(),
                format!("{}px  ·  Theme: {}", font_size as i32, theme_label),
            )
        };

        div()
            .h(px(24.0))
            .w_full()
            .bg(pal.bg_chrome)
            .border_t_1()
            .border_color(pal.border_subtle)
            .px_3()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(pal.text_secondary)
            .child(left_info)
            .child(right_info)
    }
}

fn top_action_btn(
    id: &'static str,
    label: &'static str,
    pal: GpuiPalette,
    on_click: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(ElementId::Name(id.into()))
        .px_2()
        .py(px(3.0))
        .rounded(px(4.0))
        .bg(pal.bg_elevated)
        .border_1()
        .border_color(pal.border_subtle)
        .text_xs()
        .text_color(pal.text_secondary)
        .hover(|s| s.bg(pal.bg_hover).text_color(pal.text_bright))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, on_click)
        .child(label)
}

impl Focusable for WorkbenchShell {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for WorkbenchShell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host_read = self.editor_host.read(cx);
        let pal = GpuiPalette::from(host_read.workbench.active_theme);
        let ui_font = host_read.ui_font_family.clone();
        let editor_focus = host_read.focus_handle.clone();
        let host_for_events = self.editor_host.clone();

        let sidebar = self.render_sidebar(pal, cx);

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(pal.bg_editor)
            .font_family(ui_font)
            .text_color(pal.text_primary)
            .child(self.render_top_bar(pal, cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .children(sidebar)
                    .child(
                        div()
                            .id("yare_gpui_editor_container")
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .track_focus(&editor_focus)
                            .on_mouse_down(MouseButton::Left, {
                                let h = host_for_events.clone();
                                move |ev, window, cx| {
                                    h.update(cx, |st, cx| st.handle_mouse_down(ev, window, cx));
                                }
                            })
                            .on_mouse_down(MouseButton::Right, {
                                let h = host_for_events.clone();
                                move |ev, window, cx| {
                                    h.update(cx, |st, cx| st.handle_mouse_down(ev, window, cx));
                                }
                            })
                            .on_mouse_move({
                                let h = host_for_events.clone();
                                move |ev, window, cx| {
                                    h.update(cx, |st, cx| st.handle_mouse_move(ev, window, cx));
                                }
                            })
                            .on_mouse_up(MouseButton::Left, {
                                let h = host_for_events.clone();
                                move |ev, window, cx| {
                                    h.update(cx, |st, cx| st.handle_mouse_up(ev, window, cx));
                                }
                            })
                            .on_mouse_up_out(MouseButton::Left, {
                                let h = host_for_events.clone();
                                move |ev, window, cx| {
                                    h.update(cx, |st, cx| st.handle_mouse_up(ev, window, cx));
                                }
                            })
                            .on_scroll({
                                let h = host_for_events.clone();
                                move |ev, window, cx| {
                                    h.update(cx, |st, cx| st.handle_scroll(ev, window, cx));
                                }
                            })
                            .on_key_down({
                                let h = host_for_events.clone();
                                move |ev, window, cx| {
                                    h.update(cx, |st, cx| st.handle_key_down(ev, window, cx));
                                }
                            })
                            .child(SweetEditorElement {
                                host: self.editor_host.clone(),
                            }),
                    ),
            )
            .child(self.render_status_bar(pal, cx))
    }
}

fn main() {
    crash::install_panic_hook();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let startup_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            let bounds = Bounds::centered(None, size(px(1360.0), px(840.0)), cx);
            let paths = startup_paths.clone();
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("yare — GPUI Preview".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| WorkbenchShell::new(paths, window, cx)),
            );
            cx.spawn(async move |cx| {
                if let Err(err) = opening.await {
                    crash::report_fatal_error(
                        "yare (GPUI) — Startup Failed",
                        &format!("Failed to open GPUI window:\n{err}"),
                    );
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
