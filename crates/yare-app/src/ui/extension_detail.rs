use std::path::PathBuf;

use egui::{CornerRadius, Pos2, RichText, ScrollArea, Sense, Stroke, StrokeKind, Vec2};
use yare_plugin::{
    GrammarEngine, InstalledPlugin, LspInstallMethod, OpenVsxExtension, PluginFormat,
    PluginLspConfig, PluginSource, TargetEnvironment,
};

use crate::state::{ExtensionDetailState, ExtensionDetailTab, LspBinaryStatus};
use crate::ui::plugins_panel::PluginRuntimeStatus;
use crate::ui::theme;

pub enum ExtensionDetailAction {
    Close,
    InstallOpenVsx(Box<OpenVsxExtension>),
    ToggleEnabled {
        id: String,
        enabled: bool,
    },
    RemovePlugin {
        id: String,
        manifest_path: PathBuf,
    },
    OpenManifest(PathBuf),
    OpenDirectory(PathBuf),
    ApplyTheme(Option<String>),
    SaveLspConfig {
        ext_root: PathBuf,
        plugin_id: String,
        lsp: Option<Box<PluginLspConfig>>,
    },
    RestartLsp(String),
    ProbeEnvironment,
    CheckLspBinary(String),
    InstallLspServer {
        plugin_id: String,
        plugin_name: String,
        command: String,
        interactive: bool,
    },
}

