use gpui::{
    AnyElement, App, ClipboardItem, Entity, FontWeight, Hsla, IntoElement, MouseButton,
    ParentElement, Styled, div, prelude::*, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;
use yare_remote::{parent_remote_path, save_config};
use yare_workbench::open_directory_in_os;
use yare_workbench::state::{DialogKind, TabSource};

use crate::inputs::{InputRegistry, submit_path_prompt};
use crate::model::WorkbenchModel;
use crate::theme::GpuiPalette;

/// Expand `{file}`, `{dir}`, and `{root}` template variables for remote execution.
pub fn expand_run_template(template: &str, active_file: Option<&str>, root_dir: &str) -> String {
    let file = active_file.unwrap_or("");
    let dir = active_file
        .map(parent_remote_path)
        .unwrap_or_else(|| root_dir.to_string());
    template
        .replace("{file}", file)
        .replace("{dir}", &dir)
        .replace("{root}", root_dir)
}

pub fn render_app_modals(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if let Some(el) = render_settings_modal(model, inputs, pal, cx) {
        out.push(el);
    }
    if let Some(el) = render_quick_run_modal(model, inputs, pal, cx) {
        out.push(el);
    }
    if let Some(el) = render_path_prompt_modal(model, inputs, pal, cx) {
        out.push(el);
    }
    if let Some(el) = render_unsaved_close_modal(model, pal, cx) {
        out.push(el);
    }
    if let Some(el) = render_crash_report_modal(model, pal, cx) {
        out.push(el);
    }
    out
}

fn render_quick_run_modal(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if !st.wb.quick_run.open {
        return None;
    }

    let active_tab = st.wb.active_tab.and_then(|i| st.wb.tabs.get(i));
    let active_file = active_tab
        .filter(|t| t.source.is_remote())
        .map(|t| t.path.clone());
    let active_lang = active_tab.and_then(|t| t.language_id.as_deref());
    let target_os = st.wb.active_target_env().os;
    let plugin_tasks = st.wb.plugins.tasks_for_language(active_lang, Some(target_os));
    let presets = st.wb.config.quick_run.clone();
    let root_dir = st.wb.remote_tree.root_dir.clone();
    let mono = st.font_family.clone();

    let mut rows: Vec<AnyElement> = Vec::new();
    if !plugin_tasks.is_empty() {
        rows.push(
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.text_secondary)
                .child("Plugin Tasks")
                .into_any_element(),
        );
        for (i, task) in plugin_tasks.iter().enumerate() {
            let expanded = expand_run_template(&task.command, active_file.as_deref(), &root_dir);
            let cmd_run = expanded.clone();
            let m = model.clone();
            rows.push(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .id(("qr_task", i))
                            .w(px(160.0))
                            .flex_none()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(pal.bg_chrome)
                            .border_1()
                            .border_color(pal.border_strong)
                            .hover(move |s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .overflow_hidden()
                            .text_size(px(11.5))
                            .text_color(pal.text_primary)
                            .child(task.name.clone())
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m.update(cx, |st, cx| {
                                    st.wb.quick_run.open = false;
                                    st.wb.run_command_in_terminal(cmd_run.clone());
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .font_family(mono.clone())
                            .text_size(px(11.5))
                            .text_color(pal.accent_cyan)
                            .child(expanded),
                    )
                    .into_any_element(),
            );
        }
    }

    if !presets.is_empty() {
        rows.push(
            div()
                .mt(px(6.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.text_secondary)
                .child("User Presets")
                .into_any_element(),
        );
        for (i, preset) in presets.iter().enumerate() {
            let expanded = expand_run_template(&preset.command, active_file.as_deref(), &root_dir);
            let cmd_run = expanded.clone();
            let m = model.clone();
            rows.push(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .id(("qr_preset", i))
                            .w(px(160.0))
                            .flex_none()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(pal.bg_chrome)
                            .border_1()
                            .border_color(pal.border_strong)
                            .hover(move |s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .overflow_hidden()
                            .text_size(px(11.5))
                            .text_color(pal.text_primary)
                            .child(preset.name.clone())
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m.update(cx, |st, cx| {
                                    st.wb.quick_run.open = false;
                                    st.wb.run_command_in_terminal(cmd_run.clone());
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .font_family(mono.clone())
                            .text_size(px(11.5))
                            .text_color(pal.accent_cyan)
                            .child(expanded),
                    )
                    .into_any_element(),
            );
        }
    }

    if rows.is_empty() {
        rows.push(
            div()
                .text_size(px(11.5))
                .text_color(pal.text_muted)
                .child("No tasks yet. Install a language `.yare` plugin declaring `[[tasks]]`, or add `[[quick_run]]` presets to config.toml.")
                .into_any_element(),
        );
    }

    let m_bg = model.clone();
    let m_close = model.clone();
    let m_run = model.clone();
    let af_for_run = active_file.clone();
    let rd_for_run = root_dir.clone();

    Some(
        div()
            .id("yare_quick_run_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.35))
            .flex()
            .justify_center()
            .pt(px(64.0))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_bg.update(cx, |st, cx| {
                    st.wb.quick_run.open = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(600.0))
                    .max_h(px(400.0))
                    .p(px(14.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.text_bright)
                                    .child("Quick Run on Remote Host"),
                            )
                            .child(
                                div()
                                    .id("qr_close")
                                    .px(px(5.0))
                                    .cursor_pointer()
                                    .text_size(px(14.0))
                                    .text_color(pal.text_secondary)
                                    .child("×")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_close.update(cx, |st, cx| {
                                            st.wb.quick_run.open = false;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(pal.text_secondary)
                            .child("Commands run directly inside the remote host PTY (zero local build cache)."),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&inputs.quick_run_cmd).small()),
                            )
                            .child(
                                div()
                                    .id("qr_run_custom")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.accent_blue)
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_on_accent)
                                    .child("Run")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_run.update(cx, |st, cx| {
                                            let cmd =
                                                st.wb.quick_run.custom_command.trim().to_string();
                                            if !cmd.is_empty() {
                                                let exp = expand_run_template(
                                                    &cmd,
                                                    af_for_run.as_deref(),
                                                    &rd_for_run,
                                                );
                                                st.wb.quick_run.open = false;
                                                st.wb.run_command_in_terminal(exp);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    .when_some(active_file, |el, f| {
                        el.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(pal.text_muted)
                                .child(format!("Active file: {f}")),
                        )
                    })
                    .child(div().w_full().h(px(1.0)).bg(pal.border_subtle))
                    .child(
                        div()
                            .id("yare_qr_scroll")
                            .max_h(px(230.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .children(rows),
                    ),
            )
            .into_any_element(),
    )
}

fn render_settings_modal(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if !st.wb.settings_open {
        return None;
    }

    let themes = st.wb.plugins.all_themes();
    let active_theme_id = st.wb.resolved_active_theme_id();
    let font_size = st.wb.config.editor.font_size;
    let wrap = st.wb.config.editor.wrap_lines;
    let tab_size = st.wb.config.editor.tab_size;
    let insert_spaces = st.wb.config.editor.insert_spaces;
    let auto_check = st.wb.config.auto_check_lsp_updates;
    let mono = st.font_family.clone();

    let mut theme_chips: Vec<AnyElement> = vec![{
        let active = active_theme_id.is_none();
        let m = model.clone();
        div()
            .id("set_th_default")
            .px(px(7.0))
            .py(px(2.5))
            .rounded(px(3.0))
            .bg(if active {
                pal.bg_list_active
            } else {
                pal.bg_chrome
            })
            .border_1()
            .border_color(if active {
                pal.accent_blue
            } else {
                pal.border_subtle
            })
            .cursor_pointer()
            .text_size(px(11.0))
            .text_color(if active {
                pal.text_bright
            } else {
                pal.text_secondary
            })
            .child("Minimal Default")
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m.update(cx, |st, cx| {
                    st.wb.config.active_theme = Some(String::new());
                    let _ = save_config(&st.wb.config);
                    st.wb.sync_syntax_and_theme();
                    cx.notify();
                });
            })
            .into_any_element()
    }];
    for (i, th) in themes.iter().enumerate() {
        let active = active_theme_id.as_deref() == Some(th.id.as_str());
        let tid = th.id.clone();
        let m = model.clone();
        theme_chips.push(
            div()
                .id(("set_th_ext", i))
                .px(px(7.0))
                .py(px(2.5))
                .rounded(px(3.0))
                .bg(if active {
                    pal.bg_list_active
                } else {
                    pal.bg_chrome
                })
                .border_1()
                .border_color(if active {
                    pal.accent_blue
                } else {
                    pal.border_subtle
                })
                .cursor_pointer()
                .text_size(px(11.0))
                .text_color(if active {
                    pal.text_bright
                } else {
                    pal.text_secondary
                })
                .child(th.label.clone())
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m.update(cx, |st, cx| {
                        st.wb.config.active_theme = Some(tid.clone());
                        let _ = save_config(&st.wb.config);
                        st.wb.sync_syntax_and_theme();
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
    }

    let tab_btns: Vec<AnyElement> = [2u8, 4u8, 8u8]
        .into_iter()
        .map(|sz| {
            let active = tab_size == sz;
            let m = model.clone();
            div()
                .id(("set_tab_sz", sz as usize))
                .px(px(9.0))
                .py(px(2.5))
                .rounded(px(3.0))
                .bg(if active {
                    pal.bg_list_active
                } else {
                    pal.bg_chrome
                })
                .border_1()
                .border_color(if active {
                    pal.accent_blue
                } else {
                    pal.border_subtle
                })
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(pal.text_primary)
                .child(format!("{sz}"))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m.update(cx, |st, cx| {
                        st.wb.config.editor.tab_size = sz;
                        st.wb.apply_indent_settings();
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    let row = |label: &'static str, right: AnyElement| {
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(12.0))
            .child(
                div()
                    .w(px(96.0))
                    .flex_none()
                    .pt(px(2.0))
                    .text_size(px(11.5))
                    .text_color(pal.text_secondary)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(right))
    };

    let m_close = model.clone();
    let m_minus = model.clone();
    let m_plus = model.clone();
    let m_wrap = model.clone();
    let m_spaces = model.clone();
    let m_auto = model.clone();

    Some(
        div()
            .id("yare_settings_popover")
            .absolute()
            .left(px(54.0))
            .bottom(px(32.0))
            .w(px(400.0))
            .p(px(14.0))
            .rounded(px(6.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(9.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .pb(px(6.0))
                    .border_b_1()
                    .border_color(pal.border_subtle)
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_bright)
                            .child("Editor Settings"),
                    )
                    .child(
                        div()
                            .id("set_close")
                            .px(px(5.0))
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .text_color(pal.text_secondary)
                            .child("×")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_close.update(cx, |st, cx| {
                                    st.wb.settings_open = false;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .child(row(
                "Color Theme:",
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.0))
                    .children(theme_chips)
                    .into_any_element(),
            ))
            .child(row(
                "OpenVSX API:",
                Input::new(&inputs.settings_openvsx_url)
                    .xsmall()
                    .into_any_element(),
            ))
            .child(row(
                "Font Size:",
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("set_font_minus")
                            .px(px(8.0))
                            .py(px(1.5))
                            .rounded(px(3.0))
                            .bg(pal.bg_chrome)
                            .border_1()
                            .border_color(pal.border_strong)
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(pal.text_primary)
                            .child("−")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_minus.update(cx, |st, cx| {
                                    st.wb.adjust_font_size(-1.0);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .font_family(mono)
                            .text_size(px(12.0))
                            .text_color(pal.text_bright)
                            .child(format!("{font_size:.0} px")),
                    )
                    .child(
                        div()
                            .id("set_font_plus")
                            .px(px(8.0))
                            .py(px(1.5))
                            .rounded(px(3.0))
                            .bg(pal.bg_chrome)
                            .border_1()
                            .border_color(pal.border_strong)
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(pal.text_primary)
                            .child("+")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_plus.update(cx, |st, cx| {
                                    st.wb.adjust_font_size(1.0);
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element(),
            ))
            .child(row(
                "Word Wrap:",
                div()
                    .id("set_wrap")
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(11.5))
                    .text_color(pal.text_primary)
                    .child(if wrap { "☑" } else { "☐" })
                    .child("Wrap long lines (Alt+Z)")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_wrap.update(cx, |st, cx| {
                            st.wb.toggle_word_wrap();
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            ))
            .child(row(
                "Tab Size:",
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .children(tab_btns)
                    .into_any_element(),
            ))
            .child(row(
                "Indentation:",
                div()
                    .id("set_spaces")
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(11.5))
                    .text_color(pal.text_primary)
                    .child(if insert_spaces { "☑" } else { "☐" })
                    .child("Insert spaces")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_spaces.update(cx, |st, cx| {
                            st.wb.config.editor.insert_spaces = !st.wb.config.editor.insert_spaces;
                            st.wb.apply_indent_settings();
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            ))
            .child(row(
                "LSP Updates:",
                div()
                    .id("set_auto_lsp")
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(11.5))
                    .text_color(pal.text_primary)
                    .child(if auto_check { "☑" } else { "☐" })
                    .child("Check for LSP updates on startup")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_auto.update(cx, |st, cx| {
                            let next = !st.wb.config.auto_check_lsp_updates;
                            st.wb.config.auto_check_lsp_updates = next;
                            let _ = save_config(&st.wb.config);
                            if next {
                                st.wb.spawn_startup_lsp_update_checks();
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            ))
            .into_any_element(),
    )
}

fn render_path_prompt_modal(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let prompt = st.wb.path_prompt.as_ref()?;
    let title = match prompt.kind {
        DialogKind::OpenFile => "Open Local File",
        DialogKind::OpenFolder => "Open Folder as Workspace",
        DialogKind::AddWorkspaceFolder => "Add Folder to Workspace",
        DialogKind::SaveAs { .. } => "Save File As",
        DialogKind::ImportExtension => "Import Extension Package (.yare / .vsix)",
    };
    let action_label = match prompt.kind {
        DialogKind::SaveAs { .. } => "Save",
        DialogKind::ImportExtension => "Import",
        DialogKind::AddWorkspaceFolder => "Add",
        _ => "Open",
    };

    let m_ok = model.clone();
    let m_cancel = model.clone();

    Some(
        div()
            .id("yare_path_prompt_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(480.0))
                    .p(px(16.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_bright)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(pal.text_secondary)
                            .child("Enter local path:"),
                    )
                    .child(Input::new(&inputs.path_prompt).small())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("pp_cancel")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.bg_chrome)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_primary)
                                    .child("Cancel")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_cancel.update(cx, |st, cx| {
                                            st.wb.path_prompt = None;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .id("pp_ok")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.accent_blue)
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_on_accent)
                                    .child(action_label)
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_ok.update(cx, |st, cx| {
                                            submit_path_prompt(st);
                                            cx.notify();
                                        });
                                    }),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

fn render_unsaved_close_modal(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let prompt = st.wb.unsaved_prompt.as_ref()?;
    let target = if prompt.is_remote {
        "on the remote host"
    } else {
        "to disk"
    };
    let msg = format!(
        "Do you want to save the changes you made to `{}` {target}?",
        prompt.title
    );
    let tab_index = prompt.tab_index;

    let m_save = model.clone();
    let m_dont = model.clone();
    let m_cancel = model.clone();

    Some(
        div()
            .id("yare_unsaved_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(430.0))
                    .p(px(16.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_bright)
                            .child("Unsaved Changes"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(pal.text_primary)
                            .child(msg),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("unsaved_cancel")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.bg_chrome)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_primary)
                                    .child("Cancel")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_cancel.update(cx, |st, cx| {
                                            st.wb.unsaved_prompt = None;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .id("unsaved_dont")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.bg_chrome)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.accent_red)
                                    .child("Don't Save")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_dont.update(cx, |st, cx| {
                                            st.wb.unsaved_prompt = None;
                                            st.wb.close_tab_immediate(tab_index);
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .id("unsaved_save")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.accent_blue)
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_on_accent)
                                    .child("Save")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_save.update(cx, |st, cx| {
                                            st.wb.unsaved_prompt = None;
                                            let is_untitled = st.wb.tabs.get(tab_index).is_some_and(
                                                |t| matches!(t.source, TabSource::Untitled { .. }),
                                            );
                                            st.wb.request_save_tab(tab_index);
                                            if !is_untitled {
                                                st.wb.close_tab_immediate(tab_index);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

fn render_crash_report_modal(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if !st.wb.crash_modal_open || st.wb.crash_reports.is_empty() {
        return None;
    }
    let latest = st.wb.crash_reports.last()?.clone();
    let total = st.wb.crash_reports.len();
    let mono = st.font_family.clone();

    let full_copy = latest.full_text.clone();
    let log_dir = latest
        .log_path
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let m_copy = model.clone();
    let m_dismiss = model.clone();

    Some(
        div()
            .id("yare_crash_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.55))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(680.0))
                    .max_h(px(480.0))
                    .p(px(16.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.accent_red)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(pal.accent_red)
                            .child("⚠ Error Captured — yare Diagnostics"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(pal.accent_amber)
                            .child(format!(
                                "yare caught an internal panic and kept running ({total} captured in this session). Copy the report below to diagnose the bug:"
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(px(10.0))
                            .rounded(px(4.0))
                            .bg(pal.bg_editor)
                            .border_1()
                            .border_color(pal.accent_red)
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .when_some(latest.context.clone(), |el, c| {
                                el.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(pal.text_secondary)
                                        .child(format!("Context: {c}")),
                                )
                            })
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(11.0))
                                    .text_color(pal.accent_cyan)
                                    .child(format!(
                                        "Location: {}  (thread: {})",
                                        latest.location, latest.thread
                                    )),
                            )
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pal.accent_red)
                                    .child(format!("Error: {}", latest.message)),
                            )
                            .when_some(latest.log_path.clone(), |el, lp| {
                                el.child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(10.0))
                                        .text_color(pal.text_muted)
                                        .child(format!("Saved to: {}", lp.display())),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_secondary)
                            .child("Backtrace"),
                    )
                    .child(
                        div()
                            .id("yare_crash_bt_scroll")
                            .flex_1()
                            .max_h(px(210.0))
                            .overflow_y_scroll()
                            .p(px(8.0))
                            .rounded(px(4.0))
                            .bg(pal.bg_editor)
                            .border_1()
                            .border_color(pal.border_subtle)
                            .font_family(mono)
                            .text_size(px(10.5))
                            .text_color(pal.text_primary)
                            .child(latest.backtrace),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("crash_copy")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.accent_blue)
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_on_accent)
                                    .child("Copy Full Report")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            full_copy.clone(),
                                        ));
                                        m_copy.update(cx, |st, cx| {
                                            st.wb.show_toast(
                                                "Copied full crash report to clipboard",
                                                false,
                                            );
                                            cx.notify();
                                        });
                                    }),
                            )
                            .when_some(log_dir, |el, dir| {
                                el.child(
                                    div()
                                        .id("crash_open_dir")
                                        .px(px(12.0))
                                        .py(px(5.0))
                                        .rounded(px(4.0))
                                        .bg(pal.bg_chrome)
                                        .border_1()
                                        .border_color(pal.border_strong)
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(pal.text_primary)
                                        .child("Open Crash Log Folder")
                                        .on_mouse_down(MouseButton::Left, move |_, _, _| {
                                            open_directory_in_os(&dir);
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .id("crash_dismiss")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.bg_chrome)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_primary)
                                    .child("Dismiss")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_dismiss.update(cx, |st, cx| {
                                            st.wb.crash_modal_open = false;
                                            st.wb.crash_reports.clear();
                                            cx.notify();
                                        });
                                    }),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_remote_run_templates() {
        let cmd = expand_run_template(
            "cd \"{dir}\" && python3 \"{file}\" --root \"{root}\"",
            Some("/srv/app/scripts/run.py"),
            "/srv/app",
        );
        assert_eq!(
            cmd,
            "cd \"/srv/app/scripts\" && python3 \"/srv/app/scripts/run.py\" --root \"/srv/app\""
        );
    }
}
