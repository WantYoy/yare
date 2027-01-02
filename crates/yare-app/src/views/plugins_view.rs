use std::collections::HashMap;

use gpui::{
    AnyElement, App, Entity, FontWeight, Hsla, IntoElement, MouseButton, ParentElement, Styled,
    div, prelude::*, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;
use yare_plugin::{
    GrammarEngine, InstallScope, PluginFormat, PluginLanguage, PluginLspConfig, PluginManifest,
    PluginSource, ResolvedBinarySource, is_newer_version,
};
use yare_workbench::actions::{PluginRuntimeStatus, PluginsPanelAction};
use yare_workbench::state::{LspBinaryStatus, LspScope, LspUpstreamStatus, PluginsPanelTab};

use crate::inputs::InputRegistry;
use crate::model::WorkbenchModel;
use crate::theme::GpuiPalette;

pub fn render_plugins_panel(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> impl IntoElement {
    let st = model.read(cx);
    let active_tab = st.wb.plugin_form.active_tab;
    let form_open = st.wb.plugin_form.open;
    let plugin_count = st.wb.plugins.plugins().len();
    let plugins_dir_short = st.wb.plugins_dir.as_ref().map(|dir| {
        let s = dir.to_string_lossy();
        if s.len() > 28 {
            format!("…{}", &s[s.len().saturating_sub(26)..])
        } else {
            s.into_owned()
        }
    });

    let m_imp = model.clone();
    let m_plus = model.clone();
    let m_rel = model.clone();
    let m_dir = model.clone();
    let m_tab_inst = model.clone();
    let m_tab_ovsx = model.clone();

    let body: AnyElement = match active_tab {
        PluginsPanelTab::Installed => render_installed_tab(model, inputs, pal, cx),
        PluginsPanelTab::OpenVsx => render_openvsx_tab(model, inputs, pal, cx),
    };

    div()
        .w_full()
        .h_full()
        .px(px(8.0))
        .py(px(6.0))
        .flex()
        .flex_col()
        .gap(px(5.0))
        // Header row
        .child(
            div()
                .w_full()
                .h(px(22.0))
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.text_secondary)
                        .child("EXTENSIONS"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id("pl_import")
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(3.0))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border_strong)
                                .hover(move |s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(pal.accent_blue)
                                .child("Import")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_imp.update(cx, |st, cx| {
                                        st.wb.handle_plugins_panel_action(
                                            PluginsPanelAction::ImportExtensionDialog,
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .id("pl_custom_toggle")
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                                .cursor_pointer()
                                .text_size(px(13.0))
                                .text_color(pal.text_secondary)
                                .child(if form_open { "−" } else { "+" })
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_plus.update(cx, |st, cx| {
                                        st.wb.plugin_form.open = !st.wb.plugin_form.open;
                                        st.wb.plugin_form.error = None;
                                        st.wb.plugin_form.active_tab = PluginsPanelTab::Installed;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .id("pl_reload")
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(pal.text_secondary)
                                .child("↻")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_rel.update(cx, |st, cx| {
                                        st.wb
                                            .handle_plugins_panel_action(PluginsPanelAction::Reload);
                                        cx.notify();
                                    });
                                }),
                        ),
                ),
        )
        // Plugins folder shortcut
        .when_some(plugins_dir_short, |el, short| {
            el.child(
                div()
                    .id("pl_open_dir")
                    .w_full()
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(move |s| s.text_color(pal.text_primary))
                    .text_size(px(10.0))
                    .text_color(pal.text_muted)
                    .child(short)
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_dir.update(cx, |st, cx| {
                            st.wb
                                .handle_plugins_panel_action(PluginsPanelAction::OpenPluginsFolder);
                            cx.notify();
                        });
                    }),
            )
        })
        // 2-Tab Switcher: Installed | OpenVSX
        .child(
            div()
                .w_full()
                .flex_none()
                .flex()
                .flex_row()
                .gap(px(4.0))
                .child(
                    div()
                        .id("pl_tab_installed")
                        .flex_1()
                        .h(px(22.0))
                        .rounded(px(3.0))
                        .bg(if active_tab == PluginsPanelTab::Installed {
                            pal.bg_list_active
                        } else {
                            pal.bg_elevated
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(if active_tab == PluginsPanelTab::Installed {
                            pal.text_bright
                        } else {
                            pal.text_secondary
                        })
                        .child(format!("Installed ({plugin_count})"))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_tab_inst.update(cx, |st, cx| {
                                st.wb.plugin_form.active_tab = PluginsPanelTab::Installed;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .id("pl_tab_openvsx")
                        .flex_1()
                        .h(px(22.0))
                        .rounded(px(3.0))
                        .bg(if active_tab == PluginsPanelTab::OpenVsx {
                            pal.accent_blue
                        } else {
                            pal.bg_elevated
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(if active_tab == PluginsPanelTab::OpenVsx {
                            pal.text_on_accent
                        } else {
                            pal.text_secondary
                        })
                        .child("OpenVSX")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_tab_ovsx.update(cx, |st, cx| {
                                st.wb.plugin_form.active_tab = PluginsPanelTab::OpenVsx;
                                if !st.wb.plugin_form.openvsx_loaded_once
                                    && !st.wb.plugin_form.openvsx_loading
                                {
                                    st.wb.plugin_form.openvsx_loaded_once = true;
                                    let q = st.wb.plugin_form.openvsx_query.clone();
                                    let c = st.wb.plugin_form.openvsx_category.clone();
                                    st.wb.handle_plugins_panel_action(
                                        PluginsPanelAction::SearchOpenVsx {
                                            query: q,
                                            category: c,
                                        },
                                    );
                                }
                                cx.notify();
                            });
                        }),
                ),
        )
        .child(div().w_full().h(px(1.0)).bg(pal.border_subtle))
        .child(body)
}

fn render_installed_tab(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> AnyElement {
    let st = model.read(cx);
    let runtime_status = st.wb.collect_plugin_runtime_status();
    let remote_connected = st.wb.connection_info.is_some();
    let active_scope = if remote_connected {
        LspScope::Remote
    } else {
        LspScope::Local
    };
    let binary_status: HashMap<String, LspBinaryStatus> = st
        .wb
        .lsp_binary_status
        .iter()
        .filter(|((s, _), _)| *s == active_scope)
        .map(|((_, id), b)| (id.clone(), b.clone()))
        .collect();
    let active_theme_id = st.wb.resolved_active_theme_id();
    let target_env = st.wb.active_target_env().clone();
    let query = st.wb.plugin_form.search.trim().to_ascii_lowercase();
    let form_open = st.wb.plugin_form.open;
    let load_errors = st.wb.plugins.load_errors().to_vec();
    let mono = st.font_family.clone();

    let active_theme_banner = active_theme_id.as_deref().map(|tid| {
        let label = st
            .wb
            .plugins
            .all_themes()
            .into_iter()
            .find(|th| th.id == tid)
            .map(|th| th.label)
            .unwrap_or_else(|| tid.to_string());
        let m_reset = model.clone();
        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(4.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(px(10.5))
                    .text_color(pal.accent_cyan)
                    .child(format!("Theme: {label}")),
            )
            .child(
                div()
                    .id("pl_theme_reset")
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded(px(3.0))
                    .bg(pal.bg_elevated)
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .text_size(px(10.0))
                    .text_color(pal.text_secondary)
                    .child("Reset")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_reset.update(cx, |st, cx| {
                            st.wb
                                .handle_plugins_panel_action(PluginsPanelAction::ApplyTheme(None));
                            cx.notify();
                        });
                    }),
            )
    });

    let matching: Vec<_> = st
        .wb
        .plugins
        .plugins()
        .iter()
        .filter(|p| matches_plugin_query(&p.manifest, &query))
        .collect();

    let mut cards: Vec<AnyElement> = Vec::new();
    for err in load_errors {
        cards.push(
            div()
                .text_size(px(10.5))
                .text_color(pal.accent_amber)
                .child(format!("Manifest error: {err}"))
                .into_any_element(),
        );
    }

    if matching.is_empty() {
        let is_empty_all = st.wb.plugins.plugins().is_empty();
        let m_browse = model.clone();
        let m_imp = model.clone();
        cards.push(
            div()
                .w_full()
                .p(px(10.0))
                .rounded(px(4.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border_subtle)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.text_secondary)
                        .child(if is_empty_all {
                            "No extensions installed.\n\n• Switch to OpenVSX tab to install VS Code themes, languages, and snippets.\n• Or click Import / drag & drop any .yare or .vsix package."
                        } else {
                            "No installed extensions match your filter."
                        }),
                )
                .when(is_empty_all, |el| {
                    el.child(
                        div()
                            .id("pl_empty_ovsx")
                            .w_full()
                            .h(px(26.0))
                            .rounded(px(4.0))
                            .bg(pal.accent_blue)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.5))
                            .text_color(pal.text_on_accent)
                            .child("Browse OpenVSX Store")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_browse.update(cx, |st, cx| {
                                    st.wb.plugin_form.active_tab = PluginsPanelTab::OpenVsx;
                                    if !st.wb.plugin_form.openvsx_loaded_once
                                        && !st.wb.plugin_form.openvsx_loading
                                    {
                                        st.wb.plugin_form.openvsx_loaded_once = true;
                                        let q = st.wb.plugin_form.openvsx_query.clone();
                                        let c = st.wb.plugin_form.openvsx_category.clone();
                                        st.wb.handle_plugins_panel_action(
                                            PluginsPanelAction::SearchOpenVsx {
                                                query: q,
                                                category: c,
                                            },
                                        );
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .id("pl_empty_import")
                            .w_full()
                            .h(px(26.0))
                            .rounded(px(4.0))
                            .bg(pal.bg_chrome)
                            .border_1()
                            .border_color(pal.border_strong)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.5))
                            .text_color(pal.text_primary)
                            .child("Import .yare / .vsix...")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_imp.update(cx, |st, cx| {
                                    st.wb.handle_plugins_panel_action(
                                        PluginsPanelAction::ImportExtensionDialog,
                                    );
                                    cx.notify();
                                });
                            }),
                    )
                })
                .into_any_element(),
        );
    } else {
        for (idx, plugin) in matching.into_iter().enumerate() {
            let status = runtime_status.get(&plugin.manifest.id);
            let bin_st = binary_status.get(&plugin.manifest.id);
            let up_st = st.wb.lsp_upstream_status.get(&plugin.manifest.id);
            let is_inst_lsp = st.wb.installing_lsp_plugins.contains(&plugin.manifest.id);
            let editing_this =
                st.wb.plugin_form.lsp_edit_plugin_id.as_deref() == Some(plugin.manifest.id.as_str());

            cards.push(render_installed_plugin_card(
                model,
                inputs,
                idx,
                plugin,
                status,
                bin_st,
                up_st,
                active_theme_id.as_deref(),
                &target_env,
                is_inst_lsp,
                editing_this,
                pal,
                &mono,
            ));
        }
    }

    div()
        .flex_1()
        .w_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(Input::new(&inputs.plugins_search).xsmall())
        .when(form_open, |el| {
            el.child(render_custom_plugin_form(model, inputs, pal, cx))
        })
        .children(active_theme_banner)
        .child(
            div()
                .id("yare_plugins_installed_scroll")
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .children(cards),
        )
        .into_any_element()
}