#[allow(clippy::too_many_arguments)]
pub fn show_extension_detail(
    ui: &mut egui::Ui,
    state: &mut ExtensionDetailState,
    installed: Option<&InstalledPlugin>,
    runtime_status: Option<&PluginRuntimeStatus>,
    active_theme_id: Option<&str>,
    remote_label: Option<&str>,
    target_env: &TargetEnvironment,
    binary_status: Option<&LspBinaryStatus>,
    is_installing: bool,
    is_installing_lsp: bool,
) -> Option<ExtensionDetailAction> {
    let mut action = None;
    let t = theme::current();

    // Resolve unified display metadata from installed `.yare`/`.vsix` + optional OpenVSX metadata
    let display_name = installed
        .map(|p| p.manifest.name.as_str())
        .or_else(|| state.openvsx_details.as_ref().map(|d| d.display_name.as_str()))
        .or_else(|| state.openvsx_stub.as_ref().map(|s| s.display_name.as_str()))
        .unwrap_or(state.extension_id.as_str())
        .to_string();

    let version = installed
        .map(|p| p.manifest.version.as_str())
        .or_else(|| state.openvsx_details.as_ref().map(|d| d.version.as_str()))
        .or_else(|| state.openvsx_stub.as_ref().map(|s| s.version.as_str()))
        .unwrap_or("")
        .to_string();

    let publisher = installed
        .map(|p| p.manifest.author.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| state.openvsx_details.as_ref().map(|d| d.publisher.as_str()))
        .or_else(|| state.openvsx_stub.as_ref().map(|s| s.namespace.as_str()))
        .unwrap_or("Unknown")
        .to_string();

    let description = installed
        .map(|p| p.manifest.description.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| state.openvsx_details.as_ref().map(|d| d.description.as_str()))
        .or_else(|| state.openvsx_stub.as_ref().map(|s| s.description.as_str()))
        .unwrap_or("")
        .to_string();

    let format_tag = match installed.map(|p| p.format) {
        Some(PluginFormat::Yare) => "YARE",
        Some(PluginFormat::Vsix) | None => "VSIX",
    };

    let verified = state
        .openvsx_details
        .as_ref()
        .map(|d| d.verified)
        .or_else(|| state.openvsx_stub.as_ref().map(|s| s.verified))
        .unwrap_or(false);

    // 1. Top breadcrumb / close strip
    egui::Frame::new()
        .fill(t.bg_chrome)
        .inner_margin(egui::Margin::symmetric(14, 5))
        .stroke(Stroke::new(1.0, t.border_subtle))
        .show(ui, |ui| {
            let row_w = ui.available_width().max(100.0);
            ui.allocate_ui_with_layout(
                Vec2::new(row_w, 20.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("✕ Close").size(11.5).color(t.text_secondary))
                                .frame(false),
                        )
                        .on_hover_text("Return to editor")
                        .clicked()
                    {
                        action = Some(ExtensionDetailAction::Close);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("Extension: {display_name}"))
                                .size(12.0)
                                .strong()
                                .color(t.text_primary),
                        );
                        ui.add_space(6.0);
                        pill_badge(
                            ui,
                            format_tag,
                            if format_tag == "YARE" {
                                t.accent_cyan
                            } else {
                                t.accent_blue
                            },
                            t.bg_elevated,
                        );
                    });
                },
            );
        });

    // 2. Scrollable main layout (Hero + Sub-tabs + Two-column Body)
    let avail_w = ui.available_width().max(320.0);
    let show_sidebar = avail_w >= 680.0;
    let sidebar_w = if show_sidebar { 236.0 } else { 0.0 };

    // Hero Header
    egui::Frame::new()
        .fill(t.bg_editor)
        .inner_margin(egui::Margin::symmetric(24, 18))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;

                // Crisp typographic emblem tile (works uniformly for .yare and .vsix)
                draw_extension_emblem(ui, &display_name, format_tag, &t);

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;

                    // Title + Version
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&display_name)
                                .size(22.0)
                                .strong()
                                .color(t.text_bright),
                        );
                        if !version.is_empty() {
                            pill_badge(ui, &format!("v{version}"), t.text_secondary, t.bg_elevated);
                        }
                        if let Some(p) = installed {
                            let src_label = match p.source {
                                PluginSource::UserDir => "Installed",
                                PluginSource::AppDir => "Bundled",
                                PluginSource::WorkspaceDir => "Workspace",
                            };
                            pill_badge(
                                ui,
                                if p.enabled { src_label } else { "Disabled" },
                                if p.enabled { t.accent_green } else { t.text_muted },
                                t.bg_elevated,
                            );
                        }
                    });

                    // Publisher + Marketplace metrics
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        ui.label(RichText::new(&publisher).size(12.5).color(t.accent_cyan));
                        if verified {
                            ui.label(RichText::new("✓ Verified").size(11.5).color(t.accent_green));
                        }
                        if let Some(dl) = state
                            .openvsx_details
                            .as_ref()
                            .map(|d| d.download_count)
                            .or_else(|| state.openvsx_stub.as_ref().map(|s| s.download_count))
                            .filter(|&n| n > 0)
                        {
                            ui.label(
                                RichText::new(format!("↓ {}", format_count(dl)))
                                    .size(12.0)
                                    .color(t.text_secondary),
                            );
                        }
                        if let Some(det) = &state.openvsx_details
                            && let Some(rating) = det.average_rating
                        {
                            ui.label(
                                RichText::new(format!("★ {rating:.1} ({})", det.review_count))
                                    .size(12.0)
                                    .color(t.accent_amber),
                            );
                        }
                        ui.label(
                            RichText::new(&state.extension_id)
                                .monospace()
                                .size(11.5)
                                .color(t.text_muted),
                        );
                    });

                    if !description.is_empty() {
                        ui.label(
                            RichText::new(&description)
                                .size(13.0)
                                .color(t.text_primary),
                        );
                    }

                    ui.add_space(4.0);

                    // Primary Action Buttons Row
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);

                        if let Some(plugin) = installed {
                            let toggle_text = if plugin.enabled { "Disable" } else { "Enable" };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(toggle_text)
                                            .size(12.0)
                                            .color(t.text_primary),
                                    )
                                    .fill(t.bg_elevated)
                                    .stroke(Stroke::new(1.0, t.border_strong)),
                                )
                                .clicked()
                            {
                                action = Some(ExtensionDetailAction::ToggleEnabled {
                                    id: plugin.manifest.id.clone(),
                                    enabled: !plugin.enabled,
                                });
                            }

                            if matches!(plugin.source, PluginSource::UserDir | PluginSource::AppDir)
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Uninstall")
                                                .size(12.0)
                                                .color(t.accent_red),
                                        )
                                        .fill(t.bg_elevated)
                                        .stroke(Stroke::new(1.0, t.border_strong)),
                                    )
                                    .clicked()
                            {
                                action = Some(ExtensionDetailAction::RemovePlugin {
                                    id: plugin.manifest.id.clone(),
                                    manifest_path: plugin.manifest_path.clone(),
                                });
                            }

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Configure LSP / Remote")
                                            .size(12.0)
                                            .color(t.text_on_accent),
                                    )
                                    .fill(t.accent_blue),
                                )
                                .clicked()
                            {
                                state.active_tab = ExtensionDetailTab::LspRemote;
                            }

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Open Manifest")
                                            .size(12.0)
                                            .color(t.text_primary),
                                    )
                                    .fill(t.bg_elevated)
                                    .stroke(Stroke::new(1.0, t.border_strong)),
                                )
                                .clicked()
                            {
                                action = Some(ExtensionDetailAction::OpenManifest(
                                    plugin.manifest_path.clone(),
                                ));
                            }

                            if let Some(ext) = build_installable_openvsx(state)
                                && ui
                                    .add_enabled(
                                        !is_installing,
                                        egui::Button::new(
                                            RichText::new(if is_installing {
                                                "Updating..."
                                            } else {
                                                "Reinstall from OpenVSX"
                                            })
                                            .size(12.0)
                                            .color(t.text_secondary),
                                        )
                                        .fill(t.bg_elevated)
                                        .stroke(Stroke::new(1.0, t.border_strong)),
                                    )
                                    .clicked()
                            {
                                action =
                                    Some(ExtensionDetailAction::InstallOpenVsx(Box::new(ext)));
                            }
                        } else if let Some(ext) = build_installable_openvsx(state)
                            && ui
                                .add_enabled(
                                    !is_installing,
                                    egui::Button::new(
                                        RichText::new(if is_installing {
                                            "Installing .vsix..."
                                        } else {
                                            "Install"
                                        })
                                        .size(12.5)
                                        .color(t.text_on_accent),
                                    )
                                    .fill(t.accent_blue),
                                )
                                .clicked()
                        {
                            action =
                                Some(ExtensionDetailAction::InstallOpenVsx(Box::new(ext)));
                        }
                    });

                    // Contextual JS-entrypoint / Remote-LSP callout banner
                    if let Some(plugin) = installed {
                        if let Some(js_entry) = &plugin.manifest.js_entrypoint
                            && plugin.manifest.lsp.is_none()
                        {
                            ui.add_space(6.0);
                            egui::Frame::new()
                                .fill(t.bg_elevated)
                                .stroke(Stroke::new(1.0, t.accent_amber))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "⚠ This VS Code .vsix defines a Node.js entrypoint (`{js_entry}`). Declarative grammars, themes, and snippets work automatically in yare; to activate LSP (which runs directly on your remote cloud host when connected, with zero local cache), bind the language server executable in the "
                                            ))
                                            .size(12.0)
                                            .color(t.accent_amber),
                                        );
                                        if ui
                                            .link(
                                                RichText::new("LSP & Remote")
                                                    .size(12.0)
                                                    .strong()
                                                    .color(t.accent_blue),
                                            )
                                            .clicked()
                                        {
                                            state.active_tab = ExtensionDetailTab::LspRemote;
                                        }
                                        ui.label(
                                            RichText::new(" tab.")
                                                .size(12.0)
                                                .color(t.accent_amber),
                                        );
                                    });
                                });
                        } else if let Some(lsp) = &plugin.manifest.lsp {
                            ui.add_space(6.0);
                            let (status_text, status_color) = match runtime_status {
                                Some(PluginRuntimeStatus::Running {
                                    scope,
                                    server_name,
                                    ..
                                }) => (
                                    format!("LSP Running ({scope}: {server_name})"),
                                    t.accent_green,
                                ),
                                Some(PluginRuntimeStatus::Starting { scope }) => (
                                    format!("LSP Starting on {scope}..."),
                                    t.accent_amber,
                                ),
                                Some(PluginRuntimeStatus::Failed { scope, error }) => (
                                    format!("LSP Failed on {scope}: {error}"),
                                    t.accent_red,
                                ),
                                None => {
                                    let host_desc = match remote_label {
                                        Some(h) => format!("Remote host `{h}` (zero local cache)"),
                                        None => "Local host (connect remote to run on cloud host)"
                                            .to_string(),
                                    };
                                    (
                                        format!("LSP Bound: `{}` -> {host_desc}", lsp.full_command()),
                                        t.accent_cyan,
                                    )
                                }
                            };
                            egui::Frame::new()
                                .fill(t.bg_elevated)
                                .stroke(Stroke::new(1.0, status_color))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(status_text)
                                                .size(12.0)
                                                .color(status_color),
                                        );
                                        if ui
                                            .small_button("Restart LSP")
                                            .clicked()
                                        {
                                            action = Some(ExtensionDetailAction::RestartLsp(
                                                plugin.manifest.id.clone(),
                                            ));
                                        }
                                        if is_installing_lsp {
                                            ui.label(
                                                RichText::new("Installing LSP...")
                                                    .size(11.5)
                                                    .color(t.accent_amber),
                                            );
                                        } else {
                                            let plans = lsp.resolve_install_plans(target_env);
                                            if let Some(plan) =
                                                plans.iter().find(|p| p.recommended || p.available)
                                            {
                                                let btn_lbl = if remote_label.is_some() {
                                                    format!("Install on Remote ({})", plan.badge)
                                                } else {
                                                    format!("Install Locally ({})", plan.badge)
                                                };
                                                if ui
                                                    .small_button(btn_lbl)
                                                    .on_hover_text(format!(
                                                        "{}\n\nCommand:\n{}",
                                                        plan.label, plan.command
                                                    ))
                                                    .clicked()
                                                {
                                                    action = Some(
                                                        ExtensionDetailAction::InstallLspServer {
                                                            plugin_id: plugin.manifest.id.clone(),
                                                            plugin_name: plugin
                                                                .manifest
                                                                .name
                                                                .clone(),
                                                            command: plan.command.clone(),
                                                            interactive: plan.interactive,
                                                        },
                                                    );
                                                }
                                            }
                                        }
                                    });
                                });
                        }
                    }
                });
            });
        });

    // 3. Sub-tab Strip (Details | Features & Contributions | LSP & Remote)
    egui::Frame::new()
        .fill(t.bg_editor)
        .inner_margin(egui::Margin {
            left: 24,
            right: 24,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                for (tab_kind, label) in [
                    (ExtensionDetailTab::Details, "Details"),
                    (ExtensionDetailTab::Features, "Features & Contributions"),
                    (ExtensionDetailTab::LspRemote, "LSP & Remote"),
                ] {
                    let active = state.active_tab == tab_kind;
                    let resp = ui.add(
                        egui::Button::new(
                            RichText::new(label).size(13.0).color(if active {
                                t.text_bright
                            } else {
                                t.text_secondary
                            }),
                        )
                        .frame(false),
                    );
                    if active {
                        let r = resp.rect;
                        ui.painter().line_segment(
                            [
                                Pos2::new(r.min.x, r.max.y + 3.0),
                                Pos2::new(r.max.x, r.max.y + 3.0),
                            ],
                            Stroke::new(2.0, t.accent_blue),
                        );
                    }
                    if resp.clicked() {
                        state.active_tab = tab_kind;
                    }
                }
            });
            ui.add_space(4.0);
            let sep = ui.available_rect_before_wrap();
            ui.painter().line_segment(
                [Pos2::new(sep.min.x, sep.min.y), Pos2::new(sep.max.x, sep.min.y)],
                Stroke::new(1.0, t.border_subtle),
            );
        });

    // 4. Two-Column Main Body: Left Scrollable Content + Right Metadata Sidebar
    let body_rect = ui.available_rect_before_wrap();
    let left_w = (body_rect.width() - sidebar_w - if show_sidebar { 1.0 } else { 0.0 }).max(240.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        // Left Content Column
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, body_rect.height().max(120.0)),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ScrollArea::vertical()
                    .id_salt(("yare_ext_detail_main", &state.extension_id, state.active_tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(24, 16))
                            .show(ui, |ui| {
                                match state.active_tab {
                                    ExtensionDetailTab::Details => {
                                        show_details_tab(ui, state, installed, &description);
                                    }
                                    ExtensionDetailTab::Features => {
                                        show_features_tab(
                                            ui,
                                            installed,
                                            active_theme_id,
                                            &mut action,
                                        );
                                    }
                                    ExtensionDetailTab::LspRemote => {
                                        show_lsp_remote_tab(
                                            ui,
                                            state,
                                            installed,
                                            runtime_status,
                                            remote_label,
                                            target_env,
                                            binary_status,
                                            is_installing_lsp,
                                            &mut action,
                                        );
                                    }
                                }
                            });
                    });
            },
        );

        // Right Metadata Sidebar
        if show_sidebar {
            let sep_x = ui.cursor().min.x;
            ui.painter().line_segment(
                [
                    Pos2::new(sep_x, body_rect.min.y),
                    Pos2::new(sep_x, body_rect.max.y),
                ],
                Stroke::new(1.0, t.border_subtle),
            );
            ui.add_space(1.0);

            ui.allocate_ui_with_layout(
                Vec2::new(sidebar_w, body_rect.height().max(120.0)),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ScrollArea::vertical()
                        .id_salt(("yare_ext_detail_meta", &state.extension_id))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin::symmetric(16, 16))
                                .show(ui, |ui| {
                                    show_metadata_sidebar(
                                        ui,
                                        state,
                                        installed,
                                        format_tag,
                                        &version,
                                        &publisher,
                                        &mut action,
                                    );
                                });
                        });
                },
            );
        }
    });

    action
}

