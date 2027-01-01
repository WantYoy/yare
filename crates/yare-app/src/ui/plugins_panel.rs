use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{CornerRadius, Pos2, RichText, ScrollArea, Stroke, Vec2};
use yare_plugin::{
    PluginLanguage, PluginLspConfig, PluginManifest, PluginRegistry, PluginSource,
    official_catalog,
};

use crate::state::PluginFormState;
use crate::ui::theme;

#[derive(Debug, Clone)]
pub enum PluginRuntimeStatus {
    Running {
        scope: &'static str,
        semantic_tokens: bool,
        folding: bool,
        formatting: bool,
    },
    Starting {
        scope: &'static str,
    },
    Failed {
        scope: &'static str,
        error: String,
    },
}

pub enum PluginsPanelAction {
    Reload,
    ToggleEnabled { id: String, enabled: bool },
    RemovePlugin { id: String, manifest_path: PathBuf },
    CreatePlugin(Box<PluginManifest>),
    InstallCatalogPlugin(Box<PluginManifest>),
    EditManifest(PathBuf),
    RestartLsp(String),
    RunInstallServer { plugin_name: String, command: String },
    OpenPluginsFolder,
}

#[allow(clippy::too_many_arguments)]
pub fn show_plugins_panel(
    ui: &mut egui::Ui,
    registry: &PluginRegistry,
    runtime_status: &HashMap<String, PluginRuntimeStatus>,
    plugins_dir: Option<&Path>,
    remote_connected: bool,
    form: &mut PluginFormState,
) -> Option<PluginsPanelAction> {
    let mut action = None;

    // Header row strictly bounded within available sidebar width
    let header_w = ui.available_width().max(60.0);
    ui.allocate_ui_with_layout(
        Vec2::new(header_w, 20.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add(
                    egui::Button::new(RichText::new("↻").size(13.0).color(theme::TEXT_SECONDARY))
                        .frame(false),
                )
                .on_hover_text("Reload plugins from disk")
                .clicked()
            {
                action = Some(PluginsPanelAction::Reload);
            }
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if form.open { "−" } else { "+" })
                            .size(14.0)
                            .color(theme::ACCENT_BLUE),
                    )
                    .frame(false),
                )
                .on_hover_text("Add custom plugin manifest (plugin.toml)")
                .clicked()
            {
                form.open = !form.open;
                form.error = None;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new("EXTENSIONS")
                            .size(11.0)
                            .strong()
                            .color(theme::TEXT_SECONDARY),
                    )
                    .truncate(),
                );
            });
        },
    );

    // Compact folder shortcut
    if let Some(dir) = plugins_dir {
        let dir_w = ui.available_width().max(60.0);
        let dir_str = dir.to_string_lossy();
        let short = if dir_str.len() > 28 {
            format!("…{}", &dir_str[dir_str.len().saturating_sub(26)..])
        } else {
            dir_str.into_owned()
        };
        if ui
            .add_sized(
                Vec2::new(dir_w, 16.0),
                egui::Button::new(RichText::new(short).size(10.0).color(theme::TEXT_MUTED))
                    .truncate()
                    .frame(false),
            )
            .on_hover_text(format!(
                "Plugins directory: {}\nClick to open folder",
                dir.display()
            ))
            .clicked()
        {
            action = Some(PluginsPanelAction::OpenPluginsFolder);
        }
    }

    // Search filter bar (fixed width + clip_text so sidebar never drifts)
    ui.add_space(2.0);
    let search_w = ui.available_width().max(60.0);
    ui.add_sized(
        Vec2::new(search_w, 22.0),
        egui::TextEdit::singleline(&mut form.search)
            .hint_text("Search extensions (rust, go, py, md)...")
            .clip_text(true),
    );

    ui.add_space(4.0);
    let sep = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [Pos2::new(sep.min.x, sep.min.y), Pos2::new(sep.max.x, sep.min.y)],
        Stroke::new(1.0, theme::BORDER_SUBTLE),
    );
    ui.add_space(4.0);

    // Inline "+ Add Custom Plugin" form
    if form.open {
        show_custom_plugin_form(ui, form, &mut action);
        ui.add_space(6.0);
    }

    let query = form.search.trim().to_ascii_lowercase();

    ScrollArea::vertical()
        .id_salt("yare_plugins_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = ui.available_width().max(60.0);
            ui.set_max_width(content_w);

            if !registry.load_errors().is_empty() {
                for err in registry.load_errors() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Manifest error: {err}"))
                                .size(10.5)
                                .color(theme::ACCENT_AMBER),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(4.0);
            }

            // 1. INSTALLED PLUGINS
            let installed_matching: Vec<_> = registry
                .plugins()
                .iter()
                .filter(|p| matches_plugin_query(&p.manifest, &query))
                .collect();

            ui.label(
                RichText::new(format!("INSTALLED ({})", installed_matching.len()))
                    .size(10.5)
                    .strong()
                    .color(theme::TEXT_SECONDARY),
            );
            ui.add_space(4.0);

            if installed_matching.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(if registry.plugins().is_empty() {
                            "No plugins installed yet. Pick any language below for 1-click setup."
                        } else {
                            "No installed plugins match your search."
                        })
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
            } else {
                for plugin in installed_matching {
                    show_installed_plugin_card(
                        ui,
                        plugin,
                        runtime_status.get(&plugin.manifest.id),
                        remote_connected,
                        &mut action,
                    );
                    ui.add_space(5.0);
                }
            }

            // 2. OFFICIAL CATALOG (opt-in 1-click install; zero auto-probing!)
            let catalog_uninstalled: Vec<PluginManifest> = official_catalog()
                .into_iter()
                .filter(|m| {
                    registry.get_plugin(&m.id).is_none() && matches_plugin_query(m, &query)
                })
                .collect();

            if !catalog_uninstalled.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("CATALOG ({})", catalog_uninstalled.len()))
                        .size(10.5)
                        .strong()
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(4.0);

                for manifest in catalog_uninstalled {
                    show_catalog_plugin_card(ui, &manifest, &mut action);
                    ui.add_space(5.0);
                }
            }
        });

    action
}

