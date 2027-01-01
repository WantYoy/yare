use std::path::Path;

use egui::{CornerRadius, Pos2, RichText, ScrollArea, Stroke, Vec2};
use yare_plugin::{PluginLanguage, PluginLspConfig, PluginManifest, PluginRegistry, PluginSource};

use crate::state::PluginFormState;
use crate::ui::theme;

pub enum PluginsPanelAction {
    Reload,
    ToggleEnabled { id: String, enabled: bool },
    RemovePlugin { id: String, manifest_path: std::path::PathBuf },
    CreatePlugin(Box<PluginManifest>),
    OpenPluginsFolder,
}

pub fn show_plugins_panel(
    ui: &mut egui::Ui,
    registry: &PluginRegistry,
    plugins_dir: Option<&Path>,
    form: &mut PluginFormState,
) -> Option<PluginsPanelAction> {
    let mut action = None;

    // Header row matching VS Code Sidebar header
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("EXTENSIONS")
                .size(11.0)
                .strong()
                .color(theme::TEXT_SECONDARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                .on_hover_text("Add LSP plugin manifest (plugin.toml)")
                .clicked()
            {
                form.open = !form.open;
                form.error = None;
            }
        });
    });

    if let Some(dir) = plugins_dir {
        ui.horizontal(|ui| {
            let dir_str = dir.to_string_lossy();
            let short = if dir_str.len() > 30 {
                format!("…{}", &dir_str[dir_str.len().saturating_sub(28)..])
            } else {
                dir_str.into_owned()
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(short).size(10.5).color(theme::TEXT_MUTED))
                        .frame(false),
                )
                .on_hover_text(format!("Plugins directory: {}\nClick to open folder", dir.display()))
                .clicked()
            {
                action = Some(PluginsPanelAction::OpenPluginsFolder);
            }
        });
    }

    let sep = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [Pos2::new(sep.min.x, sep.min.y), Pos2::new(sep.max.x, sep.min.y)],
        Stroke::new(1.0, theme::BORDER_SUBTLE),
    );
    ui.add_space(4.0);

    // Inline "+ Add Plugin" form
    if form.open {
        egui::Frame::new()
            .fill(theme::BG_ELEVATED)
            .corner_radius(CornerRadius::same(4))
            .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("New LSP Plugin (plugin.toml)")
                        .size(11.5)
                        .strong()
                        .color(theme::TEXT_BRIGHT),
                );
                ui.add_space(4.0);

                ui.label(RichText::new("Plugin ID").size(10.5).color(theme::TEXT_MUTED));
                let field_w = ui.available_width().max(40.0);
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
                    RichText::new("LSP Command (runs locally or on remote host)")
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
                ui.add_sized(
                    Vec2::new(field_w, 20.0),
                    egui::TextEdit::singleline(&mut form.command)
                        .hint_text("rust-analyzer")
                        .clip_text(true),
                );

                if let Some(err) = &form.error {
                    ui.add_space(2.0);
                    ui.label(RichText::new(err).size(11.0).color(theme::ACCENT_RED));
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Install Plugin")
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

                        if id.is_empty() || lang_id.is_empty() || exts.is_empty() || cmd.is_empty() {
                            form.error = Some(
                                "ID, Language ID, Extensions, and LSP Command are required."
                                    .to_string(),
                            );
                        } else {
                            action = Some(PluginsPanelAction::CreatePlugin(Box::new(PluginManifest {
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
                                    args: Vec::new(),
                                    initialization_options: None,
                                    trigger_characters: Vec::new(),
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
        ui.add_space(6.0);
    }

    // Plugin list
    ScrollArea::vertical()
        .id_salt("yare_plugins_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !registry.load_errors().is_empty() {
                for err in registry.load_errors() {
                    ui.label(
                        RichText::new(format!("Manifest error: {err}"))
                            .size(10.5)
                            .color(theme::ACCENT_AMBER),
                    );
                }
                ui.add_space(4.0);
            }

            if registry.plugins().is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("No plugins installed.")
                        .size(12.0)
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "yare core does not auto-probe language servers.\n\
                         Install an LSP plugin via \"+\" above or place a `plugin.toml` \
                         inside your plugins folder (see `plugins/examples/`).",
                    )
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
                );
                return;
            }

            for plugin in registry.plugins() {
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .corner_radius(CornerRadius::same(4))
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&plugin.manifest.name)
                                    .size(12.0)
                                    .strong()
                                    .color(if plugin.enabled {
                                        theme::TEXT_BRIGHT
                                    } else {
                                        theme::TEXT_MUTED
                                    }),
                            );
                            ui.label(
                                RichText::new(format!("v{}", plugin.manifest.version))
                                    .size(10.5)
                                    .color(theme::TEXT_MUTED),
                            );
                            let src_badge = match plugin.source {
                                PluginSource::WorkspaceDir => "WS",
                                PluginSource::UserDir => "User",
                            };
                            ui.label(
                                RichText::new(src_badge)
                                    .size(10.0)
                                    .color(theme::ACCENT_BLUE),
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if plugin.source == PluginSource::UserDir
                                        && ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("×")
                                                        .size(12.0)
                                                        .color(theme::TEXT_MUTED),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text("Uninstall plugin")
                                            .clicked()
                                    {
                                        action = Some(PluginsPanelAction::RemovePlugin {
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
                                                RichText::new(toggle_label)
                                                    .size(10.5)
                                                    .color(toggle_color),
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
                                        action = Some(PluginsPanelAction::ToggleEnabled {
                                            id: plugin.manifest.id.clone(),
                                            enabled: !plugin.enabled,
                                        });
                                    }
                                },
                            );
                        });

                        if !plugin.manifest.description.is_empty() {
                            ui.label(
                                RichText::new(&plugin.manifest.description)
                                    .size(11.0)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        }

                        let lang_summary: Vec<String> = plugin
                            .manifest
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
                            .collect();
                        if !lang_summary.is_empty() {
                            ui.label(
                                RichText::new(lang_summary.join(" · "))
                                    .size(10.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                        if let Some(lsp) = &plugin.manifest.lsp {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("LSP: {}", lsp.full_command()))
                                        .size(10.5)
                                        .monospace()
                                        .color(theme::TEXT_SECONDARY),
                                )
                                .truncate(),
                            );
                        }
                    });
                ui.add_space(5.0);
            }
        });

    action
}