fn show_details_tab(
    ui: &mut egui::Ui,
    state: &ExtensionDetailState,
    installed: Option<&InstalledPlugin>,
    description: &str,
) {
    let t = theme::current();

    if state.loading_openvsx {
        ui.label(
            RichText::new("Loading README and details from OpenVSX...")
                .size(13.0)
                .color(t.text_secondary),
        );
        ui.add_space(8.0);
    }
    if let Some(err) = &state.openvsx_error {
        ui.label(
            RichText::new(format!("OpenVSX fetch notice: {err}"))
                .size(12.0)
                .color(t.accent_amber),
        );
        ui.add_space(8.0);
    }

    let md_source = state
        .local_readme
        .as_deref()
        .or_else(|| {
            state
                .openvsx_details
                .as_ref()
                .and_then(|d| d.readme_markdown.as_deref())
        });

    if let Some(md) = md_source
        && !md.trim().is_empty()
    {
        render_markdown(ui, md);
    } else {
        if !description.is_empty() {
            ui.label(RichText::new(description).size(13.5).color(t.text_primary));
            ui.add_space(12.0);
        }
        if let Some(p) = installed {
            ui.label(
                RichText::new("This extension does not include a README.md file.")
                    .size(12.5)
                    .color(t.text_muted),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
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
                .size(12.5)
                .color(t.text_secondary),
            );
        }
    }
}