fn show_custom_plugin_form(
    ui: &mut egui::Ui,
    form: &mut PluginFormState,
    action: &mut Option<PluginsPanelAction>,
) {
    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .corner_radius(CornerRadius::same(4))
        .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Custom LSP Plugin (plugin.toml)")
                    .size(11.5)
                    .strong()
                    .color(theme::TEXT_BRIGHT),
            );
            ui.add_space(4.0);

            let field_w = ui.available_width().max(40.0);
            ui.label(RichText::new("Plugin ID").size(10.5).color(theme::TEXT_MUTED));
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.id)
                    .hint_text("rust-analyzer")
                    .clip_text(true),
            );

            ui.label(RichText::new("Display Name").size(10.5).color(theme::TEXT_MUTED));
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.name)
                    .hint_text("Rust Analyzer")
                    .clip_text(true),
            );

            ui.label(
                RichText::new("Language ID (LSP languageId)")
                    .size(10.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.language_id)
                    .hint_text("rust")
                    .clip_text(true),
            );

            ui.label(
                RichText::new("File Extensions (comma separated)")
                    .size(10.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.extensions)
                    .hint_text("rs")
                    .clip_text(true),
            );

            ui.label(
                RichText::new("LSP Command")
                    .size(10.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.command)
                    .hint_text("rust-analyzer")
                    .clip_text(true),
            );

            ui.label(
                RichText::new("Arguments (optional, space separated)")
                    .size(10.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.args)
                    .hint_text("--stdio")
                    .clip_text(true),
            );

            if let Some(err) = &form.error {
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(RichText::new(err).size(11.0).color(theme::ACCENT_RED))
                        .wrap(),
                );
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Save & Install")
                                .size(11.5)
                                .color(theme::TEXT_BRIGHT),
                        )
                        .fill(theme::ACCENT_BLUE),
                    )
                    .clicked()
                {
                    let id = form.id.trim().to_string();
                    let name = if form.name.trim().is_empty() {
                        id.clone()
                    } else {
                        form.name.trim().to_string()
                    };
                    let lang_id = form.language_id.trim().to_string();
                    let exts: Vec<String> = form
                        .extensions
                        .split([',', ' ', ';'])
                        .map(|s| s.trim().trim_start_matches('.').to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let cmd = form.command.trim().to_string();
                    let args: Vec<String> = form
                        .args
                        .split_whitespace()
                        .map(String::from)
                        .collect();

                    if id.is_empty() || lang_id.is_empty() || exts.is_empty() || cmd.is_empty() {
                        form.error = Some(
                            "ID, Language ID, Extensions, and LSP Command are required."
                                .to_string(),
                        );
                    } else {
                        *action = Some(PluginsPanelAction::CreatePlugin(Box::new(PluginManifest {
                            id,
                            name,
                            version: "0.1.0".to_string(),
                            description: format!("LSP plugin for {lang_id}"),
                            author: String::new(),
                            languages: vec![PluginLanguage {
                                id: lang_id,
                                extensions: exts,
                                filenames: Vec::new(),
                            }],
                            lsp: Some(PluginLspConfig {
                                command: cmd,
                                args,
                                fallback_commands: Vec::new(),
                                initialization_options: None,
                                trigger_characters: Vec::new(),
                                install_command: None,
                                install_hint: None,
                            }),
                            highlight: None,
                        })));
                    }
                }
                if ui.button("Cancel").clicked() {
                    form.open = false;
                    form.error = None;
                }
            });
        });
}

