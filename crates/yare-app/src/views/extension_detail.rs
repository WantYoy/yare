use gpui::{
    AnyElement, App, Entity, FontWeight, Hsla, IntoElement, MouseButton, ParentElement, Styled,
    div, prelude::*, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;
use yare_plugin::{
    GrammarEngine, InstallScope, InstalledPlugin, LspBinarySource, LspInstallMethod,
    OpenVsxExtension, PluginFormat, PluginLspConfig, PluginSource, ResolvedBinarySource,
    ResolvedInstallPlan, TargetEnvironment, compact_version_display, is_newer_version,
};
use yare_workbench::actions::{ExtensionDetailAction, PluginRuntimeStatus};
use yare_workbench::state::{
    ExtensionDetailState, ExtensionDetailTab, LspBinaryStatus, LspScope, LspUpstreamStatus,
};

use crate::inputs::InputRegistry;
use crate::model::WorkbenchModel;
use crate::theme::{GpuiPalette, render_markdown_blocks};

pub fn render_extension_detail(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let detail = st.wb.extension_detail.as_ref()?;
    let installed = st
        .wb
        .plugins
        .plugins()
        .iter()
        .find(|p| p.manifest.id.eq_ignore_ascii_case(&detail.extension_id));
    let runtime_map = st.wb.collect_plugin_runtime_status();
    let rt_status = installed.and_then(|p| runtime_map.get(&p.manifest.id));
    let active_theme_id = st.wb.resolved_active_theme_id();
    let remote_label = st.wb.connection_info.as_ref().map(|i| i.label.clone());
    let target_env = st.wb.active_target_env().clone();
    let active_scope = if st.wb.connection_info.is_some() {
        LspScope::Remote
    } else {
        LspScope::Local
    };
    let binary_status = installed.and_then(|p| {
        st.wb
            .lsp_binary_status
            .get(&(active_scope, p.manifest.id.clone()))
    });
    let upstream_status = installed.and_then(|p| st.wb.lsp_upstream_status.get(&p.manifest.id));
    let global_auto_check = st.wb.config.auto_check_lsp_updates;
    let is_installing = st
        .wb
        .plugin_form
        .installing_ids
        .contains(&detail.extension_id.to_ascii_lowercase());
    let is_installing_lsp =
        installed.is_some_and(|p| st.wb.installing_lsp_plugins.contains(&p.manifest.id));
    let sys_expanded = st.system_installers_expanded;
    let mono = st.font_family.clone();

    let display_name = installed
        .map(|p| p.manifest.name.as_str())
        .or_else(|| detail.openvsx_details.as_ref().map(|d| d.display_name.as_str()))
        .or_else(|| detail.openvsx_stub.as_ref().map(|s| s.display_name.as_str()))
        .unwrap_or(detail.extension_id.as_str())
        .to_string();
    let version = installed
        .map(|p| p.manifest.version.as_str())
        .or_else(|| detail.openvsx_details.as_ref().map(|d| d.version.as_str()))
        .or_else(|| detail.openvsx_stub.as_ref().map(|s| s.version.as_str()))
        .unwrap_or("")
        .to_string();
    let publisher = installed
        .map(|p| p.manifest.author.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| detail.openvsx_details.as_ref().map(|d| d.publisher.as_str()))
        .or_else(|| detail.openvsx_stub.as_ref().map(|s| s.namespace.as_str()))
        .unwrap_or("Unknown")
        .to_string();
    let description = installed
        .map(|p| p.manifest.description.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| detail.openvsx_details.as_ref().map(|d| d.description.as_str()))
        .or_else(|| detail.openvsx_stub.as_ref().map(|s| s.description.as_str()))
        .unwrap_or("")
        .to_string();
    let format_tag = match installed.map(|p| p.format) {
        Some(PluginFormat::Yare) => "YARE",
        Some(PluginFormat::Vsix) | None => "VSIX",
    };
    let verified = detail
        .openvsx_details
        .as_ref()
        .map(|d| d.verified)
        .or_else(|| detail.openvsx_stub.as_ref().map(|s| s.verified))
        .unwrap_or(false);
    let dl_count = detail
        .openvsx_details
        .as_ref()
        .map(|d| d.download_count)
        .or_else(|| detail.openvsx_stub.as_ref().map(|s| s.download_count))
        .filter(|&n| n > 0);
    let rating_str = detail
        .openvsx_details
        .as_ref()
        .and_then(|d| d.average_rating.map(|r| format!("★ {r:.1} ({})", d.review_count)));

    let emblem_accent = if format_tag == "YARE" {
        pal.accent_cyan
    } else {
        pal.accent_blue
    };

    // Hero primary action buttons
    let mut hero_btns: Vec<AnyElement> = Vec::new();
    if let Some(plugin) = installed {
        let m_tog = model.clone();
        let pid_t = plugin.manifest.id.clone();
        let en = plugin.enabled;
        hero_btns.push(
            div()
                .id("ed_btn_toggle")
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border_strong)
                .hover(move |s| s.bg(pal.bg_hover))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(pal.text_primary)
                .child(if en { "Disable" } else { "Enable" })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_tog.update(cx, |st, cx| {
                        st.wb
                            .handle_extension_detail_action(ExtensionDetailAction::ToggleEnabled {
                                id: pid_t.clone(),
                                enabled: !en,
                            });
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        if matches!(plugin.source, PluginSource::UserDir | PluginSource::AppDir) {
            let m_rm = model.clone();
            let pid_r = plugin.manifest.id.clone();
            let mp_r = plugin.manifest_path.clone();
            hero_btns.push(
                div()
                    .id("ed_btn_uninstall")
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(pal.accent_red)
                    .child("Uninstall")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_rm.update(cx, |st, cx| {
                            st.wb.handle_extension_detail_action(
                                ExtensionDetailAction::RemovePlugin {
                                    id: pid_r.clone(),
                                    manifest_path: mp_r.clone(),
                                },
                            );
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }

        let m_cfg = model.clone();
        hero_btns.push(
            div()
                .id("ed_btn_cfg_lsp")
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(pal.accent_blue)
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(pal.text_on_accent)
                .child("Configure LSP / Remote")
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_cfg.update(cx, |st, cx| {
                        if let Some(d) = &mut st.wb.extension_detail {
                            d.active_tab = ExtensionDetailTab::LspRemote;
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        let m_man = model.clone();
        let mp_m = plugin.manifest_path.clone();
        hero_btns.push(
            div()
                .id("ed_btn_manifest")
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border_strong)
                .hover(move |s| s.bg(pal.bg_hover))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(pal.text_primary)
                .child("Open Manifest")
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_man.update(cx, |st, cx| {
                        st.wb
                            .handle_extension_detail_action(ExtensionDetailAction::OpenManifest(
                                mp_m.clone(),
                            ));
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        if let Some(ext) = build_installable_openvsx(detail) {
            let m_re = model.clone();
            hero_btns.push(
                div()
                    .id("ed_btn_reinstall")
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(pal.text_secondary)
                    .child(if is_installing {
                        "Updating..."
                    } else {
                        "Reinstall from OpenVSX"
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        if !is_installing {
                            m_re.update(cx, |st, cx| {
                                st.wb.handle_extension_detail_action(
                                    ExtensionDetailAction::InstallOpenVsx(Box::new(ext.clone())),
                                );
                                cx.notify();
                            });
                        }
                    })
                    .into_any_element(),
            );
        }
    } else if let Some(ext) = build_installable_openvsx(detail) {
        let m_in = model.clone();
        hero_btns.push(
            div()
                .id("ed_btn_install")
                .px(px(14.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .bg(pal.accent_blue)
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(pal.text_on_accent)
                .child(if is_installing {
                    "Installing .vsix..."
                } else {
                    "Install"
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    if !is_installing {
                        m_in.update(cx, |st, cx| {
                            st.wb.handle_extension_detail_action(
                                ExtensionDetailAction::InstallOpenVsx(Box::new(ext.clone())),
                            );
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
        );
    }

    // Contextual LSP / JS entrypoint callout
    let callout = render_hero_callout(
        model,
        installed,
        rt_status,
        remote_label.as_deref(),
        &target_env,
        binary_status,
        upstream_status,
        is_installing_lsp,
        pal,
    );

    // Sub-tab bar
    let active_tab = detail.active_tab;
    let tab_btn = |id: &'static str, kind: ExtensionDetailTab, label: &'static str| {
        let is_act = active_tab == kind;
        let m = model.clone();
        div()
            .id(id)
            .relative()
            .pb(px(6.0))
            .cursor_pointer()
            .text_size(px(12.5))
            .font_weight(if is_act {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(if is_act {
                pal.text_bright
            } else {
                pal.text_secondary
            })
            .child(label)
            .when(is_act, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(2.0))
                        .bg(pal.accent_blue),
                )
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m.update(cx, |st, cx| {
                    if let Some(d) = &mut st.wb.extension_detail {
                        d.active_tab = kind;
                    }
                    cx.notify();
                });
            })
    };

    let main_tab_content: AnyElement = match active_tab {
        ExtensionDetailTab::Details => {
            render_details_tab(detail, installed, &description, pal, &mono)
        }
        ExtensionDetailTab::Features => {
            render_features_tab(model, installed, active_theme_id.as_deref(), pal, &mono)
        }
        ExtensionDetailTab::LspRemote => render_lsp_remote_tab(
            model,
            inputs,
            detail,
            installed,
            rt_status,
            remote_label.as_deref(),
            &target_env,
            binary_status,
            upstream_status,
            global_auto_check,
            is_installing_lsp,
            sys_expanded,
            pal,
            &mono,
        ),
    };

    let meta_sidebar = render_metadata_sidebar(
        model,
        detail,
        installed,
        format_tag,
        &version,
        &publisher,
        pal,
        &mono,
    );

    let m_close = model.clone();

    Some(
        div()
            .flex_1()
            .w_full()
            .h_full()
            .min_h_0()
            .bg(pal.bg_editor)
            .flex()
            .flex_col()
            // 1. Top close bar
            .child(
                div()
                    .w_full()
                    .h(px(30.0))
                    .flex_none()
                    .px(px(14.0))
                    .bg(pal.bg_chrome)
                    .border_b_1()
                    .border_color(pal.border_subtle)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.text_primary)
                                    .child(format!("Extension: {display_name}")),
                            )
                            .child(pill_badge(format_tag, emblem_accent, pal.bg_elevated)),
                    )
                    .child(
                        div()
                            .id("ed_close")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(pal.text_secondary)
                            .child("✕ Close")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_close.update(cx, |st, cx| {
                                    st.wb
                                        .handle_extension_detail_action(ExtensionDetailAction::Close);
                                    cx.notify();
                                });
                            }),
                    ),
            )
            // 2. Hero Header
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .px(px(24.0))
                    .py(px(16.0))
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(18.0))
                    // Emblem tile
                    .child(
                        div()
                            .w(px(68.0))
                            .h(px(68.0))
                            .flex_none()
                            .rounded(px(8.0))
                            .bg(pal.bg_elevated)
                            .border_2()
                            .border_color(emblem_accent)
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pal.text_bright)
                                    .child(emblem_initials(&display_name)),
                            )
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(9.5))
                                    .text_color(emblem_accent)
                                    .child(format_tag),
                            ),
                    )
                    // Metadata + Actions
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(20.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(pal.text_bright)
                                            .child(display_name),
                                    )
                                    .when(!version.is_empty(), |el| {
                                        el.child(pill_badge(
                                            &format!("v{version}"),
                                            pal.text_secondary,
                                            pal.bg_elevated,
                                        ))
                                    })
                                    .when_some(installed, |el, p| {
                                        let src = match p.source {
                                            PluginSource::UserDir => "Installed",
                                            PluginSource::AppDir => "Bundled",
                                            PluginSource::WorkspaceDir => "Workspace",
                                        };
                                        el.child(pill_badge(
                                            if p.enabled { src } else { "Disabled" },
                                            if p.enabled {
                                                pal.accent_green
                                            } else {
                                                pal.text_muted
                                            },
                                            pal.bg_elevated,
                                        ))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(pal.accent_cyan)
                                            .child(publisher),
                                    )
                                    .when(verified, |el| {
                                        el.child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(pal.accent_green)
                                                .child("✓ Verified"),
                                        )
                                    })
                                    .when_some(dl_count, |el, dl| {
                                        el.child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(pal.text_secondary)
                                                .child(format!("↓ {}", format_count(dl))),
                                        )
                                    })
                                    .when_some(rating_str, |el, r| {
                                        el.child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(pal.accent_amber)
                                                .child(r),
                                        )
                                    })
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_size(px(11.0))
                                            .text_color(pal.text_muted)
                                            .child(detail.extension_id.clone()),
                                    ),
                            )
                            .when(!description.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(pal.text_primary)
                                        .child(description),
                                )
                            })
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(8.0))
                                    .children(hero_btns),
                            )
                            .children(callout),
                    ),
            )
            // 3. Sub-tab strip
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .px(px(24.0))
                    .border_b_1()
                    .border_color(pal.border_subtle)
                    .flex()
                    .flex_row()
                    .gap(px(20.0))
                    .child(tab_btn("ed_tab_details", ExtensionDetailTab::Details, "Details"))
                    .child(tab_btn(
                        "ed_tab_features",
                        ExtensionDetailTab::Features,
                        "Features & Contributions",
                    ))
                    .child(tab_btn(
                        "ed_tab_lsp",
                        ExtensionDetailTab::LspRemote,
                        "LSP & Remote",
                    )),
            )
            // 4. Two-column scrollable body
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .id("yare_ext_detail_main_scroll")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .px(px(24.0))
                            .py(px(16.0))
                            .child(main_tab_content),
                    )
                    .child(
                        div()
                            .id("yare_ext_detail_meta_scroll")
                            .w(px(236.0))
                            .flex_none()
                            .h_full()
                            .overflow_y_scroll()
                            .border_l_1()
                            .border_color(pal.border_subtle)
                            .p(px(16.0))
                            .child(meta_sidebar),
                    ),
            )
            .into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_hero_callout(
    model: &Entity<WorkbenchModel>,
    installed: Option<&InstalledPlugin>,
    rt_status: Option<&PluginRuntimeStatus>,
    remote_label: Option<&str>,
    target_env: &TargetEnvironment,
    binary_status: Option<&LspBinaryStatus>,
    upstream_status: Option<&LspUpstreamStatus>,
    is_installing_lsp: bool,
    pal: GpuiPalette,
) -> Option<AnyElement> {
    let plugin = installed?;
    if let Some(js_entry) = &plugin.manifest.js_entrypoint
        && plugin.manifest.lsp.is_none()
    {
        let m = model.clone();
        return Some(
            div()
                .mt(px(6.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(4.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.accent_amber)
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(pal.accent_amber)
                        .child(format!(
                            "⚠ This VS Code .vsix defines a Node.js entrypoint (`{js_entry}`). Declarative grammars/themes/snippets work automatically; bind a language server in"
                        )),
                )
                .child(
                    div()
                        .id("ed_callout_lsp_link")
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(pal.accent_blue)
                        .hover(|s| s.underline())
                        .child("LSP & Remote")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m.update(cx, |st, cx| {
                                if let Some(d) = &mut st.wb.extension_detail {
                                    d.active_tab = ExtensionDetailTab::LspRemote;
                                }
                                cx.notify();
                            });
                        }),
                )
                .into_any_element(),
        );
    }

    let lsp = plugin.manifest.lsp.as_ref()?;
    let (status_text, status_color) = match rt_status {
        Some(PluginRuntimeStatus::Running {
            scope, server_name, ..
        }) => (
            format!("LSP Running ({scope}: {server_name})"),
            pal.accent_green,
        ),
        Some(PluginRuntimeStatus::Starting { scope }) => {
            (format!("LSP Starting on {scope}..."), pal.accent_amber)
        }
        Some(PluginRuntimeStatus::Failed { scope, error }) => {
            (format!("LSP Failed on {scope}: {error}"), pal.accent_red)
        }
        None => {
            let host_desc = match remote_label {
                Some(h) => format!("Remote host `{h}` (zero local cache)"),
                None => "Local host (connect remote to run on cloud host)".to_string(),
            };
            (
                format!("LSP Bound: `{}` -> {host_desc}", lsp.full_command()),
                pal.accent_cyan,
            )
        }
    };

    let m_rst = model.clone();
    let pid_r = plugin.manifest.id.clone();

    let plans = lsp.resolve_install_plans(&plugin.manifest.id, target_env);
    let sandbox_plan = plans
        .iter()
        .find(|p| p.scope == InstallScope::Sandbox && (p.recommended || p.available));
    let best_plan = sandbox_plan.or_else(|| plans.iter().find(|p| p.recommended || p.available));
    let probe = match binary_status {
        Some(LspBinaryStatus::Probed(p)) => Some(p),
        _ => None,
    };
    let active_ver = probe.and_then(|p| p.active_version(lsp.binary_source));
    let update_ver = match (active_ver, upstream_status) {
        (Some(inst), Some(LspUpstreamStatus::Latest(info)))
            if is_newer_version(inst, &info.version) =>
        {
            Some(info.version.as_str())
        }
        _ => None,
    };

    let quick_install_el: Option<AnyElement> = if is_installing_lsp {
        Some(
            div()
                .text_size(px(11.0))
                .text_color(pal.accent_amber)
                .child("Installing / Updating LSP...")
                .into_any_element(),
        )
    } else if let Some(new_ver) = update_ver
        && let Some(plan) = sandbox_plan.or(best_plan)
    {
        let m_up = model.clone();
        let pid_u = plugin.manifest.id.clone();
        let pname_u = plugin.manifest.name.clone();
        let cmd_u = plan.command.clone();
        let inter_u = plan.interactive;
        Some(
            div()
                .id("ed_hero_update_lsp")
                .px(px(8.0))
                .py(px(2.5))
                .rounded(px(3.0))
                .bg(pal.accent_blue)
                .cursor_pointer()
                .text_size(px(11.0))
                .text_color(pal.text_on_accent)
                .child(format!(
                    "⬆ Update Sandbox ({})",
                    compact_version_display(new_ver)
                ))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_up.update(cx, |st, cx| {
                        st.wb.handle_extension_detail_action(
                            ExtensionDetailAction::InstallLspServer {
                                plugin_id: pid_u.clone(),
                                plugin_name: pname_u.clone(),
                                command: cmd_u.clone(),
                                interactive: inter_u,
                            },
                        );
                        cx.notify();
                    });
                })
                .into_any_element(),
        )
    } else if let Some(plan) = best_plan {
        let btn_lbl = if plan.scope == InstallScope::Sandbox {
            if probe.is_some_and(|p| p.sandbox_path.is_some()) {
                format!("Reinstall Sandbox ({})", plan.badge)
            } else if remote_label.is_some() {
                format!("Install Remote Sandbox ({})", plan.badge)
            } else {
                format!("Install Sandbox ({})", plan.badge)
            }
        } else if remote_label.is_some() {
            format!("Install on Remote ({})", plan.badge)
        } else {
            format!("Install Locally ({})", plan.badge)
        };
        let m_in = model.clone();
        let pid_i = plugin.manifest.id.clone();
        let pname_i = plugin.manifest.name.clone();
        let cmd_i = plan.command.clone();
        let inter_i = plan.interactive;
        Some(
            div()
                .id("ed_hero_install_lsp")
                .px(px(8.0))
                .py(px(2.5))
                .rounded(px(3.0))
                .bg(pal.bg_chrome)
                .border_1()
                .border_color(pal.border_strong)
                .hover(move |s| s.bg(pal.bg_hover))
                .cursor_pointer()
                .text_size(px(11.0))
                .text_color(pal.text_primary)
                .child(btn_lbl)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_in.update(cx, |st, cx| {
                        st.wb.handle_extension_detail_action(
                            ExtensionDetailAction::InstallLspServer {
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
        )
    } else {
        None
    };

    Some(
        div()
            .mt(px(6.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(4.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(status_color)
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(status_color)
                    .child(status_text),
            )
            .child(
                div()
                    .id("ed_hero_restart_lsp")
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(3.0))
                    .bg(pal.bg_chrome)
                    .border_1()
                    .border_color(pal.border_strong)
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .text_color(pal.text_primary)
                    .child("Restart LSP")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_rst.update(cx, |st, cx| {
                            st.wb
                                .handle_extension_detail_action(ExtensionDetailAction::RestartLsp(
                                    pid_r.clone(),
                                ));
                            cx.notify();
                        });
                    }),
            )
            .children(quick_install_el)
            .into_any_element(),
    )
}

fn render_details_tab(
    detail: &ExtensionDetailState,
    installed: Option<&InstalledPlugin>,
    description: &str,
    pal: GpuiPalette,
    mono: &gpui::SharedString,
) -> AnyElement {
    let mut blocks: Vec<AnyElement> = Vec::new();
    if detail.loading_openvsx {
        blocks.push(
            div()
                .text_size(px(12.5))
                .text_color(pal.text_secondary)
                .child("Loading README and details from OpenVSX...")
                .into_any_element(),
        );
    }
    if let Some(err) = &detail.openvsx_error {
        blocks.push(
            div()
                .text_size(px(11.5))
                .text_color(pal.accent_amber)
                .child(format!("OpenVSX fetch notice: {err}"))
                .into_any_element(),
        );
    }

    let md = detail.local_readme.as_deref().or_else(|| {
        detail
            .openvsx_details
            .as_ref()
            .and_then(|d| d.readme_markdown.as_deref())
    });

    if let Some(src) = md
        && !src.trim().is_empty()
    {
        blocks.extend(render_markdown_blocks(src, pal, mono));
    } else {
        if !description.is_empty() {
            blocks.push(
                div()
                    .text_size(px(13.0))
                    .text_color(pal.text_primary)
                    .child(description.to_string())
                    .into_any_element(),
            );
        }
        if let Some(p) = installed {
            blocks.push(
                div()
                    .mt(px(8.0))
                    .text_size(px(12.0))
                    .text_color(pal.text_muted)
                    .child("This extension does not include a README.md file.")
                    .into_any_element(),
            );
            blocks.push(
                div()
                    .mt(px(4.0))
                    .text_size(px(12.0))
                    .text_color(pal.text_secondary)
                    .child(format!(
                        "Contributions: {} language(s), {} grammar(s), {} theme(s), {} snippet set(s), LSP: {}.",
                        p.manifest.languages.len(),
                        p.manifest.grammars.len(),
                        p.manifest.themes.len(),
                        p.manifest.snippets.len(),
                        if p.manifest.lsp.is_some() {
                            "Configured"
                        } else {
                            "Not configured"
                        }
                    ))
                    .into_any_element(),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .children(blocks)
        .into_any_element()
}

fn render_features_tab(
    model: &Entity<WorkbenchModel>,
    installed: Option<&InstalledPlugin>,
    active_theme_id: Option<&str>,
    pal: GpuiPalette,
    mono: &gpui::SharedString,
) -> AnyElement {
    let Some(plugin) = installed else {
        return div()
            .text_size(px(12.5))
            .text_color(pal.text_secondary)
            .child("Install this extension first to inspect its unpacked grammars, themes, snippets, and language configurations.")
            .into_any_element();
    };
    let m = &plugin.manifest;

    let heading = |txt: String| {
        div()
            .mt(px(8.0))
            .mb(px(4.0))
            .text_size(px(14.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(pal.text_bright)
            .child(txt)
    };

    let grammars: Vec<AnyElement> = m
        .grammars
        .iter()
        .map(|g| {
            let (badge, col) = match g.engine {
                GrammarEngine::SweetLine => ("SweetLine", pal.accent_green),
                GrammarEngine::TextMate => ("TextMate", pal.accent_amber),
            };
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
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(pill_badge(badge, col, pal.bg_chrome))
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_size(px(11.5))
                                .text_color(pal.text_bright)
                                .child(g.syntax_key.clone()),
                        )
                        .when_some(g.language.clone(), |el, l| {
                            el.child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(pal.text_secondary)
                                    .child(format!("language: {l}")),
                            )
                        }),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(10.0))
                        .text_color(pal.text_muted)
                        .child(g.path.display().to_string()),
                )
                .into_any_element()
        })
        .collect();

    let languages: Vec<AnyElement> = m
        .languages
        .iter()
        .map(|lang| {
            let exts: Vec<String> = lang
                .extensions
                .iter()
                .map(|e| format!(".{e}"))
                .chain(lang.filenames.iter().cloned())
                .collect();
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(pal.text_bright)
                        .child(lang.id.clone()),
                )
                .when(!exts.is_empty(), |el| {
                    el.child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(11.0))
                            .text_color(pal.text_secondary)
                            .child(exts.join("  ")),
                    )
                })
                .when(lang.configuration.is_some(), |el| {
                    el.child(pill_badge(
                        "Brackets & Comments",
                        pal.accent_cyan,
                        pal.bg_elevated,
                    ))
                })
                .into_any_element()
        })
        .collect();

    let themes: Vec<AnyElement> = m
        .themes
        .iter()
        .enumerate()
        .map(|(i, th)| {
            let is_active = active_theme_id == Some(th.id.as_str());
            let kind = if th.ui_theme.eq_ignore_ascii_case("vs")
                || th.ui_theme.eq_ignore_ascii_case("hc-light")
            {
                "Light"
            } else {
                "Dark"
            };
            let tid = th.id.clone();
            let m_th = model.clone();
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(pill_badge(kind, pal.text_secondary, pal.bg_elevated))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(pal.text_primary)
                        .child(th.label.clone()),
                )
                .when(plugin.enabled, |el| {
                    el.child(
                        div()
                            .id(("ed_feat_theme", i))
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(if is_active {
                                pal.accent_remote
                            } else {
                                pal.accent_blue
                            })
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .text_color(pal.text_on_accent)
                            .child(if is_active { "✓ Active" } else { "Apply" })
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_th.update(cx, |st, cx| {
                                    st.wb.handle_extension_detail_action(
                                        ExtensionDetailAction::ApplyTheme(if is_active {
                                            None
                                        } else {
                                            Some(tid.clone())
                                        }),
                                    );
                                    cx.notify();
                                });
                            }),
                    )
                })
                .into_any_element()
        })
        .collect();

    let snippets: Vec<AnyElement> = m
        .snippets
        .iter()
        .map(|s| {
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(11.5))
                        .text_color(pal.text_bright)
                        .child(s.language.clone()),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(10.5))
                        .text_color(pal.text_muted)
                        .child(s.path.display().to_string()),
                )
                .into_any_element()
        })
        .collect();

    let folding: Vec<AnyElement> = m
        .folding
        .iter()
        .map(|r| {
            let target = if r.languages.is_empty() {
                "all".to_string()
            } else {
                r.languages.join(", ")
            };
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(pill_badge(&target, pal.accent_cyan, pal.bg_elevated))
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(11.0))
                        .text_color(pal.text_primary)
                        .child(r.summary_label()),
                )
                .into_any_element()
        })
        .collect();

    let tasks: Vec<AnyElement> = m
        .tasks
        .iter()
        .map(|tk| {
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(pal.text_bright)
                        .child(tk.name.clone()),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(11.0))
                        .text_color(pal.accent_cyan)
                        .child(tk.command.clone()),
                )
                .into_any_element()
        })
        .collect();

    let none_el = || {
        div()
            .text_size(px(11.5))
            .text_color(pal.text_muted)
            .child("None")
            .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(heading(format!("Syntax Grammars ({})", m.grammars.len())))
        .children(if grammars.is_empty() {
            vec![none_el()]
        } else {
            grammars
        })
        .child(heading(format!("Languages ({})", m.languages.len())))
        .children(if languages.is_empty() {
            vec![none_el()]
        } else {
            languages
        })
        .child(heading(format!("Color Themes ({})", m.themes.len())))
        .children(if themes.is_empty() {
            vec![none_el()]
        } else {
            themes
        })
        .child(heading(format!("Snippets ({})", m.snippets.len())))
        .children(if snippets.is_empty() {
            vec![none_el()]
        } else {
            snippets
        })
        .child(heading(format!("Code Folding Rules ({})", m.folding.len())))
        .children(if folding.is_empty() {
            vec![none_el()]
        } else {
            folding
        })
        .child(heading(format!("Quick Run Tasks ({})", m.tasks.len())))
        .children(if tasks.is_empty() {
            vec![none_el()]
        } else {
            tasks
        })
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_lsp_remote_tab(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    detail: &ExtensionDetailState,
    installed: Option<&InstalledPlugin>,
    rt_status: Option<&PluginRuntimeStatus>,
    remote_label: Option<&str>,
    target_env: &TargetEnvironment,
    binary_status: Option<&LspBinaryStatus>,
    upstream_status: Option<&LspUpstreamStatus>,
    global_auto_check: bool,
    is_installing_lsp: bool,
    sys_expanded: bool,
    pal: GpuiPalette,
    mono: &gpui::SharedString,
) -> AnyElement {
    let target_line = match remote_label {
        Some(host) => format!("Target: Remote `{host}` · {}", target_env.summary_label()),
        None => format!("Target: Local Machine · {}", target_env.summary_label()),
    };
    let sandbox_dir = installed.and_then(|p| target_env.sandbox_dir_for(&p.manifest.id));
    let m_probe = model.clone();

    let mut sections: Vec<AnyElement> = Vec::new();

    // 1. Target Execution Environment & Zero-Pollution Sandbox card
    let mut env_card = div()
        .w_full()
        .p(px(12.0))
        .rounded(px(5.0))
        .bg(pal.bg_elevated)
        .border_1()
        .border_color(pal.border_strong)
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.text_bright)
                .child("Target Execution Environment & Zero-Pollution LSP Sandbox"),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(pal.text_secondary)
                .child(
                    "• Existing system LSPs (apt / rustup / go / brew) are detected and reused automatically.\n\
                     • Installing or updating through yare places binaries inside an isolated per-plugin sandbox (<data>/yare/lsp/<plugin-id>/) — never polluting ~/.local/bin, ~/go/bin, ~/.cargo/bin, or global package directories.\n\
                     • Uninstall the sandbox at any time to cleanly fall back to your system binary.",
                ),
        );

    let mut env_btns = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if remote_label.is_some() {
                    pal.accent_green
                } else {
                    pal.accent_cyan
                })
                .child(target_line),
        )
        .child(
            div()
                .id("ed_reprobe_env")
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .bg(pal.bg_chrome)
                .border_1()
                .border_color(pal.border_strong)
                .hover(move |s| s.bg(pal.bg_hover))
                .cursor_pointer()
                .text_size(px(11.0))
                .text_color(pal.text_primary)
                .child("Re-probe Env")
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_probe.update(cx, |st, cx| {
                        st.wb
                            .handle_extension_detail_action(ExtensionDetailAction::ProbeEnvironment);
                        cx.notify();
                    });
                }),
        );

    if let Some(plugin) = installed
        && plugin.manifest.lsp.is_some()
    {
        let m_chk = model.clone();
        let pid_c = plugin.manifest.id.clone();
        let m_upd = model.clone();
        let pid_u = plugin.manifest.id.clone();
        env_btns = env_btns
            .child(
                div()
                    .id("ed_check_bins")
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(3.0))
                    .bg(pal.bg_chrome)
                    .border_1()
                    .border_color(pal.border_strong)
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .text_color(pal.text_primary)
                    .child("Check Binaries")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_chk.update(cx, |st, cx| {
                            st.wb.handle_extension_detail_action(
                                ExtensionDetailAction::CheckLspBinary(pid_c.clone()),
                            );
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .id("ed_check_updates")
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(3.0))
                    .bg(pal.bg_chrome)
                    .border_1()
                    .border_color(pal.border_strong)
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .text_color(pal.text_primary)
                    .child("Check Updates")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_upd.update(cx, |st, cx| {
                            st.wb.handle_extension_detail_action(
                                ExtensionDetailAction::CheckUpstreamUpdate(pid_u.clone()),
                            );
                            cx.notify();
                        });
                    }),
            );
    }

    env_card = env_card.child(env_btns);
    if let Some(sb) = sandbox_dir {
        env_card = env_card.child(
            div()
                .font_family(mono.clone())
                .text_size(px(10.5))
                .text_color(pal.text_muted)
                .child(format!("Sandbox path: {sb}")),
        );
    }
    sections.push(env_card.into_any_element());

    let Some(plugin) = installed else {
        sections.push(
            div()
                .text_size(px(12.0))
                .text_color(pal.text_secondary)
                .child("Install this extension first to bind a language server (`yare-lsp.toml`).")
                .into_any_element(),
        );
        return div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .children(sections)
            .into_any_element();
    };

    // 2. Dual-Source Comparison, Auto-Update & Multi-Strategy Installers
    if let Some(lsp) = &plugin.manifest.lsp {
        let mut effective = lsp.clone();
        let pin = detail.lsp_target_version.trim();
        effective.target_version = if pin.is_empty() {
            None
        } else {
            Some(pin.to_string())
        };
        let plans = effective.resolve_install_plans(&plugin.manifest.id, target_env);
        let best_sandbox_plan = plans
            .iter()
            .find(|p| p.scope == InstallScope::Sandbox && (p.recommended || p.available));

        let active_badge = match binary_status {
            Some(LspBinaryStatus::Probed(p)) => match p.active_source(lsp.binary_source) {
                Some(ResolvedBinarySource::Sandbox) => {
                    Some(pill_badge("Active: Sandbox", pal.accent_green, pal.bg_elevated))
                }
                Some(ResolvedBinarySource::System) => {
                    Some(pill_badge("Active: System", pal.accent_cyan, pal.bg_elevated))
                }
                None => Some(pill_badge("Not Installed", pal.accent_red, pal.bg_elevated)),
            },
            Some(LspBinaryStatus::Checking) => {
                Some(pill_badge("Probing...", pal.accent_amber, pal.bg_elevated))
            }
            None => None,
        };

        let kv_row = |label: &'static str, val: AnyElement| {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(12.0))
                .child(
                    div()
                        .w(px(140.0))
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(pal.text_secondary)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(val))
        };

        let sys_el: AnyElement = match binary_status {
            Some(LspBinaryStatus::Checking) => div()
                .text_size(px(11.0))
                .text_color(pal.accent_amber)
                .child("Probing target PATH...")
                .into_any_element(),
            Some(LspBinaryStatus::Probed(p)) => {
                if let Some(path) = &p.system_path {
                    let v = p
                        .system_version
                        .as_deref()
                        .map(compact_version_display)
                        .filter(|s| !s.is_empty())
                        .map(|v| format!("  ({v})"))
                        .unwrap_or_default();
                    div()
                        .font_family(mono.clone())
                        .text_size(px(11.0))
                        .text_color(pal.accent_cyan)
                        .child(format!("✓ {path}{v}"))
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.text_muted)
                        .child("Not found in system PATH")
                        .into_any_element()
                }
            }
            None => div()
                .text_size(px(11.0))
                .text_color(pal.text_muted)
                .child("Not checked yet — click `Check Binaries`")
                .into_any_element(),
        };

        let sb_el: AnyElement = match binary_status {
            Some(LspBinaryStatus::Checking) => div()
                .text_size(px(11.0))
                .text_color(pal.accent_amber)
                .child("Probing sandbox...")
                .into_any_element(),
            Some(LspBinaryStatus::Probed(p)) => {
                if let Some(path) = &p.sandbox_path {
                    let v = p
                        .sandbox_version
                        .as_deref()
                        .map(compact_version_display)
                        .filter(|s| !s.is_empty())
                        .map(|v| format!("  ({v})"))
                        .unwrap_or_default();
                    let m_un = model.clone();
                    let pid_un = plugin.manifest.id.clone();
                    let pn_un = plugin.manifest.name.clone();
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_size(px(11.0))
                                .text_color(pal.accent_green)
                                .child(format!("✓ {path}{v}")),
                        )
                        .when(!is_installing_lsp, |el| {
                            el.child(
                                div()
                                    .id("ed_uninstall_sb")
                                    .px(px(7.0))
                                    .py(px(1.5))
                                    .rounded(px(3.0))
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .text_color(pal.accent_red)
                                    .child("Uninstall Sandbox")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_un.update(cx, |st, cx| {
                                            st.wb.handle_extension_detail_action(
                                                ExtensionDetailAction::UninstallLspSandbox {
                                                    plugin_id: pid_un.clone(),
                                                    plugin_name: pn_un.clone(),
                                                },
                                            );
                                            cx.notify();
                                        });
                                    }),
                            )
                        })
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.text_muted)
                        .child("Not installed (zero pollution)")
                        .into_any_element()
                }
            }
            None => div()
                .text_size(px(11.0))
                .text_color(pal.text_muted)
                .child("Not checked yet")
                .into_any_element(),
        };

        let up_el: AnyElement = match upstream_status {
            Some(LspUpstreamStatus::Checking) => div()
                .text_size(px(11.0))
                .text_color(pal.accent_amber)
                .child("Checking upstream registry...")
                .into_any_element(),
            Some(LspUpstreamStatus::Latest(info)) => {
                let active_ver = match binary_status {
                    Some(LspBinaryStatus::Probed(p)) => p.active_version(lsp.binary_source),
                    _ => None,
                };
                let has_upd = active_ver.is_some_and(|v| is_newer_version(v, &info.version));
                if has_upd {
                    let mut row = div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.accent_amber)
                                .child(format!(
                                    "⬆ {} available (via {})",
                                    compact_version_display(&info.version),
                                    info.source
                                )),
                        );
                    if !is_installing_lsp
                        && let Some(plan) = best_sandbox_plan
                    {
                        let m_up = model.clone();
                        let pid_u = plugin.manifest.id.clone();
                        let pn_u = plugin.manifest.name.clone();
                        let cmd_u = plan.command.clone();
                        let inter_u = plan.interactive;
                        row = row.child(
                            div()
                                .id("ed_up_sb_btn")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(pal.accent_blue)
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(pal.text_on_accent)
                                .child(format!("⬆ Update Sandbox ({})", plan.badge))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_up.update(cx, |st, cx| {
                                        st.wb.handle_extension_detail_action(
                                            ExtensionDetailAction::InstallLspServer {
                                                plugin_id: pid_u.clone(),
                                                plugin_name: pn_u.clone(),
                                                command: cmd_u.clone(),
                                                interactive: inter_u,
                                            },
                                        );
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    row.into_any_element()
                } else if active_ver.is_some() {
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.accent_green)
                        .child(format!(
                            "✓ Up to date ({} via {})",
                            compact_version_display(&info.version),
                            info.source
                        ))
                        .into_any_element()
                } else {
                    div()
                        .font_family(mono.clone())
                        .text_size(px(11.0))
                        .text_color(pal.accent_cyan)
                        .child(format!(
                            "{} (via {})",
                            compact_version_display(&info.version),
                            info.source
                        ))
                        .into_any_element()
                }
            }
            Some(LspUpstreamStatus::Unavailable) => div()
                .text_size(px(11.0))
                .text_color(pal.text_muted)
                .child("Unavailable (no upstream registry or offline)")
                .into_any_element(),
            None => div()
                .text_size(px(11.0))
                .text_color(pal.text_muted)
                .child("Not checked yet — click `Check Updates`")
                .into_any_element(),
        };

        // Binary source segmented switcher
        let src_btns: Vec<AnyElement> = [
            LspBinarySource::Auto,
            LspBinarySource::System,
            LspBinarySource::Sandbox,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, cand)| {
            let active = detail.lsp_binary_source == cand;
            let m_src = model.clone();
            let lsp_base = lsp.clone();
            let ext_root = plugin.root_dir.clone();
            let pid_s = plugin.manifest.id.clone();
            div()
                .id(("ed_bin_src", i))
                .px(px(8.0))
                .py(px(2.5))
                .rounded(px(3.0))
                .bg(if active {
                    pal.bg_list_active
                } else {
                    pal.bg_elevated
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
                .child(cand.label())
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_src.update(cx, |st, cx| {
                        if let Some(d) = &mut st.wb.extension_detail {
                            d.lsp_binary_source = cand;
                        }
                        let mut updated = lsp_base.clone();
                        updated.binary_source = cand;
                        st.wb.handle_extension_detail_action(
                            ExtensionDetailAction::SaveLspConfig {
                                ext_root: ext_root.clone(),
                                plugin_id: pid_s.clone(),
                                lsp: Some(Box::new(updated)),
                            },
                        );
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

        // Per-plugin auto-check toggle
        let auto_on = detail.lsp_auto_check_updates;
        let m_auto = model.clone();
        let lsp_auto = lsp.clone();
        let ext_root_a = plugin.root_dir.clone();
        let pid_a = plugin.manifest.id.clone();

        // Version pin
        let m_pin = model.clone();
        let lsp_pin = lsp.clone();
        let ext_root_p = plugin.root_dir.clone();
        let pid_p = plugin.manifest.id.clone();

        sections.push(
            div()
                .w_full()
                .p(px(12.0))
                .rounded(px(5.0))
                .bg(pal.bg_chrome)
                .border_1()
                .border_color(pal.border_strong)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_bright)
                                .child("Binary Sources & Auto-Update"),
                        )
                        .children(active_badge),
                )
                .child(kv_row("System PATH:", sys_el))
                .child(kv_row("yare Sandbox:", sb_el))
                .child(kv_row("Upstream Latest:", up_el))
                .child(kv_row(
                    "Binary Source:",
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(5.0))
                        .children(src_btns)
                        .into_any_element(),
                ))
                .child(kv_row(
                    "Startup Update Check:",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .id("ed_auto_check_toggle")
                                .cursor_pointer()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(11.5))
                                .text_color(pal.text_primary)
                                .child(if auto_on { "☑" } else { "☐" })
                                .child("Check for LSP updates when yare starts")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_auto.update(cx, |st, cx| {
                                        let next = !auto_on;
                                        if let Some(d) = &mut st.wb.extension_detail {
                                            d.lsp_auto_check_updates = next;
                                        }
                                        let mut updated = lsp_auto.clone();
                                        updated.auto_check_updates = next;
                                        st.wb.handle_extension_detail_action(
                                            ExtensionDetailAction::SaveLspConfig {
                                                ext_root: ext_root_a.clone(),
                                                plugin_id: pid_a.clone(),
                                                lsp: Some(Box::new(updated)),
                                            },
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .when(!global_auto_check, |el| {
                            el.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(pal.accent_amber)
                                    .child("Note: Global startup update checks are disabled in Editor Settings."),
                            )
                        })
                        .into_any_element(),
                ))
                .child(kv_row(
                    "Version Pin (optional):",
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .w(px(210.0))
                                .child(Input::new(&inputs.ext_lsp_target_ver).xsmall()),
                        )
                        .child(
                            div()
                                .id("ed_save_pin")
                                .px(px(8.0))
                                .py(px(2.5))
                                .rounded(px(3.0))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border_strong)
                                .hover(move |s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(pal.text_primary)
                                .child("Save Pin")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_pin.update(cx, |st, cx| {
                                        let pin_str = st
                                            .wb
                                            .extension_detail
                                            .as_ref()
                                            .map(|d| d.lsp_target_version.trim().to_string())
                                            .unwrap_or_default();
                                        let mut updated = lsp_pin.clone();
                                        updated.target_version = if pin_str.is_empty() {
                                            None
                                        } else {
                                            Some(pin_str)
                                        };
                                        st.wb.handle_extension_detail_action(
                                            ExtensionDetailAction::SaveLspConfig {
                                                ext_root: ext_root_p.clone(),
                                                plugin_id: pid_p.clone(),
                                                lsp: Some(Box::new(updated)),
                                            },
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .into_any_element(),
                ))
                .into_any_element(),
        );

        // 3. Multi-Strategy Installers (Sandbox first, System collapsible)
        if !lsp.install.is_empty() {
            let sandbox_plans: Vec<&ResolvedInstallPlan> = plans
                .iter()
                .filter(|p| p.scope == InstallScope::Sandbox)
                .collect();
            let system_plans: Vec<&ResolvedInstallPlan> = plans
                .iter()
                .filter(|p| p.scope == InstallScope::System)
                .collect();

            if let Some(hint) = lsp.install_hint.as_deref().filter(|s| !s.trim().is_empty()) {
                sections.push(
                    div()
                        .text_size(px(11.5))
                        .text_color(pal.text_secondary)
                        .child(hint.to_string())
                        .into_any_element(),
                );
            }

            if !sandbox_plans.is_empty() {
                sections.push(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.text_bright)
                        .child(format!(
                            "Isolated Sandbox Installers ({}) — Zero Pollution",
                            sandbox_plans.len()
                        ))
                        .into_any_element(),
                );
                for (i, plan) in sandbox_plans.iter().enumerate() {
                    sections.push(render_install_plan_card(
                        model,
                        plugin,
                        plan,
                        i,
                        remote_label.is_some(),
                        is_installing_lsp,
                        pal,
                        mono,
                    ));
                }
            }

            if !system_plans.is_empty() {
                let any_sb = sandbox_plans.iter().any(|p| p.available);
                let show_sys = sys_expanded || !any_sb;
                let m_tog = model.clone();
                sections.push(
                    div()
                        .id("ed_toggle_sys_installers")
                        .cursor_pointer()
                        .text_size(px(12.5))
                        .text_color(pal.text_secondary)
                        .hover(move |s| s.text_color(pal.text_bright))
                        .child(format!(
                            "{} System / Global Package Managers ({}) — Modifies System",
                            if show_sys { "▾" } else { "▸" },
                            system_plans.len()
                        ))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_tog.update(cx, |st, cx| {
                                st.system_installers_expanded = !st.system_installers_expanded;
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                );
                if show_sys {
                    sections.push(
                        div()
                            .text_size(px(11.0))
                            .text_color(pal.accent_amber)
                            .child("⚠ These commands install into your system or user-global PATH rather than yare's isolated sandbox.")
                            .into_any_element(),
                    );
                    for (i, plan) in system_plans.iter().enumerate() {
                        sections.push(render_install_plan_card(
                            model,
                            plugin,
                            plan,
                            100 + i,
                            remote_label.is_some(),
                            is_installing_lsp,
                            pal,
                            mono,
                        ));
                    }
                }
            }
        }
    }

    // 4. Language Server Binding Form (`yare-lsp.toml`)
    let form_row = |label: &'static str, input: &Entity<gpui_component::input::InputState>| {
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .w(px(140.0))
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(pal.text_primary)
                    .child(label),
            )
            .child(div().w(px(360.0)).child(Input::new(input).small()))
    };

    let m_save = model.clone();
    let m_clear = model.clone();
    let ext_root_s = plugin.root_dir.clone();
    let ext_root_c = plugin.root_dir.clone();
    let pid_s = plugin.manifest.id.clone();
    let pid_c = plugin.manifest.id.clone();
    let existing_lsp = plugin.manifest.lsp.clone();
    let has_lsp = plugin.manifest.lsp.is_some();

    sections.push(
        div()
            .w_full()
            .mt(px(4.0))
            .pt(px(10.0))
            .border_t_1()
            .border_color(pal.border_subtle)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text_bright)
                    .child("Language Server Binding (saved to yare-lsp.toml)"),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(pal.text_muted)
                    .child("Works identically for both VS Code .vsix and native .yare extensions. Leave Command empty to disable LSP for this extension."),
            )
            .child(form_row("Server Command:", &inputs.ext_lsp_cmd))
            .child(form_row("Arguments:", &inputs.ext_lsp_args))
            .child(form_row("Language IDs:", &inputs.ext_lsp_langs))
            .child(form_row("Trigger Chars:", &inputs.ext_lsp_triggers))
            .child(form_row("Custom Install Cmd:", &inputs.ext_lsp_install_cmd))
            .child(
                div()
                    .mt(px(4.0))
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("ed_save_lsp_cfg")
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .bg(pal.accent_blue)
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(pal.text_on_accent)
                            .child("Save & Activate LSP")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_save.update(cx, |st, cx| {
                                    let Some(d) = &st.wb.extension_detail else {
                                        return;
                                    };
                                    let cmd = d.lsp_command.trim().to_string();
                                    let lsp_cfg = if cmd.is_empty() {
                                        None
                                    } else {
                                        let args = d
                                            .lsp_args
                                            .split_whitespace()
                                            .map(String::from)
                                            .collect();
                                        let languages = d
                                            .lsp_languages
                                            .split([',', ' ', ';'])
                                            .map(str::trim)
                                            .filter(|s| !s.is_empty())
                                            .map(String::from)
                                            .collect();
                                        let triggers = d
                                            .lsp_triggers
                                            .split_whitespace()
                                            .map(String::from)
                                            .collect();
                                        let ex = existing_lsp.as_ref();
                                        let mut install =
                                            ex.map(|l| l.install.clone()).unwrap_or_default();
                                        install.retain(|m| !matches!(m, LspInstallMethod::Command { label, .. } if label.as_deref() == Some("Custom override")));
                                        let custom = d.lsp_install_cmd.trim();
                                        if !custom.is_empty() {
                                            install.insert(
                                                0,
                                                LspInstallMethod::Command {
                                                    label: Some("Custom override".to_string()),
                                                    command: custom.to_string(),
                                                    os: Vec::new(),
                                                    arch: Vec::new(),
                                                    requires: Vec::new(),
                                                    interactive: false,
                                                    scope: InstallScope::System,
                                                },
                                            );
                                        }
                                        let target_version = {
                                            let p = d.lsp_target_version.trim();
                                            if p.is_empty() {
                                                None
                                            } else {
                                                Some(p.to_string())
                                            }
                                        };
                                        Some(PluginLspConfig {
                                            command: cmd,
                                            args,
                                            version_args: ex
                                                .map(|l| l.version_args.clone())
                                                .unwrap_or_default(),
                                            languages,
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
                                            trigger_characters: triggers,
                                            root_markers: ex
                                                .map(|l| l.root_markers.clone())
                                                .unwrap_or_default(),
                                            binary_source: d.lsp_binary_source,
                                            target_version,
                                            auto_check_updates: d.lsp_auto_check_updates,
                                            install,
                                            install_hint: ex.and_then(|l| l.install_hint.clone()),
                                        })
                                    };
                                    st.wb.handle_extension_detail_action(
                                        ExtensionDetailAction::SaveLspConfig {
                                            ext_root: ext_root_s.clone(),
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
                                .id("ed_clear_lsp_cfg")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border_strong)
                                .hover(move |s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(pal.accent_red)
                                .child("Clear LSP")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_clear.update(cx, |st, cx| {
                                        if let Some(d) = &mut st.wb.extension_detail {
                                            d.lsp_command.clear();
                                            d.lsp_args.clear();
                                        }
                                        st.wb.handle_extension_detail_action(
                                            ExtensionDetailAction::SaveLspConfig {
                                                ext_root: ext_root_c.clone(),
                                                plugin_id: pid_c.clone(),
                                                lsp: None,
                                            },
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                    }),
            )
            .when_some(rt_status, |el, st| {
                let msg = match st {
                    PluginRuntimeStatus::Running {
                        scope,
                        server_name,
                        semantic_tokens,
                        folding,
                        formatting,
                    } => format!(
                        "Status: Running on {scope} (`{server_name}`) — Semantic Tokens: {}, Folding: {}, Formatting: {}",
                        if *semantic_tokens { "Yes" } else { "No" },
                        if *folding { "Yes" } else { "No" },
                        if *formatting { "Yes" } else { "No" },
                    ),
                    PluginRuntimeStatus::Starting { scope } => {
                        format!("Status: Starting language server on {scope}...")
                    }
                    PluginRuntimeStatus::Failed { scope, error } => {
                        format!("Status: Failed on {scope} — {error}")
                    }
                };
                el.child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(11.5))
                        .text_color(pal.text_secondary)
                        .child(msg),
                )
            })
            .into_any_element(),
    );

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .children(sections)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_install_plan_card(
    model: &Entity<WorkbenchModel>,
    plugin: &InstalledPlugin,
    plan: &ResolvedInstallPlan,
    card_idx: usize,
    is_remote: bool,
    is_installing_lsp: bool,
    pal: GpuiPalette,
    mono: &gpui::SharedString,
) -> AnyElement {
    let badge_col = if plan.available {
        if plan.scope == InstallScope::Sandbox {
            pal.accent_green
        } else {
            pal.accent_cyan
        }
    } else {
        pal.text_muted
    };
    let primary_lbl = if plan.interactive {
        "Run in Terminal"
    } else if plan.scope == InstallScope::Sandbox {
        if is_remote {
            "Install in Remote Sandbox"
        } else {
            "Install in Sandbox"
        }
    } else if is_remote {
        "Install on Remote (System)"
    } else {
        "Install Locally (System)"
    };
    let m1 = model.clone();
    let m2 = model.clone();
    let pid1 = plugin.manifest.id.clone();
    let pn1 = plugin.manifest.name.clone();
    let cmd1 = plan.command.clone();
    let inter1 = plan.interactive;
    let pid2 = plugin.manifest.id.clone();
    let pn2 = plugin.manifest.name.clone();
    let cmd2 = plan.command.clone();

    div()
        .w_full()
        .p(px(10.0))
        .rounded(px(4.0))
        .bg(if plan.recommended {
            pal.bg_elevated
        } else {
            pal.bg_chrome
        })
        .border_1()
        .border_color(if plan.recommended {
            pal.accent_blue
        } else {
            pal.border_subtle
        })
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(pill_badge(&plan.badge, badge_col, pal.bg_editor))
                .when(plan.scope == InstallScope::System, |el| {
                    el.child(pill_badge("System-wide", pal.accent_amber, pal.bg_editor))
                })
                .when(plan.recommended, |el| {
                    el.child(pill_badge("Recommended", pal.accent_green, pal.bg_editor))
                })
                .when(plan.interactive, |el| {
                    el.child(pill_badge("Interactive", pal.accent_amber, pal.bg_editor))
                })
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if plan.available {
                            pal.text_primary
                        } else {
                            pal.text_muted
                        })
                        .child(plan.label.clone()),
                ),
        )
        .child(if let Some(reason) = &plan.reason {
            div()
                .text_size(px(11.0))
                .text_color(pal.text_muted)
                .child(format!("Unavailable: {reason}"))
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(10.5))
                        .text_color(pal.text_secondary)
                        .child(plan.command.clone()),
                )
                .child(if is_installing_lsp {
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.accent_amber)
                        .child("Installing...")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id(("ed_plan_run", card_idx))
                                .px(px(10.0))
                                .py(px(3.5))
                                .rounded(px(3.0))
                                .bg(if plan.recommended {
                                    pal.accent_blue
                                } else {
                                    pal.bg_elevated
                                })
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(if plan.recommended {
                                    pal.text_on_accent
                                } else {
                                    pal.text_primary
                                })
                                .child(primary_lbl)
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m1.update(cx, |st, cx| {
                                        st.wb.handle_extension_detail_action(
                                            ExtensionDetailAction::InstallLspServer {
                                                plugin_id: pid1.clone(),
                                                plugin_name: pn1.clone(),
                                                command: cmd1.clone(),
                                                interactive: inter1,
                                            },
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .when(!plan.interactive && is_remote, |el| {
                            el.child(
                                div()
                                    .id(("ed_plan_term", card_idx))
                                    .px(px(9.0))
                                    .py(px(3.5))
                                    .rounded(px(3.0))
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .text_color(pal.text_secondary)
                                    .child("Run in Terminal")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m2.update(cx, |st, cx| {
                                            st.wb.handle_extension_detail_action(
                                                ExtensionDetailAction::InstallLspServer {
                                                    plugin_id: pid2.clone(),
                                                    plugin_name: pn2.clone(),
                                                    command: cmd2.clone(),
                                                    interactive: true,
                                                },
                                            );
                                            cx.notify();
                                        });
                                    }),
                            )
                        })
                        .into_any_element()
                })
                .into_any_element()
        })
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_metadata_sidebar(
    model: &Entity<WorkbenchModel>,
    detail: &ExtensionDetailState,
    installed: Option<&InstalledPlugin>,
    format_tag: &str,
    version: &str,
    publisher: &str,
    pal: GpuiPalette,
    mono: &gpui::SharedString,
) -> AnyElement {
    let title = |s: &'static str| {
        div()
            .mt(px(10.0))
            .mb(px(4.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::BOLD)
            .text_color(pal.text_secondary)
            .child(s)
    };
    let kv = |k: &'static str, v: String, is_mono: bool| {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(div().text_size(px(10.0)).text_color(pal.text_muted).child(k))
            .child(
                div()
                    .overflow_hidden()
                    .when(is_mono, |el| el.font_family(mono.clone()))
                    .text_size(px(11.5))
                    .text_color(pal.text_primary)
                    .child(v),
            )
    };
    let ext_link = |id: &'static str, label: &'static str, url: String| {
        div()
            .id(id)
            .cursor_pointer()
            .text_size(px(11.5))
            .text_color(pal.accent_blue)
            .hover(|s| s.underline())
            .child(label)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.open_url(&url);
            })
    };

    let mut items: Vec<AnyElement> = vec![
        div()
            .mb(px(4.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::BOLD)
            .text_color(pal.text_secondary)
            .child("INSTALLATION")
            .into_any_element(),
        kv("Identifier", detail.extension_id.clone(), true).into_any_element(),
    ];
    if !version.is_empty() {
        items.push(kv("Version", version.to_string(), true).into_any_element());
    }
    items.push(
        kv(
            "Format",
            if format_tag == "YARE" {
                "Native .yare"
            } else {
                "VS Code .vsix"
            }
            .to_string(),
            false,
        )
        .into_any_element(),
    );

    if let Some(p) = installed {
        let src = match p.source {
            PluginSource::UserDir => "User Plugins",
            PluginSource::AppDir => "App Bundled",
            PluginSource::WorkspaceDir => "Workspace",
        };
        items.push(kv("Source", src.to_string(), false).into_any_element());
        if p.manifest.installed_size_bytes > 0 {
            items.push(
                kv("Size", format_bytes(p.manifest.installed_size_bytes), false)
                    .into_any_element(),
            );
        }
        let m_dir = model.clone();
        let root_dir = p.root_dir.clone();
        items.push(
            div()
                .id("ed_open_ext_dir")
                .mt(px(4.0))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(pal.accent_blue)
                .hover(|s| s.underline())
                .child("Open Extension Folder")
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m_dir.update(cx, |st, cx| {
                        st.wb
                            .handle_extension_detail_action(ExtensionDetailAction::OpenDirectory(
                                root_dir.clone(),
                            ));
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
    }

    if let Some(det) = &detail.openvsx_details {
        items.push(title("MARKETPLACE").into_any_element());
        items.push(kv("Publisher", publisher.to_string(), false).into_any_element());
        if det.download_count > 0 {
            items.push(
                kv("Downloads", format_count(det.download_count), false).into_any_element(),
            );
        }
        if let Some(ts) = &det.timestamp {
            let short_date = ts.split('T').next().unwrap_or(ts).to_string();
            items.push(kv("Updated", short_date, false).into_any_element());
        }
    }

    let categories: Vec<String> = installed
        .map(|p| p.manifest.categories.clone())
        .filter(|c| !c.is_empty())
        .or_else(|| {
            detail
                .openvsx_details
                .as_ref()
                .map(|d| d.categories.clone())
        })
        .unwrap_or_default();
    if !categories.is_empty() {
        items.push(title("CATEGORIES").into_any_element());
        items.push(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(5.0))
                .children(
                    categories
                        .iter()
                        .map(|c| pill_badge(c, pal.text_primary, pal.bg_elevated)),
                )
                .into_any_element(),
        );
    }

    let license = installed
        .and_then(|p| p.manifest.license.clone())
        .or_else(|| detail.openvsx_details.as_ref().and_then(|d| d.license.clone()));
    let repo = installed
        .and_then(|p| p.manifest.repository.clone())
        .or_else(|| {
            detail
                .openvsx_details
                .as_ref()
                .and_then(|d| d.repository.clone())
        });
    let homepage = installed
        .and_then(|p| p.manifest.homepage.clone())
        .or_else(|| {
            detail
                .openvsx_details
                .as_ref()
                .and_then(|d| d.homepage.clone())
        });
    let ovsx_url = detail
        .openvsx_details
        .as_ref()
        .map(|d| d.openvsx_url.clone())
        .or_else(|| {
            detail
                .openvsx_stub
                .as_ref()
                .map(|s| format!("https://open-vsx.org/extension/{}/{}", s.namespace, s.name))
        });

    if license.is_some() || repo.is_some() || homepage.is_some() || ovsx_url.is_some() {
        items.push(title("RESOURCES").into_any_element());
        if let Some(lic) = license {
            items.push(kv("License", lic, false).into_any_element());
        }
        if let Some(u) = repo {
            items.push(ext_link("ed_link_repo", "Repository ↗", u).into_any_element());
        }
        if let Some(u) = homepage {
            items.push(ext_link("ed_link_home", "Homepage ↗", u).into_any_element());
        }
        if let Some(u) = ovsx_url {
            items.push(ext_link("ed_link_ovsx", "OpenVSX Page ↗", u).into_any_element());
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .children(items)
        .into_any_element()
}

fn pill_badge(label: &str, fg: Hsla, bg: Hsla) -> AnyElement {
    div()
        .px(px(6.0))
        .py(px(1.5))
        .rounded(px(3.0))
        .bg(bg)
        .text_size(px(10.0))
        .text_color(fg)
        .child(label.to_string())
        .into_any_element()
}

fn emblem_initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '+')
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return "EX".to_string();
    }
    if words.len() == 1 {
        return words[0].chars().take(3).collect::<String>().to_uppercase();
    }
    let a = words[0].chars().next().unwrap_or('E');
    let b = words[1].chars().next().unwrap_or('X');
    format!("{a}{b}").to_uppercase()
}

fn format_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn build_installable_openvsx(state: &ExtensionDetailState) -> Option<OpenVsxExtension> {
    if let Some(d) = &state.openvsx_details
        && !d.download_url.is_empty()
    {
        return Some(OpenVsxExtension {
            id: d.id.clone(),
            namespace: d.namespace.clone(),
            name: d.name.clone(),
            display_name: d.display_name.clone(),
            version: d.version.clone(),
            description: d.description.clone(),
            download_count: d.download_count,
            verified: d.verified,
            download_url: d.download_url.clone(),
        });
    }
    state
        .openvsx_stub
        .clone()
        .filter(|s| !s.download_url.is_empty())
}