fn show_features_tab(
    ui: &mut egui::Ui,
    installed: Option<&InstalledPlugin>,
    active_theme_id: Option<&str>,
    action: &mut Option<ExtensionDetailAction>,
) {
    let t = theme::current();
    let Some(plugin) = installed else {
        ui.label(
            RichText::new("Install this extension first to inspect its unpacked grammars, themes, snippets, and language configurations.")
                .size(13.0)
                .color(t.text_secondary),
        );
        return;
    };

    let m = &plugin.manifest;

    // Grammars
    section_heading(ui, &format!("Syntax Grammars ({})", m.grammars.len()));
    if m.grammars.is_empty() {
        ui.label(RichText::new("None").size(12.0).color(t.text_muted));
    } else {
        for g in &m.grammars {
            egui::Frame::new()
                .fill(t.bg_elevated)
                .stroke(Stroke::new(1.0, t.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let (badge, col) = match g.engine {
                            GrammarEngine::SweetLine => ("SweetLine", t.accent_green),
                            GrammarEngine::TextMate => ("TextMate", t.accent_amber),
                        };
                        pill_badge(ui, badge, col, t.bg_chrome);
                        ui.label(
                            RichText::new(&g.syntax_key)
                                .monospace()
                                .size(12.0)
                                .color(t.text_bright),
                        );
                        if let Some(lang) = &g.language {
                            ui.label(
                                RichText::new(format!("language: {lang}"))
                                    .size(11.5)
                                    .color(t.text_secondary),
                            );
                        }
                    });
                    ui.label(
                        RichText::new(g.path.display().to_string())
                            .monospace()
                            .size(10.5)
                            .color(t.text_muted),
                    );
                });
            ui.add_space(4.0);
        }
    }

    ui.add_space(12.0);
    // Languages
    section_heading(ui, &format!("Languages ({})", m.languages.len()));
    if m.languages.is_empty() {
        if !m.activation_languages.is_empty() {
            ui.label(
                RichText::new(format!(
                    "No language definitions contributed; activates on languages: {}",
                    m.activation_languages.join(", ")
                ))
                .size(12.0)
                .color(t.text_secondary),
            );
        } else {
            ui.label(RichText::new("None").size(12.0).color(t.text_muted));
        }
    } else {
        for lang in &m.languages {
            let exts: Vec<String> = lang
                .extensions
                .iter()
                .map(|e| format!(".{e}"))
                .chain(lang.filenames.iter().cloned())
                .collect();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&lang.id)
                        .monospace()
                        .strong()
                        .size(12.5)
                        .color(t.text_bright),
                );
                if !exts.is_empty() {
                    ui.label(
                        RichText::new(exts.join("  "))
                            .monospace()
                            .size(11.5)
                            .color(t.text_secondary),
                    );
                }
                if lang.configuration.is_some() {
                    pill_badge(ui, "Brackets & Comments", t.accent_cyan, t.bg_elevated);
                }
            });
            ui.add_space(3.0);
        }
    }

    ui.add_space(12.0);
    // Themes
    section_heading(ui, &format!("Color Themes ({})", m.themes.len()));
    if m.themes.is_empty() {
        ui.label(RichText::new("None").size(12.0).color(t.text_muted));
    } else {
        for th in &m.themes {
            let is_active = active_theme_id == Some(th.id.as_str());
            ui.horizontal(|ui| {
                let kind = if th.ui_theme.eq_ignore_ascii_case("vs")
                    || th.ui_theme.eq_ignore_ascii_case("hc-light")
                {
                    "Light"
                } else {
                    "Dark"
                };
                pill_badge(ui, kind, t.text_secondary, t.bg_elevated);
                ui.label(RichText::new(&th.label).size(12.5).color(t.text_primary));
                if plugin.enabled {
                    let btn_label = if is_active { "✓ Active" } else { "Apply" };
                    let fill = if is_active {
                        t.accent_remote
                    } else {
                        t.accent_blue
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(btn_label).size(11.0).color(t.text_on_accent),
                            )
                            .fill(fill),
                        )
                        .clicked()
                    {
                        *action = Some(ExtensionDetailAction::ApplyTheme(if is_active {
                            None
                        } else {
                            Some(th.id.clone())
                        }));
                    }
                }
            });
            ui.add_space(4.0);
        }
    }

    ui.add_space(12.0);
    // Snippets
    section_heading(ui, &format!("Snippets ({})", m.snippets.len()));
    if m.snippets.is_empty() {
        ui.label(RichText::new("None").size(12.0).color(t.text_muted));
    } else {
        for s in &m.snippets {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&s.language)
                        .monospace()
                        .size(12.0)
                        .color(t.text_bright),
                );
                ui.label(
                    RichText::new(s.path.display().to_string())
                        .monospace()
                        .size(11.0)
                        .color(t.text_muted),
                );
            });
        }
    }

    ui.add_space(12.0);
    // Declarative Code Folding Rules
    section_heading(ui, &format!("Code Folding Rules ({})", m.folding.len()));
    if m.folding.is_empty() {
        ui.label(RichText::new("None").size(12.0).color(t.text_muted));
    } else {
        for rule in &m.folding {
            ui.horizontal_wrapped(|ui| {
                let target = if rule.languages.is_empty() {
                    "all".to_string()
                } else {
                    rule.languages.join(", ")
                };
                pill_badge(ui, &target, t.accent_cyan, t.bg_elevated);
                ui.label(
                    RichText::new(rule.summary_label())
                        .monospace()
                        .size(11.5)
                        .color(t.text_primary),
                );
            });
            ui.add_space(3.0);
        }
    }

    ui.add_space(12.0);
    // Quick Run Tasks
    section_heading(ui, &format!("Quick Run Tasks ({})", m.tasks.len()));
    if m.tasks.is_empty() {
        ui.label(RichText::new("None").size(12.0).color(t.text_muted));
    } else {
        for task in &m.tasks {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&task.name)
                        .strong()
                        .size(12.0)
                        .color(t.text_bright),
                );
                ui.label(
                    RichText::new(&task.command)
                        .monospace()
                        .size(11.5)
                        .color(t.accent_cyan),
                );
            });
            ui.add_space(3.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_lsp_remote_tab(
    ui: &mut egui::Ui,
    state: &mut ExtensionDetailState,
    installed: Option<&InstalledPlugin>,
    runtime_status: Option<&PluginRuntimeStatus>,
    remote_label: Option<&str>,
    target_env: &TargetEnvironment,
    binary_status: Option<&LspBinaryStatus>,
    is_installing_lsp: bool,
    action: &mut Option<ExtensionDetailAction>,
) {
    let t = theme::current();

    // Clear architecture explanation + probed target environment summary
    egui::Frame::new()
        .fill(t.bg_elevated)
        .stroke(Stroke::new(1.0, t.border_strong))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Target Execution Environment & Remote-First LSP")
                    .size(13.0)
                    .strong()
                    .color(t.text_bright),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "• Extension packages (.yare / .vsix) stay on your client for themes, syntax highlighting, folding, and snippets.\n\
                     • When connected remotely, yare probes the remote OS/arch/toolchains and installs/runs the LSP directly on the remote host (zero local disk cache).\n\
                     • Prebuilt binaries downloaded by yare are placed in the target host's managed bin directory and automatically added to LSP PATH.",
                )
                .size(12.0)
                .color(t.text_secondary),
            );
            ui.add_space(6.0);
            let target_line = match remote_label {
                Some(host) => format!("Target: Remote `{host}` · {}", target_env.summary_label()),
                None => format!("Target: Local Machine · {}", target_env.summary_label()),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(target_line)
                        .size(12.0)
                        .strong()
                        .color(if remote_label.is_some() {
                            t.accent_green
                        } else {
                            t.accent_cyan
                        }),
                );
                if ui.small_button("Re-probe Env").clicked() {
                    *action = Some(ExtensionDetailAction::ProbeEnvironment);
                }
                if let Some(plugin) = installed
                    && plugin.manifest.lsp.is_some()
                    && ui.small_button("Check Binary").clicked()
                {
                    *action = Some(ExtensionDetailAction::CheckLspBinary(
                        plugin.manifest.id.clone(),
                    ));
                }
            });
            if let Some(bin_st) = binary_status {
                ui.add_space(4.0);
                let (msg, color) = match bin_st {
                    LspBinaryStatus::Checking => {
                        ("Binary check: probing target PATH...".to_string(), t.accent_amber)
                    }
                    LspBinaryStatus::Found(path) => {
                        (format!("Binary check: ✓ Found `{path}`"), t.accent_green)
                    }
                    LspBinaryStatus::Missing => (
                        "Binary check: ✕ Not found on target host — use an install method below."
                            .to_string(),
                        t.accent_red,
                    ),
                };
                ui.label(RichText::new(msg).monospace().size(11.5).color(color));
            }
        });

    ui.add_space(14.0);

    let Some(plugin) = installed else {
        ui.label(
            RichText::new("Install this extension first to bind a language server (`yare-lsp.toml`).")
                .size(12.5)
                .color(t.text_secondary),
        );
        return;
    };

    // Environment-aware multi-strategy installer section
    if let Some(lsp) = &plugin.manifest.lsp
        && !lsp.install.is_empty()
    {
        section_heading(ui, &format!("Install Language Server ({})", lsp.install.len()));
        if let Some(hint) = lsp.install_hint.as_deref().filter(|s| !s.trim().is_empty()) {
            ui.label(RichText::new(hint).size(11.5).color(t.text_secondary));
            ui.add_space(4.0);
        }
        let plans = lsp.resolve_install_plans(target_env);
        for plan in plans {
            egui::Frame::new()
                .fill(if plan.recommended {
                    t.bg_elevated
                } else {
                    t.bg_chrome
                })
                .stroke(Stroke::new(
                    1.0,
                    if plan.recommended {
                        t.accent_blue
                    } else {
                        t.border_subtle
                    },
                ))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        pill_badge(
                            ui,
                            &plan.badge,
                            if plan.available {
                                t.accent_cyan
                            } else {
                                t.text_muted
                            },
                            t.bg_editor,
                        );
                        if plan.recommended {
                            pill_badge(ui, "Recommended", t.accent_green, t.bg_editor);
                        }
                        if plan.interactive {
                            pill_badge(ui, "Interactive", t.accent_amber, t.bg_editor);
                        }
                        ui.label(
                            RichText::new(&plan.label)
                                .size(12.0)
                                .strong()
                                .color(if plan.available {
                                    t.text_primary
                                } else {
                                    t.text_muted
                                }),
                        );
                    });

                    if let Some(reason) = &plan.reason {
                        ui.label(
                            RichText::new(format!("Unavailable: {reason}"))
                                .size(11.0)
                                .color(t.text_muted),
                        );
                    } else {
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(&plan.command)
                                .monospace()
                                .size(10.5)
                                .color(t.text_secondary),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if is_installing_lsp {
                                ui.label(
                                    RichText::new("Installing...")
                                        .size(11.5)
                                        .color(t.accent_amber),
                                );
                            } else {
                                let primary_lbl = if plan.interactive {
                                    "Run in Terminal"
                                } else if remote_label.is_some() {
                                    "Install on Remote"
                                } else {
                                    "Install Locally"
                                };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(primary_lbl).size(11.5).color(
                                                if plan.recommended {
                                                    t.text_on_accent
                                                } else {
                                                    t.text_primary
                                                },
                                            ),
                                        )
                                        .fill(if plan.recommended {
                                            t.accent_blue
                                        } else {
                                            t.bg_elevated
                                        }),
                                    )
                                    .clicked()
                                {
                                    *action = Some(ExtensionDetailAction::InstallLspServer {
                                        plugin_id: plugin.manifest.id.clone(),
                                        plugin_name: plugin.manifest.name.clone(),
                                        command: plan.command.clone(),
                                        interactive: plan.interactive,
                                    });
                                }
                                if !plan.interactive
                                    && remote_label.is_some()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Run in Terminal")
                                                    .size(11.0)
                                                    .color(t.text_secondary),
                                            )
                                            .fill(t.bg_elevated),
                                        )
                                        .clicked()
                                {
                                    *action = Some(ExtensionDetailAction::InstallLspServer {
                                        plugin_id: plugin.manifest.id.clone(),
                                        plugin_name: plugin.manifest.name.clone(),
                                        command: plan.command.clone(),
                                        interactive: true,
                                    });
                                }
                            }
                        });
                    }
                });
            ui.add_space(5.0);
        }
        ui.add_space(10.0);
    }

    section_heading(ui, "Language Server Binding (saved to yare-lsp.toml)");
    ui.label(
        RichText::new(
            "Works identically for both VS Code .vsix and native .yare extensions. Leave Command empty to disable LSP for this extension.",
        )
        .size(11.5)
        .color(t.text_muted),
    );
    ui.add_space(8.0);

    egui::Grid::new(("yare_ext_lsp_grid", &plugin.manifest.id))
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Server Command:").color(t.text_primary));
            ui.add(
                egui::TextEdit::singleline(&mut state.lsp_command)
                    .desired_width(340.0)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("e.g. rust-analyzer / clangd / gopls / basedpyright-langserver"),
            );
            ui.end_row();

            ui.label(RichText::new("Arguments:").color(t.text_primary));
            ui.add(
                egui::TextEdit::singleline(&mut state.lsp_args)
                    .desired_width(340.0)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("e.g. --stdio"),
            );
            ui.end_row();

            ui.label(RichText::new("Language IDs:").color(t.text_primary));
            ui.add(
                egui::TextEdit::singleline(&mut state.lsp_languages)
                    .desired_width(340.0)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("e.g. rust  (comma-separated; matches installed grammar languages)"),
            );
            ui.end_row();

            ui.label(RichText::new("Trigger Chars:").color(t.text_primary));
            ui.add(
                egui::TextEdit::singleline(&mut state.lsp_triggers)
                    .desired_width(340.0)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("e.g. . : >"),
            );
            ui.end_row();

            ui.label(RichText::new("Custom Install Cmd:").color(t.text_primary));
            ui.add(
                egui::TextEdit::singleline(&mut state.lsp_install_cmd)
                    .desired_width(340.0)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("Optional custom command override (in addition to [[lsp.install]])"),
            );
            ui.end_row();
        });

    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Save & Activate LSP")
                        .size(12.0)
                        .color(t.text_on_accent),
                )
                .fill(t.accent_blue),
            )
            .clicked()
        {
            let cmd = state.lsp_command.trim().to_string();
            let lsp_cfg = if cmd.is_empty() {
                None
            } else {
                let args = state
                    .lsp_args
                    .split_whitespace()
                    .map(String::from)
                    .collect();
                let languages = state
                    .lsp_languages
                    .split([',', ' ', ';'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
                let triggers = state
                    .lsp_triggers
                    .split_whitespace()
                    .map(String::from)
                    .collect();
                let existing = plugin.manifest.lsp.as_ref();
                let mut install = existing.map(|l| l.install.clone()).unwrap_or_default();
                install.retain(|m| !matches!(m, LspInstallMethod::Command { label, .. } if label.as_deref() == Some("Custom override")));
                let custom_cmd = state.lsp_install_cmd.trim();
                if !custom_cmd.is_empty() {
                    install.insert(
                        0,
                        LspInstallMethod::Command {
                            label: Some("Custom override".to_string()),
                            command: custom_cmd.to_string(),
                            os: Vec::new(),
                            arch: Vec::new(),
                            requires: Vec::new(),
                            interactive: false,
                        },
                    );
                }
                Some(PluginLspConfig {
                    command: cmd,
                    args,
                    languages,
                    fallback_commands: existing
                        .map(|l| l.fallback_commands.clone())
                        .unwrap_or_default(),
                    env: existing.map(|l| l.env.clone()).unwrap_or_default(),
                    extra_paths: existing.map(|l| l.extra_paths.clone()).unwrap_or_default(),
                    platform: existing.map(|l| l.platform.clone()).unwrap_or_default(),
                    initialization_options: existing.and_then(|l| l.initialization_options.clone()),
                    settings: existing.and_then(|l| l.settings.clone()),
                    trigger_characters: triggers,
                    root_markers: existing.map(|l| l.root_markers.clone()).unwrap_or_default(),
                    install,
                    install_hint: existing.and_then(|l| l.install_hint.clone()),
                })
            };
            *action = Some(ExtensionDetailAction::SaveLspConfig {
                ext_root: plugin.root_dir.clone(),
                plugin_id: plugin.manifest.id.clone(),
                lsp: lsp_cfg.map(Box::new),
            });
        }

        if plugin.manifest.lsp.is_some()
            && ui
                .add(
                    egui::Button::new(RichText::new("Clear LSP").size(12.0).color(t.accent_red))
                        .fill(t.bg_elevated)
                        .stroke(Stroke::new(1.0, t.border_strong)),
                )
                .clicked()
        {
            state.lsp_command.clear();
            state.lsp_args.clear();
            *action = Some(ExtensionDetailAction::SaveLspConfig {
                ext_root: plugin.root_dir.clone(),
                plugin_id: plugin.manifest.id.clone(),
                lsp: None,
            });
        }
    });

    if let Some(status) = runtime_status {
        ui.add_space(10.0);
        let detail_msg = match status {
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
        ui.label(
            RichText::new(detail_msg)
                .size(12.0)
                .color(t.text_secondary),
        );
    }
}