fn show_installed_plugin_card(
    ui: &mut egui::Ui,
    plugin: &yare_plugin::InstalledPlugin,
    status: Option<&PluginRuntimeStatus>,
    remote_connected: bool,
    action: &mut Option<PluginsPanelAction>,
) {
    let is_failed = matches!(status, Some(PluginRuntimeStatus::Failed { .. }));
    let border = if is_failed {
        theme::ACCENT_RED
    } else {
        theme::BORDER_SUBTLE
    };

    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .corner_radius(CornerRadius::same(4))
        .stroke(Stroke::new(1.0, border))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            let row_w = ui.available_width().max(50.0);
            ui.allocate_ui_with_layout(
                Vec2::new(row_w, 20.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if plugin.source == PluginSource::UserDir
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×").size(12.0).color(theme::TEXT_MUTED),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Uninstall plugin")
                            .clicked()
                    {
                        *action = Some(PluginsPanelAction::RemovePlugin {
                            id: plugin.manifest.id.clone(),
                            manifest_path: plugin.manifest_path.clone(),
                        });
                    }
                    let toggle_label = if plugin.enabled { "On" } else { "Off" };
                    let toggle_color = if plugin.enabled {
                        theme::ACCENT_GREEN
                    } else {
                        theme::TEXT_MUTED
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(toggle_label).size(10.5).color(toggle_color),
                            )
                            .min_size(Vec2::new(28.0, 18.0))
                            .fill(theme::BG_CHROME),
                        )
                        .on_hover_text(if plugin.enabled {
                            "Disable plugin"
                        } else {
                            "Enable plugin"
                        })
                        .clicked()
                    {
                        *action = Some(PluginsPanelAction::ToggleEnabled {
                            id: plugin.manifest.id.clone(),
                            enabled: !plugin.enabled,
                        });
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&plugin.manifest.name)
                                    .size(12.0)
                                    .strong()
                                    .color(if plugin.enabled {
                                        theme::TEXT_BRIGHT
                                    } else {
                                        theme::TEXT_MUTED
                                    }),
                            )
                            .truncate(),
                        );
                    });
                },
            );

            // Live LSP status + capability pills
            if plugin.enabled {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 2.0);
                    let src_badge = match plugin.source {
                        PluginSource::WorkspaceDir => "WS",
                        PluginSource::UserDir => "User",
                    };
                    ui.label(
                        RichText::new(src_badge)
                            .size(9.5)
                            .color(theme::TEXT_MUTED),
                    );
                    match status {
                        Some(PluginRuntimeStatus::Running {
                            scope,
                            semantic_tokens,
                            folding,
                            formatting,
                        }) => {
                            ui.label(
                                RichText::new(format!("● {scope}"))
                                    .size(10.0)
                                    .color(theme::ACCENT_GREEN),
                            );
                            if *semantic_tokens {
                                ui.label(
                                    RichText::new("Semantic")
                                        .size(9.5)
                                        .color(theme::ACCENT_CYAN),
                                );
                            }
                            if *folding {
                                ui.label(
                                    RichText::new("Fold")
                                        .size(9.5)
                                        .color(theme::ACCENT_BLUE),
                                );
                            }
                            if *formatting {
                                ui.label(
                                    RichText::new("Fmt")
                                        .size(9.5)
                                        .color(theme::TEXT_SECONDARY),
                                );
                            }
                        }
                        Some(PluginRuntimeStatus::Starting { scope }) => {
                            ui.label(
                                RichText::new(format!("◐ Starting ({scope})..."))
                                    .size(10.0)
                                    .color(theme::ACCENT_AMBER),
                            );
                        }
                        Some(PluginRuntimeStatus::Failed { scope, error }) => {
                            ui.label(
                                RichText::new(format!("✕ Failed ({scope})"))
                                    .size(10.0)
                                    .color(theme::ACCENT_RED),
                            )
                            .on_hover_text(error);
                        }
                        None if plugin.manifest.lsp.is_some() => {
                            ui.label(
                                RichText::new("○ Idle")
                                    .size(10.0)
                                    .color(theme::TEXT_MUTED),
                            )
                            .on_hover_text("LSP starts automatically when a matching file is opened");
                        }
                        None => {}
                    }
                    if plugin
                        .manifest
                        .highlight
                        .as_ref()
                        .is_some_and(|h| !h.is_empty())
                    {
                        ui.label(
                            RichText::new("Syntax")
                                .size(9.5)
                                .color(theme::ACCENT_AMBER),
                        );
                    }
                });
            }

            if let Some(PluginRuntimeStatus::Failed { error, .. }) = status {
                ui.add(
                    egui::Label::new(
                        RichText::new(error).size(10.0).color(theme::ACCENT_RED),
                    )
                    .truncate(),
                )
                .on_hover_text(error);
            }

            let exts_text = format_plugin_extensions(&plugin.manifest);
            if !exts_text.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(exts_text)
                            .size(10.5)
                            .color(theme::TEXT_MUTED),
                    )
                    .truncate(),
                );
            }

            if let Some(lsp) = &plugin.manifest.lsp {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("LSP: {}", lsp.full_command()))
                            .size(10.0)
                            .monospace()
                            .color(theme::TEXT_SECONDARY),
                    )
                    .truncate(),
                );
            }

            // Action strip: Edit manifest, Restart LSP, 1-click Install Server
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 3.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Edit")
                                .size(10.5)
                                .color(theme::TEXT_PRIMARY),
                        )
                        .fill(theme::BG_CHROME),
                    )
                    .on_hover_text("Edit plugin.toml in editor (saving auto-reloads)")
                    .clicked()
                {
                    *action = Some(PluginsPanelAction::EditManifest(
                        plugin.manifest_path.clone(),
                    ));
                }
                if plugin.enabled
                    && plugin.manifest.lsp.is_some()
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Restart")
                                    .size(10.5)
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .fill(theme::BG_CHROME),
                        )
                        .on_hover_text("Restart this plugin's LSP server")
                        .clicked()
                {
                    *action = Some(PluginsPanelAction::RestartLsp(
                        plugin.manifest.id.clone(),
                    ));
                }
                if let Some(lsp) = &plugin.manifest.lsp
                    && let Some(install_cmd) = &lsp.install_command
                {
                    let btn_label = if remote_connected {
                        "Install on Remote"
                    } else {
                        "Install Cmd"
                    };
                    let fill = if is_failed {
                        theme::ACCENT_BLUE
                    } else {
                        theme::BG_CHROME
                    };
                    let txt_color = if is_failed {
                        theme::TEXT_BRIGHT
                    } else {
                        theme::ACCENT_CYAN
                    };
                    let tip = lsp
                        .install_hint
                        .as_deref()
                        .unwrap_or(install_cmd.as_str());
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(btn_label).size(10.5).color(txt_color),
                            )
                            .fill(fill),
                        )
                        .on_hover_text(format!("{tip}\n\nCommand:\n{install_cmd}"))
                        .clicked()
                    {
                        *action = Some(PluginsPanelAction::RunInstallServer {
                            plugin_name: plugin.manifest.name.clone(),
                            command: install_cmd.clone(),
                        });
                    }
                }
            });
        });
}