fn render_custom_plugin_form(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> AnyElement {
    let err = model.read(cx).wb.plugin_form.error.clone();
    let m_save = model.clone();
    let m_cancel = model.clone();

    let field = |label: &'static str, input: &Entity<gpui_component::input::InputState>| {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(pal.text_muted)
                    .child(label),
            )
            .child(Input::new(input).xsmall())
    };

    div()
        .w_full()
        .p(px(8.0))
        .rounded(px(4.0))
        .bg(pal.bg_elevated)
        .border_1()
        .border_color(pal.border_strong)
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.text_bright)
                .child("Custom External Plugin (plugin.toml)"),
        )
        .child(field("Plugin ID", &inputs.custom_plugin_id))
        .child(field("Display Name", &inputs.custom_plugin_name))
        .child(field("Language ID (LSP languageId)", &inputs.custom_plugin_lang))
        .child(field("File Extensions (comma separated)", &inputs.custom_plugin_exts))
        .child(field("LSP Command", &inputs.custom_plugin_cmd))
        .child(field("Arguments (optional)", &inputs.custom_plugin_args))
        .when_some(err, |el, e| {
            el.child(div().text_size(px(10.5)).text_color(pal.accent_red).child(e))
        })
        .child(
            div()
                .mt(px(4.0))
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(
                    div()
                        .id("pl_form_save")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .bg(pal.accent_blue)
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .text_color(pal.text_on_accent)
                        .child("Save & Install")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_save.update(cx, |st, cx| {
                                let id = st.wb.plugin_form.id.trim().to_string();
                                let name = if st.wb.plugin_form.name.trim().is_empty() {
                                    id.clone()
                                } else {
                                    st.wb.plugin_form.name.trim().to_string()
                                };
                                let lang_id = st.wb.plugin_form.language_id.trim().to_string();
                                let exts: Vec<String> = st
                                    .wb
                                    .plugin_form
                                    .extensions
                                    .split([',', ' ', ';'])
                                    .map(|s| s.trim().trim_start_matches('.').to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect();
                                let cmd = st.wb.plugin_form.command.trim().to_string();
                                let args: Vec<String> = st
                                    .wb
                                    .plugin_form
                                    .args
                                    .split_whitespace()
                                    .map(String::from)
                                    .collect();

                                if id.is_empty()
                                    || lang_id.is_empty()
                                    || exts.is_empty()
                                    || cmd.is_empty()
                                {
                                    st.wb.plugin_form.error = Some(
                                        "ID, Language ID, Extensions, and LSP Command are required."
                                            .to_string(),
                                    );
                                } else {
                                    st.wb.handle_plugins_panel_action(
                                        PluginsPanelAction::CreatePlugin(Box::new(PluginManifest {
                                            id,
                                            name,
                                            version: "0.1.0".to_string(),
                                            description: format!("External LSP plugin for {lang_id}"),
                                            author: String::new(),
                                            license: None,
                                            repository: None,
                                            homepage: None,
                                            categories: vec!["Programming Languages".to_string()],
                                            keywords: Vec::new(),
                                            languages: vec![PluginLanguage {
                                                id: lang_id,
                                                aliases: Vec::new(),
                                                extensions: exts,
                                                filenames: Vec::new(),
                                                configuration: None,
                                            }],
                                            lsp: Some(PluginLspConfig {
                                                command: cmd,
                                                args,
                                                ..Default::default()
                                            }),
                                            folding: Vec::new(),
                                            tasks: Vec::new(),
                                            grammars: Vec::new(),
                                            themes: Vec::new(),
                                            snippets: Vec::new(),
                                            readme_path: None,
                                            changelog_path: None,
                                            icon_path: None,
                                            activation_languages: Vec::new(),
                                            js_entrypoint: None,
                                            installed_size_bytes: 0,
                                        })),
                                    );
                                }
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .id("pl_form_cancel")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .bg(pal.bg_chrome)
                        .border_1()
                        .border_color(pal.border_strong)
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .text_color(pal.text_primary)
                        .child("Cancel")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_cancel.update(cx, |st, cx| {
                                st.wb.plugin_form.open = false;
                                st.wb.plugin_form.error = None;
                                cx.notify();
                            });
                        }),
                ),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_installed_plugin_card(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    idx: usize,
    plugin: &yare_plugin::InstalledPlugin,
    status: Option<&PluginRuntimeStatus>,
    binary_status: Option<&LspBinaryStatus>,
    upstream_status: Option<&LspUpstreamStatus>,
    active_theme_id: Option<&str>,
    target_env: &yare_plugin::TargetEnvironment,
    is_installing_lsp: bool,
    editing_this: bool,
    pal: GpuiPalette,
    mono: &gpui::SharedString,
) -> AnyElement {
    let is_failed = matches!(status, Some(PluginRuntimeStatus::Failed { .. }));
    let pid = plugin.manifest.id.clone();
    let pname = plugin.manifest.name.clone();
    let enabled = plugin.enabled;
    let can_remove = matches!(plugin.source, PluginSource::UserDir | PluginSource::AppDir);

    let pill = |txt: String, col: Hsla| {
        div()
            .text_size(px(9.5))
            .text_color(col)
            .child(txt)
            .into_any_element()
    };

    let mut badges: Vec<AnyElement> = vec![pill(
        match plugin.format {
            PluginFormat::Vsix => "VSIX",
            PluginFormat::Yare => "YARE",
        }
        .to_string(),
        pal.text_muted,
    )];
    if plugin.source == PluginSource::WorkspaceDir {
        badges.push(pill("WS".into(), pal.text_muted));
    } else if plugin.source == PluginSource::AppDir {
        badges.push(pill("APP".into(), pal.text_muted));
    }
    if !plugin.manifest.themes.is_empty() {
        badges.push(pill(
            format!("Theme({})", plugin.manifest.themes.len()),
            pal.accent_cyan,
        ));
    }
    let sl_cnt = plugin
        .manifest
        .grammars
        .iter()
        .filter(|g| g.engine == GrammarEngine::SweetLine)
        .count();
    let tm_cnt = plugin
        .manifest
        .grammars
        .iter()
        .filter(|g| g.engine == GrammarEngine::TextMate)
        .count();
    if sl_cnt > 0 {
        badges.push(pill(format!("SweetLine({sl_cnt})"), pal.accent_green));
    }
    if tm_cnt > 0 {
        badges.push(pill(format!("TextMate({tm_cnt})"), pal.accent_amber));
    }
    if !plugin.manifest.snippets.is_empty() {
        badges.push(pill(
            format!("Snippets({})", plugin.manifest.snippets.len()),
            pal.accent_blue,
        ));
    }
    if !plugin.manifest.tasks.is_empty() {
        badges.push(pill(
            format!("Tasks({})", plugin.manifest.tasks.len()),
            pal.accent_cyan,
        ));
    }

    if enabled {
        match status {
            Some(PluginRuntimeStatus::Running {
                scope,
                semantic_tokens,
                folding,
                formatting,
                ..
            }) => {
                badges.push(pill(format!("● {scope}"), pal.accent_green));
                if *semantic_tokens {
                    badges.push(pill("Semantic".into(), pal.accent_cyan));
                }
                if *folding {
                    badges.push(pill("Fold".into(), pal.accent_blue));
                }
                if *formatting {
                    badges.push(pill("Fmt".into(), pal.text_secondary));
                }
            }
            Some(PluginRuntimeStatus::Starting { scope }) => {
                badges.push(pill(format!("◐ Starting ({scope})..."), pal.accent_amber));
            }
            Some(PluginRuntimeStatus::Failed { scope, .. }) => {
                badges.push(pill(format!("✕ Failed ({scope})"), pal.accent_red));
            }
            None if plugin.manifest.lsp.is_some() => {
                badges.push(pill("○ LSP Idle".into(), pal.text_muted));
            }
            None => {}
        }
    }

    let failed_err = match status {
        Some(PluginRuntimeStatus::Failed { error, .. }) => Some(error.clone()),
        _ => None,
    };
    let exts_text = format_plugin_extensions(&plugin.manifest);
    let lsp_cmd_line = plugin
        .manifest
        .lsp
        .as_ref()
        .map(|l| format!("LSP: {}", l.full_command()));

    // Contributed themes
    let theme_rows: Vec<AnyElement> = if enabled {
        plugin
            .manifest
            .themes
            .iter()
            .enumerate()
            .map(|(ti, th)| {
                let is_active = active_theme_id == Some(th.id.as_str());
                let tid = th.id.clone();
                let m = model.clone();
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(10.5))
                            .text_color(if is_active {
                                pal.text_bright
                            } else {
                                pal.text_primary
                            })
                            .child(th.label.clone()),
                    )
                    .child(
                        div()
                            .id(("pl_th_apply", idx * 32 + ti))
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(3.0))
                            .bg(if is_active {
                                pal.accent_remote
                            } else {
                                pal.accent_blue
                            })
                            .cursor_pointer()
                            .text_size(px(10.0))
                            .text_color(pal.text_on_accent)
                            .child(if is_active { "✓ Active" } else { "Apply" })
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m.update(cx, |st, cx| {
                                    st.wb.handle_plugins_panel_action(
                                        PluginsPanelAction::ApplyTheme(if is_active {
                                            None
                                        } else {
                                            Some(tid.clone())
                                        }),
                                    );
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element()
            })
            .collect()
    } else {
        Vec::new()
    };

    // Action buttons row
    let mut actions: Vec<AnyElement> = Vec::new();
    let m_edit = model.clone();
    let mp = plugin.manifest_path.clone();
    actions.push(
        div()
            .id(("pl_edit", idx))
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(3.0))
            .bg(pal.bg_chrome)
            .hover(move |s| s.bg(pal.bg_hover))
            .cursor_pointer()
            .text_size(px(10.5))
            .text_color(pal.text_primary)
            .child("Edit")
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_edit.update(cx, |st, cx| {
                    st.wb
                        .handle_plugins_panel_action(PluginsPanelAction::EditManifest(mp.clone()));
                    cx.notify();
                });
            })
            .into_any_element(),
    );

    let m_det = model.clone();
    let pid_det = pid.clone();
    actions.push(
        div()
            .id(("pl_det", idx))
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(3.0))
            .bg(pal.bg_chrome)
            .hover(move |s| s.bg(pal.bg_hover))
            .cursor_pointer()
            .text_size(px(10.5))
            .text_color(pal.text_secondary)
            .child("Details")
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_det.update(cx, |st, cx| {
                    st.wb
                        .handle_plugins_panel_action(PluginsPanelAction::OpenInstalledDetail(
                            pid_det.clone(),
                        ));
                    cx.notify();
                });
            })
            .into_any_element(),
    );

    if plugin.manifest.themes.is_empty()
        || !plugin.manifest.languages.is_empty()
        || !plugin.manifest.activation_languages.is_empty()
        || plugin.manifest.js_entrypoint.is_some()
        || plugin.manifest.lsp.is_some()
    {
        let m_cmd = model.clone();
        let pid_cmd = pid.clone();
        let existing_lsp = plugin.manifest.lsp.clone();
        actions.push(
            div()
                .id(("pl_lsp_cmd", idx))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .bg(if editing_this {
                    pal.bg_list_active
                } else {
                    pal.bg_chrome
                })
                .cursor_pointer()
                .text_size(px(10.5))
                .text_color(if editing_this {
                    pal.text_bright
                } else {
                    pal.accent_cyan
                })
                .child(if editing_this { "Close LSP" } else { "LSP Cmd" })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_cmd.update(cx, |st, cx| {
                        if editing_this {
                            st.wb.plugin_form.lsp_edit_plugin_id = None;
                        } else {
                            st.wb.plugin_form.lsp_edit_plugin_id = Some(pid_cmd.clone());
                            if let Some(lsp) = &existing_lsp {
                                st.wb.plugin_form.lsp_edit_command = lsp.command.clone();
                                st.wb.plugin_form.lsp_edit_args = lsp.args.join(" ");
                                st.wb.plugin_form.lsp_edit_triggers =
                                    lsp.trigger_characters.join(" ");
                            } else {
                                st.wb.plugin_form.lsp_edit_command.clear();
                                st.wb.plugin_form.lsp_edit_args.clear();
                                st.wb.plugin_form.lsp_edit_triggers = ".".to_string();
                            }
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
    }

    if enabled && plugin.manifest.lsp.is_some() {
        let m_rst = model.clone();
        let pid_rst = pid.clone();
        actions.push(
            div()
                .id(("pl_rst", idx))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .bg(pal.bg_chrome)
                .hover(move |s| s.bg(pal.bg_hover))
                .cursor_pointer()
                .text_size(px(10.5))
                .text_color(pal.text_primary)
                .child("Restart")
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_rst.update(cx, |st, cx| {
                        st.wb
                            .handle_plugins_panel_action(PluginsPanelAction::RestartLsp(
                                pid_rst.clone(),
                            ));
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
    }

    if let Some(lsp) = &plugin.manifest.lsp
        && !lsp.install.is_empty()
    {
        let probe = match binary_status {
            Some(LspBinaryStatus::Probed(p)) => Some(p),
            _ => None,
        };
        let active_src = probe.and_then(|p| p.active_source(lsp.binary_source));
        let active_ver = probe.and_then(|p| p.active_version(lsp.binary_source));
        let update_ver = match (active_ver, upstream_status) {
            (Some(inst), Some(LspUpstreamStatus::Latest(up)))
                if is_newer_version(inst, &up.version) =>
            {
                Some(up.version.as_str())
            }
            _ => None,
        };
        if let Some(src) = active_src {
            actions.push(
                div()
                    .text_size(px(9.5))
                    .text_color(if src == ResolvedBinarySource::Sandbox {
                        pal.accent_green
                    } else {
                        pal.text_muted
                    })
                    .child(src.label())
                    .into_any_element(),
            );
        }
        if is_installing_lsp {
            actions.push(
                div()
                    .text_size(px(10.5))
                    .text_color(pal.accent_amber)
                    .child("Installing...")
                    .into_any_element(),
            );
        } else {
            let plans = lsp.resolve_install_plans(&plugin.manifest.id, target_env);
            if let Some(plan) = plans.iter().find(|p| p.recommended || p.available) {
                let lbl = if let Some(v) = update_ver {
                    format!("⬆ Update ({v})")
                } else if active_src.is_some() && plan.scope == InstallScope::Sandbox {
                    "Sandbox Latest".to_string()
                } else {
                    format!("Install ({})", plan.badge)
                };
                let highlight = is_failed || update_ver.is_some();
                let fill = if update_ver.is_some() {
                    pal.accent_green
                } else if is_failed {
                    pal.accent_blue
                } else {
                    pal.bg_chrome
                };
                let fg = if highlight {
                    pal.text_on_accent
                } else {
                    pal.accent_cyan
                };
                let m_inst = model.clone();
                let pid_i = pid.clone();
                let pname_i = pname.clone();
                let cmd_i = plan.command.clone();
                let inter_i = plan.interactive;
                actions.push(
                    div()
                        .id(("pl_lsp_install", idx))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(3.0))
                        .bg(fill)
                        .cursor_pointer()
                        .text_size(px(10.5))
                        .text_color(fg)
                        .child(lbl)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_inst.update(cx, |st, cx| {
                                st.wb.handle_plugins_panel_action(
                                    PluginsPanelAction::InstallLspServer {
                                        plugin_id: pid_i.clone(),
                                        plugin_name: pname_i.clone(),
                                        command: cmd_i.clone(),
                                        interactive: inter_i,
                                    },
                                );
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                );
            }
        }
    }

    // Inline companion `yare-lsp.toml` editor
    let inline_editor = if editing_this {
        let m_sv = model.clone();
        let m_cl = model.clone();
        let ext_root = plugin.root_dir.clone();
        let ext_root2 = plugin.root_dir.clone();
        let pid_s = pid.clone();
        let pid_c = pid.clone();
        let existing_lsp = plugin.manifest.lsp.clone();
        let act_langs = plugin.manifest.activation_languages.clone();
        let has_lsp = plugin.manifest.lsp.is_some();

        Some(
            div()
                .mt(px(4.0))
                .pt(px(5.0))
                .border_t_1()
                .border_color(pal.border_subtle)
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(pal.text_muted)
                        .child("LSP Command (yare-lsp.toml):"),
                )
                .child(Input::new(&inputs.inline_lsp_cmd).xsmall())
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(pal.text_muted)
                        .child("Args (space-separated):"),
                )
                .child(Input::new(&inputs.inline_lsp_args).xsmall())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id(("pl_ilsp_save", idx))
                                .px(px(8.0))
                                .py(px(2.5))
                                .rounded(px(3.0))
                                .bg(pal.accent_blue)
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(pal.text_on_accent)
                                .child("Save LSP")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_sv.update(cx, |st, cx| {
                                        let cmd = st.wb.plugin_form.lsp_edit_command.trim().to_string();
                                        let lsp_cfg = if cmd.is_empty() {
                                            None
                                        } else {
                                            let ex = existing_lsp.as_ref();
                                            Some(PluginLspConfig {
                                                command: cmd,
                                                args: st
                                                    .wb
                                                    .plugin_form
                                                    .lsp_edit_args
                                                    .split_whitespace()
                                                    .map(String::from)
                                                    .collect(),
                                                version_args: ex
                                                    .map(|l| l.version_args.clone())
                                                    .unwrap_or_default(),
                                                languages: ex
                                                    .map(|l| l.languages.clone())
                                                    .filter(|l| !l.is_empty())
                                                    .unwrap_or_else(|| act_langs.clone()),
                                                fallback_commands: ex
                                                    .map(|l| l.fallback_commands.clone())
                                                    .unwrap_or_default(),
                                                env: ex.map(|l| l.env.clone()).unwrap_or_default(),
                                                extra_paths: ex
                                                    .map(|l| l.extra_paths.clone())
                                                    .unwrap_or_default(),
                                                platform: ex
                                                    .map(|l| l.platform.clone())
                                                    .unwrap_or_default(),
                                                initialization_options: ex.and_then(|l| {
                                                    l.initialization_options.clone()
                                                }),
                                                settings: ex.and_then(|l| l.settings.clone()),
                                                trigger_characters: st
                                                    .wb
                                                    .plugin_form
                                                    .lsp_edit_triggers
                                                    .split_whitespace()
                                                    .map(String::from)
                                                    .collect(),
                                                root_markers: ex
                                                    .map(|l| l.root_markers.clone())
                                                    .unwrap_or_default(),
                                                binary_source: ex
                                                    .map(|l| l.binary_source)
                                                    .unwrap_or_default(),
                                                target_version: ex
                                                    .and_then(|l| l.target_version.clone()),
                                                auto_check_updates: ex
                                                    .map(|l| l.auto_check_updates)
                                                    .unwrap_or(true),
                                                install: ex
                                                    .map(|l| l.install.clone())
                                                    .unwrap_or_default(),
                                                install_hint: ex
                                                    .and_then(|l| l.install_hint.clone()),
                                            })
                                        };
                                        st.wb.plugin_form.lsp_edit_plugin_id = None;
                                        st.wb.handle_plugins_panel_action(
                                            PluginsPanelAction::SaveExtensionLsp {
                                                ext_root: ext_root.clone(),
                                                plugin_id: pid_s.clone(),
                                                lsp: lsp_cfg.map(Box::new),
                                            },
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .when(has_lsp, |el| {
                            el.child(
                                div()
                                    .id(("pl_ilsp_clear", idx))
                                    .px(px(8.0))
                                    .py(px(2.5))
                                    .rounded(px(3.0))
                                    .bg(pal.bg_chrome)
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .text_color(pal.accent_red)
                                    .child("Clear")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_cl.update(cx, |st, cx| {
                                            st.wb.plugin_form.lsp_edit_plugin_id = None;
                                            st.wb.handle_plugins_panel_action(
                                                PluginsPanelAction::SaveExtensionLsp {
                                                    ext_root: ext_root2.clone(),
                                                    plugin_id: pid_c.clone(),
                                                    lsp: None,
                                                },
                                            );
                                            cx.notify();
                                        });
                                    }),
                            )
                        }),
                ),
        )
    } else {
        None
    };

    let m_title = model.clone();
    let pid_title = pid.clone();
    let m_toggle = model.clone();
    let pid_tog = pid.clone();
    let m_rm = model.clone();
    let pid_rm = pid.clone();
    let mp_rm = plugin.manifest_path.clone();

    div()
        .w_full()
        .p(px(8.0))
        .rounded(px(4.0))
        .bg(pal.bg_elevated)
        .border_1()
        .border_color(if is_failed {
            pal.accent_red
        } else {
            pal.border_subtle
        })
        .flex()
        .flex_col()
        .gap(px(4.0))
        // Title + On/Off + Uninstall
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(
                    div()
                        .id(("pl_title", idx))
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if enabled {
                            pal.text_bright
                        } else {
                            pal.text_muted
                        })
                        .child(pname)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_title.update(cx, |st, cx| {
                                st.wb.handle_plugins_panel_action(
                                    PluginsPanelAction::OpenInstalledDetail(pid_title.clone()),
                                );
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id(("pl_toggle", idx))
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(3.0))
                                .bg(pal.bg_chrome)
                                .cursor_pointer()
                                .text_size(px(10.0))
                                .text_color(if enabled {
                                    pal.accent_green
                                } else {
                                    pal.text_muted
                                })
                                .child(if enabled { "On" } else { "Off" })
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_toggle.update(cx, |st, cx| {
                                        st.wb.handle_plugins_panel_action(
                                            PluginsPanelAction::ToggleEnabled {
                                                id: pid_tog.clone(),
                                                enabled: !enabled,
                                            },
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .when(can_remove, |el| {
                            el.child(
                                div()
                                    .id(("pl_rm", idx))
                                    .px(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_muted)
                                    .hover(move |s| s.text_color(pal.accent_red))
                                    .child("×")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_rm.update(cx, |st, cx| {
                                            st.wb.handle_plugins_panel_action(
                                                PluginsPanelAction::RemovePlugin {
                                                    id: pid_rm.clone(),
                                                    manifest_path: mp_rm.clone(),
                                                },
                                            );
                                            cx.notify();
                                        });
                                    }),
                            )
                        }),
                ),
        )
        // Badges
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(5.0))
                .children(badges),
        )
        .when_some(failed_err, |el, e| {
            el.child(
                div()
                    .overflow_hidden()
                    .text_size(px(10.0))
                    .text_color(pal.accent_red)
                    .child(e),
            )
        })
        .when(!exts_text.is_empty(), |el| {
            el.child(
                div()
                    .overflow_hidden()
                    .text_size(px(10.0))
                    .text_color(pal.text_muted)
                    .child(exts_text),
            )
        })
        .when_some(lsp_cmd_line, |el, line| {
            el.child(
                div()
                    .overflow_hidden()
                    .font_family(mono.clone())
                    .text_size(px(10.0))
                    .text_color(pal.text_secondary)
                    .child(line),
            )
        })
        .children(theme_rows)
        .child(
            div()
                .mt(px(2.0))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(5.0))
                .children(actions),
        )
        .children(inline_editor)
        .into_any_element()
}

fn render_openvsx_tab(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> AnyElement {
    let st = model.read(cx);
    let loading = st.wb.plugin_form.openvsx_loading;
    let error = st.wb.plugin_form.openvsx_error.clone();
    let category = st.wb.plugin_form.openvsx_category.clone();
    let total = st.wb.plugin_form.openvsx_total;
    let results = st.wb.plugin_form.openvsx_results.clone();

    let m_go = model.clone();

    let cat_pills: Vec<AnyElement> = [
        ("All", ""),
        ("Themes", "Themes"),
        ("Languages", "Programming Languages"),
        ("Snippets", "Snippets"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (lbl, cat))| {
        let active = category == cat;
        let cat_s = cat.to_string();
        let m = model.clone();
        div()
            .id(("ovsx_cat", i))
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(3.0))
            .bg(if active {
                pal.bg_list_active
            } else {
                pal.bg_elevated
            })
            .cursor_pointer()
            .text_size(px(10.0))
            .text_color(if active {
                pal.text_bright
            } else {
                pal.text_secondary
            })
            .child(lbl)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m.update(cx, |st, cx| {
                    if !st.wb.plugin_form.openvsx_loading {
                        st.wb.plugin_form.openvsx_category = cat_s.clone();
                        st.wb.plugin_form.openvsx_loaded_once = true;
                        let q = st.wb.plugin_form.openvsx_query.clone();
                        st.wb.handle_plugins_panel_action(
                            PluginsPanelAction::SearchOpenVsx {
                                query: q,
                                category: cat_s.clone(),
                            },
                        );
                        cx.notify();
                    }
                });
            })
            .into_any_element()
    })
    .collect();

    let cards: Vec<AnyElement> = results
        .iter()
        .enumerate()
        .map(|(i, ext)| {
            let id_lower = ext.id.to_ascii_lowercase();
            let is_installed = st
                .wb
                .plugins
                .plugins()
                .iter()
                .any(|p| p.manifest.id.eq_ignore_ascii_case(&id_lower));
            let is_installing = st.wb.plugin_form.installing_ids.contains(&id_lower);
            let meta = format!(
                "{}{} · v{} · ↓{}",
                ext.id,
                if ext.verified { " ✓" } else { "" },
                ext.version,
                format_downloads(ext.download_count),
            );
            let ext_det = ext.clone();
            let ext_inst = ext.clone();
            let m_det = model.clone();
            let m_inst = model.clone();

            div()
                .w_full()
                .p(px(8.0))
                .rounded(px(4.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border_subtle)
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id(("ovsx_title", i))
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_bright)
                                .child(ext.display_name.clone())
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_det.update(cx, |st, cx| {
                                        st.wb.handle_plugins_panel_action(
                                            PluginsPanelAction::OpenOpenVsxDetail(Box::new(
                                                ext_det.clone(),
                                            )),
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(if is_installing {
                            div()
                                .text_size(px(10.0))
                                .text_color(pal.accent_amber)
                                .child("Installing...")
                                .into_any_element()
                        } else {
                            div()
                                .id(("ovsx_inst", i))
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(if is_installed {
                                    pal.bg_chrome
                                } else {
                                    pal.accent_blue
                                })
                                .cursor_pointer()
                                .text_size(px(10.0))
                                .text_color(if is_installed {
                                    pal.accent_green
                                } else {
                                    pal.text_on_accent
                                })
                                .child(if is_installed { "✓ Reinstall" } else { "Install" })
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_inst.update(cx, |st, cx| {
                                        st.wb.handle_plugins_panel_action(
                                            PluginsPanelAction::InstallOpenVsx(Box::new(
                                                ext_inst.clone(),
                                            )),
                                        );
                                        cx.notify();
                                    });
                                })
                                .into_any_element()
                        }),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_size(px(9.5))
                        .text_color(pal.text_muted)
                        .child(meta),
                )
                .when(!ext.description.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(pal.text_secondary)
                            .child(ext.description.clone()),
                    )
                })
                .into_any_element()
        })
        .collect();

    div()
        .flex_1()
        .w_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(5.0))
        // Search row
        .child(
            div()
                .w_full()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&inputs.openvsx_query).xsmall()),
                )
                .child(
                    div()
                        .id("ovsx_go")
                        .px(px(8.0))
                        .h(px(22.0))
                        .rounded(px(3.0))
                        .bg(pal.accent_blue)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .text_size(px(10.5))
                        .text_color(pal.text_on_accent)
                        .child("Go")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_go.update(cx, |st, cx| {
                                if !st.wb.plugin_form.openvsx_loading {
                                    st.wb.plugin_form.openvsx_loaded_once = true;
                                    let q = st.wb.plugin_form.openvsx_query.clone();
                                    let c = st.wb.plugin_form.openvsx_category.clone();
                                    st.wb.handle_plugins_panel_action(
                                        PluginsPanelAction::SearchOpenVsx {
                                            query: q,
                                            category: c,
                                        },
                                    );
                                    cx.notify();
                                }
                            });
                        }),
                ),
        )
        // Category pills
        .child(
            div()
                .w_full()
                .flex_none()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(4.0))
                .children(cat_pills),
        )
        .when(loading, |el| {
            el.child(
                div()
                    .text_size(px(11.0))
                    .text_color(pal.accent_amber)
                    .child("Searching OpenVSX Registry..."),
            )
        })
        .when_some(error, |el, err| {
            el.child(
                div()
                    .text_size(px(10.5))
                    .text_color(pal.accent_red)
                    .child(err),
            )
        })
        .when(total > 0 && !cards.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(10.0))
                    .text_color(pal.text_muted)
                    .child(format!("Showing {} of {total} on OpenVSX", cards.len())),
            )
        })
        .child(
            div()
                .id("yare_plugins_openvsx_scroll")
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(if cards.is_empty() && !loading {
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.text_muted)
                        .child("No extensions found. Try another keyword (e.g. theme, zig, rust, snippets) or press Go.")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .children(cards)
                        .into_any_element()
                }),
        )
        .into_any_element()
}

fn format_plugin_extensions(manifest: &PluginManifest) -> String {
    manifest
        .languages
        .iter()
        .take(4)
        .map(|l| {
            let exts = l
                .extensions
                .iter()
                .take(4)
                .map(|e| format!(".{}", e.trim_start_matches('.')))
                .collect::<Vec<_>>()
                .join(" ");
            if exts.is_empty() {
                l.id.clone()
            } else {
                format!("{} ({exts})", l.id)
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn format_downloads(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

fn matches_plugin_query(manifest: &PluginManifest, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if manifest.id.to_ascii_lowercase().contains(query)
        || manifest.name.to_ascii_lowercase().contains(query)
        || manifest.description.to_ascii_lowercase().contains(query)
    {
        return true;
    }
    if manifest
        .themes
        .iter()
        .any(|th| th.label.to_ascii_lowercase().contains(query))
    {
        return true;
    }
    manifest.languages.iter().any(|l| {
        l.id.to_ascii_lowercase().contains(query)
            || l.extensions
                .iter()
                .any(|e| e.to_ascii_lowercase().contains(query))
    })
}