fn show_metadata_sidebar(
    ui: &mut egui::Ui,
    state: &ExtensionDetailState,
    installed: Option<&InstalledPlugin>,
    format_tag: &str,
    version: &str,
    publisher: &str,
    action: &mut Option<ExtensionDetailAction>,
) {
    let t = theme::current();

    meta_section_title(ui, "Installation");
    meta_kv(ui, "Identifier", &state.extension_id, true);
    if !version.is_empty() {
        meta_kv(ui, "Version", version, true);
    }
    meta_kv(
        ui,
        "Format",
        if format_tag == "YARE" {
            "Native .yare"
        } else {
            "VS Code .vsix"
        },
        false,
    );
    if let Some(p) = installed {
        let src = match p.source {
            PluginSource::UserDir => "User Plugins",
            PluginSource::AppDir => "App Bundled",
            PluginSource::WorkspaceDir => "Workspace",
        };
        meta_kv(ui, "Source", src, false);
        if p.manifest.installed_size_bytes > 0 {
            meta_kv(
                ui,
                "Size",
                &format_bytes(p.manifest.installed_size_bytes),
                false,
            );
        }
        if ui
            .link(
                RichText::new("Open Extension Folder")
                    .size(11.5)
                    .color(t.accent_blue),
            )
            .on_hover_text(p.root_dir.display().to_string())
            .clicked()
        {
            *action = Some(ExtensionDetailAction::OpenDirectory(p.root_dir.clone()));
        }
    }

    if let Some(det) = &state.openvsx_details {
        ui.add_space(14.0);
        meta_section_title(ui, "Marketplace");
        meta_kv(ui, "Publisher", publisher, false);
        if det.download_count > 0 {
            meta_kv(ui, "Downloads", &format_count(det.download_count), false);
        }
        if let Some(ts) = &det.timestamp {
            let short_date = ts.split('T').next().unwrap_or(ts);
            meta_kv(ui, "Updated", short_date, false);
        }
    }

    let categories: Vec<String> = installed
        .map(|p| p.manifest.categories.clone())
        .filter(|c| !c.is_empty())
        .or_else(|| state.openvsx_details.as_ref().map(|d| d.categories.clone()))
        .unwrap_or_default();
    if !categories.is_empty() {
        ui.add_space(14.0);
        meta_section_title(ui, "Categories");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            for cat in &categories {
                pill_badge(ui, cat, t.text_primary, t.bg_elevated);
            }
        });
    }

    let license = installed
        .and_then(|p| p.manifest.license.clone())
        .or_else(|| state.openvsx_details.as_ref().and_then(|d| d.license.clone()));
    let repo = installed
        .and_then(|p| p.manifest.repository.clone())
        .or_else(|| {
            state
                .openvsx_details
                .as_ref()
                .and_then(|d| d.repository.clone())
        });
    let homepage = installed
        .and_then(|p| p.manifest.homepage.clone())
        .or_else(|| {
            state
                .openvsx_details
                .as_ref()
                .and_then(|d| d.homepage.clone())
        });
    let ovsx_url = state
        .openvsx_details
        .as_ref()
        .map(|d| d.openvsx_url.clone())
        .or_else(|| {
            state
                .openvsx_stub
                .as_ref()
                .map(|s| format!("https://open-vsx.org/extension/{}/{}", s.namespace, s.name))
        });

    if license.is_some() || repo.is_some() || homepage.is_some() || ovsx_url.is_some() {
        ui.add_space(14.0);
        meta_section_title(ui, "Resources");
        if let Some(lic) = &license {
            meta_kv(ui, "License", lic, false);
        }
        if let Some(url) = &repo {
            ui.hyperlink_to(
                RichText::new("Repository").size(12.0).color(t.accent_blue),
                url,
            );
        }
        if let Some(url) = &homepage {
            ui.hyperlink_to(
                RichText::new("Homepage").size(12.0).color(t.accent_blue),
                url,
            );
        }
        if let Some(url) = &ovsx_url {
            ui.hyperlink_to(
                RichText::new("OpenVSX Page")
                    .size(12.0)
                    .color(t.accent_blue),
                url,
            );
        }
    }
}