fn show_catalog_plugin_card(
    ui: &mut egui::Ui,
    manifest: &PluginManifest,
    action: &mut Option<PluginsPanelAction>,
) {
    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .corner_radius(CornerRadius::same(4))
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            let row_w = ui.available_width().max(50.0);
            ui.allocate_ui_with_layout(
                Vec2::new(row_w, 20.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Install")
                                    .size(10.5)
                                    .color(theme::TEXT_BRIGHT),
                            )
                            .min_size(Vec2::new(46.0, 18.0))
                            .fill(theme::ACCENT_BLUE),
                        )
                        .on_hover_text(format!("Install `{}` to your plugins folder", manifest.id))
                        .clicked()
                    {
                        *action = Some(PluginsPanelAction::InstallCatalogPlugin(Box::new(
                            manifest.clone(),
                        )));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&manifest.name)
                                    .size(12.0)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .truncate(),
                        );
                    });
                },
            );

            if !manifest.description.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(&manifest.description)
                            .size(10.5)
                            .color(theme::TEXT_SECONDARY),
                    )
                    .wrap(),
                );
            }

            let exts = format_plugin_extensions(manifest);
            if !exts.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(exts).size(10.0).color(theme::TEXT_MUTED))
                        .truncate(),
                );
            }
        });
}