/// Lightweight native Markdown renderer for extension README.md files (both `.vsix` & `.yare`).
pub fn render_markdown(ui: &mut egui::Ui, markdown: &str) {
    let t = theme::current();
    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut code_buf = String::new();

    for raw_line in markdown.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();

        if let Some(rest) = trimmed.strip_prefix("```") {
            if in_code_block {
                render_code_block(ui, &code_lang, &code_buf);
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
            ui.add_space(6.0);
            continue;
        }

        // Skip pure HTML comment / badge / alignment wrapper lines common in GitHub READMEs
        if (trimmed.starts_with("<!--") && trimmed.ends_with("-->"))
            || (trimmed.starts_with('<') && trimmed.ends_with('>') && !trimmed.contains(' '))
        {
            continue;
        }

        // Horizontal rule
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            ui.add_space(4.0);
            let r = ui.available_rect_before_wrap();
            ui.painter().line_segment(
                [Pos2::new(r.min.x, r.min.y), Pos2::new(r.max.x, r.min.y)],
                Stroke::new(1.0, t.border_subtle),
            );
            ui.add_space(6.0);
            continue;
        }

        // Headings H1..H4
        if let Some(h) = trimmed.strip_prefix("#### ") {
            ui.add_space(6.0);
            ui.label(RichText::new(strip_md_inline(h)).size(14.0).strong().color(t.text_bright));
            ui.add_space(2.0);
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            ui.add_space(8.0);
            ui.label(RichText::new(strip_md_inline(h)).size(15.5).strong().color(t.text_bright));
            ui.add_space(3.0);
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("## ") {
            ui.add_space(12.0);
            ui.label(RichText::new(strip_md_inline(h)).size(17.5).strong().color(t.text_bright));
            let r = ui.available_rect_before_wrap();
            ui.painter().line_segment(
                [Pos2::new(r.min.x, r.min.y), Pos2::new(r.max.x, r.min.y)],
                Stroke::new(1.0, t.border_subtle),
            );
            ui.add_space(5.0);
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("# ") {
            ui.add_space(4.0);
            ui.label(RichText::new(strip_md_inline(h)).size(21.0).strong().color(t.text_bright));
            let r = ui.available_rect_before_wrap();
            ui.painter().line_segment(
                [Pos2::new(r.min.x, r.min.y), Pos2::new(r.max.x, r.min.y)],
                Stroke::new(1.0, t.border_subtle),
            );
            ui.add_space(6.0);
            continue;
        }

        // Blockquote
        if let Some(q) = trimmed.strip_prefix('>') {
            let clean = q.trim();
            egui::Frame::new()
                .fill(t.bg_elevated)
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 10,
                    top: 5,
                    bottom: 5,
                })
                .show(ui, |ui| {
                    let r = ui.max_rect();
                    ui.painter().line_segment(
                        [Pos2::new(r.min.x, r.min.y), Pos2::new(r.min.x, r.max.y)],
                        Stroke::new(3.0, t.accent_blue),
                    );
                    render_inline_markdown(ui, clean, t.text_secondary);
                });
            ui.add_space(3.0);
            continue;
        }

        // Bullet list items
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new("•").size(13.0).color(t.accent_blue));
                render_inline_markdown(ui, item, t.text_primary);
            });
            continue;
        }

        // Ordered list items (`1. foo`)
        if let Some((num, rest)) = split_ordered_list(trimmed) {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("{num}."))
                        .size(12.5)
                        .color(t.text_secondary),
                );
                render_inline_markdown(ui, rest, t.text_primary);
            });
            continue;
        }

        // Normal paragraph line
        let cleaned = strip_html_tags(trimmed);
        if !cleaned.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                render_inline_markdown(ui, &cleaned, t.text_primary);
            });
        }
    }

    if in_code_block && !code_buf.is_empty() {
        render_code_block(ui, &code_lang, &code_buf);
    }
}