fn format_plugin_extensions(manifest: &PluginManifest) -> String {
    manifest
        .languages
        .iter()
        .map(|l| {
            let exts = l
                .extensions
                .iter()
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
    manifest.languages.iter().any(|l| {
        l.id.to_ascii_lowercase().contains(query)
            || l.extensions
                .iter()
                .any(|e| e.to_ascii_lowercase().contains(query))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_panel_keeps_sidebar_width_stable_with_catalog_and_status_cards() {
        let ctx = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let registry = PluginRegistry::default();
        let status = HashMap::new();
        let mut form = PluginFormState::default();

        let mut last_w = 0.0f32;
        for i in 0..15 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    time: Some(i as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    let resp = egui::Panel::left("yare_plugins_width_test")
                        .resizable(true)
                        .default_size(256.0)
                        .size_range(170.0..=520.0)
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width());
                            show_plugins_panel(
                                ui,
                                &registry,
                                &status,
                                Some(Path::new("/home/dev/.config/yare/plugins")),
                                true,
                                &mut form,
                            );
                        });
                    last_w = resp.response.rect.width();
                    egui::CentralPanel::default().show(ui, |_| {});
                },
            );
            out.textures_delta.clear();
        }
        assert!(
            (last_w - 256.0).abs() <= 2.0,
            "extensions sidebar drifted from 256px to {last_w}"
        );
    }
}