fn render_code_block(ui: &mut egui::Ui, lang: &str, code: &str) {
    let t = theme::current();
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(t.bg_elevated)
        .stroke(Stroke::new(1.0, t.border_strong))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            if !lang.is_empty() {
                ui.label(RichText::new(lang).monospace().size(10.5).color(t.text_muted));
                ui.add_space(2.0);
            }
            ScrollArea::horizontal()
                .id_salt(("md_code", lang, code.len()))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(code)
                            .monospace()
                            .size(12.0)
                            .color(t.text_primary),
                    );
                });
        });
    ui.add_space(6.0);
}

fn render_inline_markdown(ui: &mut egui::Ui, text: &str, base_color: egui::Color32) {
    let t = theme::current();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut plain_start = 0usize;

    let flush_plain = |ui: &mut egui::Ui, s: &str| {
        if !s.is_empty() {
            ui.label(RichText::new(s).size(13.0).color(base_color));
        }
    };

    while i < bytes.len() {
        // Skip markdown image syntax `![alt](url)` cleanly
        if bytes[i] == b'!'
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'['
            && let Some(close_br) = text[i + 2..].find("](")
        {
            let url_start = i + 2 + close_br + 2;
            if let Some(close_paren) = text[url_start..].find(')') {
                flush_plain(ui, &text[plain_start..i]);
                i = url_start + close_paren + 1;
                plain_start = i;
                continue;
            }
        }

        // Inline link `[label](url)`
        if bytes[i] == b'['
            && let Some(close_br) = text[i + 1..].find("](")
        {
            let label = &text[i + 1..i + 1 + close_br];
            let url_start = i + 1 + close_br + 2;
            if let Some(close_paren) = text[url_start..].find(')') {
                let url = &text[url_start..url_start + close_paren];
                flush_plain(ui, &text[plain_start..i]);
                if url.starts_with("http://") || url.starts_with("https://") {
                    ui.hyperlink_to(
                        RichText::new(label).size(13.0).color(t.accent_blue),
                        url,
                    );
                } else {
                    ui.label(RichText::new(label).size(13.0).color(t.accent_cyan));
                }
                i = url_start + close_paren + 1;
                plain_start = i;
                continue;
            }
        }

        // Inline code `` `code` ``
        if bytes[i] == b'`'
            && let Some(end_rel) = text[i + 1..].find('`')
        {
            flush_plain(ui, &text[plain_start..i]);
            let code = &text[i + 1..i + 1 + end_rel];
            ui.label(
                RichText::new(format!(" {code} "))
                    .monospace()
                    .size(12.0)
                    .color(t.accent_amber)
                    .background_color(t.bg_elevated),
            );
            i = i + 1 + end_rel + 1;
            plain_start = i;
            continue;
        }

        // Bold `**text**`
        if text[i..].starts_with("**")
            && let Some(end_rel) = text[i + 2..].find("**")
        {
            flush_plain(ui, &text[plain_start..i]);
            let bold = &text[i + 2..i + 2 + end_rel];
            ui.label(
                RichText::new(bold)
                    .size(13.0)
                    .strong()
                    .color(t.text_bright),
            );
            i = i + 2 + end_rel + 2;
            plain_start = i;
            continue;
        }

        // Advance one UTF-8 char
        let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }

    flush_plain(ui, &text[plain_start..]);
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

fn strip_md_inline(s: &str) -> String {
    strip_html_tags(s)
        .replace("**", "")
        .replace('`', "")
        .trim()
        .to_string()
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

fn draw_extension_emblem(ui: &mut egui::Ui, name: &str, format_tag: &str, t: &theme::UiTheme) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(68.0), Sense::hover());
    let accent = if format_tag == "YARE" {
        t.accent_cyan
    } else {
        t.accent_blue
    };
    ui.painter().rect_filled(rect, 8.0, t.bg_elevated);
    ui.painter()
        .rect_stroke(rect, 8.0, Stroke::new(1.5, accent), StrokeKind::Inside);

    let initials = emblem_initials(name);
    ui.painter().text(
        Pos2::new(rect.center().x, rect.center().y - 5.0),
        egui::Align2::CENTER_CENTER,
        initials,
        egui::FontId::proportional(22.0),
        t.text_bright,
    );
    ui.painter().text(
        Pos2::new(rect.center().x, rect.max.y - 12.0),
        egui::Align2::CENTER_CENTER,
        format_tag,
        egui::FontId::monospace(9.5),
        accent,
    );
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
        return words[0]
            .chars()
            .take(3)
            .collect::<String>()
            .to_uppercase();
    }
    let a = words[0].chars().next().unwrap_or('E');
    let b = words[1].chars().next().unwrap_or('X');
    format!("{a}{b}").to_uppercase()
}

fn section_heading(ui: &mut egui::Ui, title: &str) {
    let t = theme::current();
    ui.label(RichText::new(title).size(14.5).strong().color(t.text_bright));
    ui.add_space(4.0);
}

fn meta_section_title(ui: &mut egui::Ui, title: &str) {
    let t = theme::current();
    ui.label(RichText::new(title).size(12.5).strong().color(t.text_bright));
    ui.add_space(6.0);
}

fn meta_kv(ui: &mut egui::Ui, key: &str, value: &str, mono: bool) {
    let t = theme::current();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{key}:")).size(11.5).color(t.text_muted));
        let mut rt = RichText::new(value).size(11.5).color(t.text_primary);
        if mono {
            rt = rt.monospace();
        }
        ui.label(rt);
    });
    ui.add_space(3.0);
}

fn pill_badge(ui: &mut egui::Ui, text: &str, fg: egui::Color32, bg: egui::Color32) {
    let t = theme::current();
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, t.border_strong))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(fg));
        });
}

fn build_installable_openvsx(state: &ExtensionDetailState) -> Option<OpenVsxExtension> {
    if let Some(det) = &state.openvsx_details
        && !det.download_url.is_empty()
    {
        return Some(OpenVsxExtension {
            id: det.id.clone(),
            namespace: det.namespace.clone(),
            name: det.name.clone(),
            display_name: det.display_name.clone(),
            version: det.version.clone(),
            description: det.description.clone(),
            download_count: det.download_count,
            verified: det.verified,
            download_url: det.download_url.clone(),
        });
    }
    state.openvsx_stub.clone()
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn format_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}
