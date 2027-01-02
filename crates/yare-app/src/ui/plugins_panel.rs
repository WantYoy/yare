use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use egui::{CornerRadius, Pos2, RichText, ScrollArea, Stroke, Vec2};
use yare_plugin::{
    GrammarEngine, InstallScope, OpenVsxExtension, PluginFormat, PluginLanguage, PluginLspConfig,
    PluginManifest, PluginRegistry, PluginSource, ResolvedBinarySource, TargetEnvironment,
    is_newer_version,
};

use crate::state::{LspBinaryStatus, LspUpstreamStatus, PluginFormState, PluginsPanelTab};
use crate::ui::theme;

#[derive(Debug, Clone)]
pub enum PluginRuntimeStatus {
    Running {
        scope: &'static str,
        server_name: String,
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
    ImportExtensionDialog,
    OpenInstalledDetail(String),
    OpenOpenVsxDetail(Box<OpenVsxExtension>),
    ToggleEnabled {
        id: String,
        enabled: bool,
    },
    RemovePlugin {
        id: String,
        manifest_path: PathBuf,
    },
    CreatePlugin(Box<PluginManifest>),
    EditManifest(PathBuf),
    RestartLsp(String),
    InstallLspServer {
        plugin_id: String,
        plugin_name: String,
        command: String,
        interactive: bool,
    },
    OpenPluginsFolder,
    ApplyTheme(Option<String>),
    SaveExtensionLsp {
        ext_root: PathBuf,
        plugin_id: String,
        lsp: Option<Box<PluginLspConfig>>,
    },
    SearchOpenVsx {
        query: String,
        category: String,
    },
    InstallOpenVsx(Box<OpenVsxExtension>),
}

#[allow(clippy::too_many_arguments)]
pub fn show_plugins_panel(
    ui: &mut egui::Ui,
    registry: &PluginRegistry,
    runtime_status: &HashMap<String, PluginRuntimeStatus>,
    binary_status: &HashMap<String, LspBinaryStatus>,
    upstream_status: &HashMap<String, LspUpstreamStatus>,
    active_theme_id: Option<&str>,
    plugins_dir: Option<&Path>,
    remote_connected: bool,
    target_env: &TargetEnvironment,
    installing_lsp_ids: &HashSet<String>,
    form: &mut PluginFormState,
) -> Option<PluginsPanelAction> {
    let mut action = None;
    let t = theme::current();

    // Header row strictly bounded within available sidebar width
    let header_w = ui.available_width().max(60.0);
    ui.allocate_ui_with_layout(
        Vec2::new(header_w, 20.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add(
                    egui::Button::new(RichText::new("↻").size(13.0).color(t.text_secondary))
                        .frame(false),
                )
                .on_hover_text("Reload extensions from disk")
                .clicked()
            {
                action = Some(PluginsPanelAction::Reload);
            }
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if form.open { "−" } else { "+" })
                            .size(14.0)
                            .color(t.text_secondary),
                    )
                    .frame(false),
                )
                .on_hover_text("Create custom external plugin.toml")
                .clicked()
            {
                form.open = !form.open;
                form.error = None;
                form.active_tab = PluginsPanelTab::Installed;
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Import").size(10.5).color(t.accent_blue))
                        .fill(t.bg_elevated)
                        .stroke(Stroke::new(1.0, t.border_strong)),
                )
                .on_hover_text(
                    "Import local .yare or .vsix package (or drag & drop into window)",
                )
                .clicked()
            {
                action = Some(PluginsPanelAction::ImportExtensionDialog);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new("EXTENSIONS")
                            .size(11.0)
                            .strong()
                            .color(t.text_secondary),
                    )
                    .truncate(),
                );
            });
        },
    );

    // Compact plugins directory shortcut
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
                egui::Button::new(RichText::new(short).size(10.0).color(t.text_muted))
                    .truncate()
                    .frame(false),
            )
            .on_hover_text(format!(
                "Extensions directory: {}\nClick to open folder",
                dir.display()
            ))
            .clicked()
        {
            action = Some(PluginsPanelAction::OpenPluginsFolder);
        }
    }

    // 2-Tab Switcher: Installed | OpenVSX
    ui.add_space(3.0);
    let tab_w = ui.available_width().max(60.0);
    let half_w = ((tab_w - 4.0) * 0.5).max(30.0);
    ui.allocate_ui_with_layout(
        Vec2::new(tab_w, 22.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let inst_label = format!("Installed ({})", registry.plugins().len());
            let inst_active = form.active_tab == PluginsPanelTab::Installed;
            if ui
                .add_sized(
                    Vec2::new(half_w, 21.0),
                    egui::Button::new(RichText::new(inst_label).size(11.0).color(if inst_active {
                        t.text_bright
                    } else {
                        t.text_secondary
                    }))
                    .truncate()
                    .fill(if inst_active {
                        t.bg_list_active
                    } else {
                        t.bg_elevated
                    }),
                )
                .clicked()
            {
                form.active_tab = PluginsPanelTab::Installed;
            }

            let ovsx_active = form.active_tab == PluginsPanelTab::OpenVsx;
            if ui
                .add_sized(
                    Vec2::new(half_w, 21.0),
                    egui::Button::new(RichText::new("OpenVSX").size(11.0).color(if ovsx_active {
                        t.text_on_accent
                    } else {
                        t.text_secondary
                    }))
                    .truncate()
                    .fill(if ovsx_active {
                        t.accent_blue
                    } else {
                        t.bg_elevated
                    }),
                )
                .on_hover_text("Browse & install VS Code .vsix extensions directly from OpenVSX")
                .clicked()
            {
                form.active_tab = PluginsPanelTab::OpenVsx;
                if !form.openvsx_loaded_once && !form.openvsx_loading {
                    form.openvsx_loaded_once = true;
                    action = Some(PluginsPanelAction::SearchOpenVsx {
                        query: form.openvsx_query.clone(),
                        category: form.openvsx_category.clone(),
                    });
                }
            }
        },
    );

    ui.add_space(4.0);
    let sep = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [
            Pos2::new(sep.min.x, sep.min.y),
            Pos2::new(sep.max.x, sep.min.y),
        ],
        Stroke::new(1.0, t.border_subtle),
    );
    ui.add_space(4.0);

    match form.active_tab {
        PluginsPanelTab::Installed => {
            show_installed_tab(
                ui,
                registry,
                runtime_status,
                binary_status,
                upstream_status,
                active_theme_id,
                remote_connected,
                target_env,
                installing_lsp_ids,
                form,
                &mut action,
            );
        }
        PluginsPanelTab::OpenVsx => {
            show_openvsx_tab(ui, registry, form, &mut action);
        }
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn show_installed_tab(
    ui: &mut egui::Ui,
    registry: &PluginRegistry,
    runtime_status: &HashMap<String, PluginRuntimeStatus>,
    binary_status: &HashMap<String, LspBinaryStatus>,
    upstream_status: &HashMap<String, LspUpstreamStatus>,
    active_theme_id: Option<&str>,
    remote_connected: bool,
    target_env: &TargetEnvironment,
    installing_lsp_ids: &HashSet<String>,
    form: &mut PluginFormState,
    action: &mut Option<PluginsPanelAction>,
) {
    let t = theme::current();

    // Filter input
    let search_w = ui.available_width().max(60.0);
    ui.add_sized(
        Vec2::new(search_w, 22.0),
        egui::TextEdit::singleline(&mut form.search)
            .hint_text("Filter installed extensions...")
            .clip_text(true),
    );
    ui.add_space(4.0);

    // Inline "+ Custom plugin.toml" creation form
    if form.open {
        show_custom_plugin_form(ui, form, action);
        ui.add_space(6.0);
    }

    // Active external theme status strip with quick reset to neutral default
    if let Some(tid) = active_theme_id {
        let label = registry
            .all_themes()
            .into_iter()
            .find(|th| th.id == tid)
            .map(|th| th.label)
            .unwrap_or_else(|| tid.to_string());
        let row_w = ui.available_width().max(60.0);
        ui.allocate_ui_with_layout(
            Vec2::new(row_w, 20.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Reset").size(10.0).color(t.text_secondary))
                            .fill(t.bg_elevated),
                    )
                    .on_hover_text("Switch back to minimal neutral default appearance")
                    .clicked()
                {
                    *action = Some(PluginsPanelAction::ApplyTheme(None));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Theme: {label}"))
                                .size(10.5)
                                .color(t.accent_cyan),
                        )
                        .truncate(),
                    );
                });
            },
        );
        ui.add_space(3.0);
    }

    let query = form.search.trim().to_ascii_lowercase();

    ScrollArea::vertical()
        .id_salt("yare_plugins_installed_scroll")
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
                                .color(t.accent_amber),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(4.0);
            }

            let installed_matching: Vec<_> = registry
                .plugins()
                .iter()
                .filter(|p| matches_plugin_query(&p.manifest, &query))
                .collect();

            if installed_matching.is_empty() {
                egui::Frame::new()
                    .fill(t.bg_elevated)
                    .corner_radius(CornerRadius::same(4))
                    .stroke(Stroke::new(1.0, t.border_subtle))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(if registry.plugins().is_empty() {
                                    "No extensions installed.\n\n• Switch to OpenVSX tab to search & install VS Code themes, languages, and snippets.\n• Or click `Import` / drag & drop any `.yare` or `.vsix` package into this window."
                                } else {
                                    "No installed extensions match your filter."
                                })
                                .size(11.0)
                                .color(t.text_secondary),
                            )
                            .wrap(),
                        );
                        if registry.plugins().is_empty() {
                            ui.add_space(8.0);
                            let btn_w = ui.available_width().max(60.0);
                            if ui
                                .add_sized(
                                    Vec2::new(btn_w, 24.0),
                                    egui::Button::new(
                                        RichText::new("Browse OpenVSX Store")
                                            .size(11.5)
                                            .color(t.text_on_accent),
                                    )
                                    .fill(t.accent_blue),
                                )
                                .clicked()
                            {
                                form.active_tab = PluginsPanelTab::OpenVsx;
                                if !form.openvsx_loaded_once && !form.openvsx_loading {
                                    form.openvsx_loaded_once = true;
                                    *action = Some(PluginsPanelAction::SearchOpenVsx {
                                        query: form.openvsx_query.clone(),
                                        category: form.openvsx_category.clone(),
                                    });
                                }
                            }
                            ui.add_space(4.0);
                            if ui
                                .add_sized(
                                    Vec2::new(btn_w, 24.0),
                                    egui::Button::new(
                                        RichText::new("Import .yare / .vsix...")
                                            .size(11.5)
                                            .color(t.text_primary),
                                    ),
                                )
                                .clicked()
                            {
                                *action = Some(PluginsPanelAction::ImportExtensionDialog);
                            }
                        }
                    });
            } else {
                for plugin in installed_matching {
                    show_installed_plugin_card(
                        ui,
                        plugin,
                        runtime_status.get(&plugin.manifest.id),
                        binary_status.get(&plugin.manifest.id),
                        upstream_status.get(&plugin.manifest.id),
                        active_theme_id,
                        remote_connected,
                        target_env,
                        installing_lsp_ids.contains(&plugin.manifest.id),
                        form,
                        action,
                    );
                    ui.add_space(5.0);
                }
            }
        });
}

fn show_openvsx_tab(
    ui: &mut egui::Ui,
    registry: &PluginRegistry,
    form: &mut PluginFormState,
    action: &mut Option<PluginsPanelAction>,
) {
    let t = theme::current();

    // Search row bounded within sidebar width
    let row_w = ui.available_width().max(60.0);
    ui.allocate_ui_with_layout(
        Vec2::new(row_w, 22.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let go = ui
                .add_enabled(
                    !form.openvsx_loading,
                    egui::Button::new(RichText::new("Go").size(11.0).color(t.text_on_accent))
                        .fill(t.accent_blue),
                )
                .clicked();
            let input_w = ui.available_width().max(40.0);
            let edit = ui.add_sized(
                Vec2::new(input_w, 21.0),
                egui::TextEdit::singleline(&mut form.openvsx_query)
                    .hint_text("Search OpenVSX (.vsix)...")
                    .clip_text(true),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (go || enter) && !form.openvsx_loading {
                form.openvsx_loaded_once = true;
                *action = Some(PluginsPanelAction::SearchOpenVsx {
                    query: form.openvsx_query.clone(),
                    category: form.openvsx_category.clone(),
                });
            }
        },
    );

    // Quick OpenVSX category filter pills
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
        for (label, cat) in [
            ("All", ""),
            ("Themes", "Themes"),
            ("Languages", "Programming Languages"),
            ("Snippets", "Snippets"),
        ] {
            let active = form.openvsx_category == cat;
            let btn = egui::Button::new(RichText::new(label).size(10.0).color(if active {
                t.text_bright
            } else {
                t.text_secondary
            }))
            .fill(if active {
                t.bg_list_active
            } else {
                t.bg_elevated
            });
            if ui.add(btn).clicked() && !form.openvsx_loading {
                form.openvsx_category = cat.to_string();
                form.openvsx_loaded_once = true;
                *action = Some(PluginsPanelAction::SearchOpenVsx {
                    query: form.openvsx_query.clone(),
                    category: form.openvsx_category.clone(),
                });
            }
        }
    });

    ui.add_space(4.0);

    if form.openvsx_loading {
        ui.label(
            RichText::new("Searching OpenVSX Registry...")
                .size(11.0)
                .color(t.accent_amber),
        );
        ui.add_space(4.0);
    }

    if let Some(err) = &form.openvsx_error {
        ui.add(
            egui::Label::new(RichText::new(err).size(10.5).color(t.accent_red)).wrap(),
        );
        ui.add_space(4.0);
    }

    ScrollArea::vertical()
        .id_salt("yare_plugins_openvsx_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = ui.available_width().max(60.0);
            ui.set_max_width(content_w);

            if form.openvsx_results.is_empty() && !form.openvsx_loading {
                ui.add(
                    egui::Label::new(
                        RichText::new("No extensions found. Try another keyword (e.g. theme, zig, rust, snippets) or press Go.")
                            .size(11.0)
                            .color(t.text_muted),
                    )
                    .wrap(),
                );
                return;
            }

            if form.openvsx_total > 0 {
                ui.label(
                    RichText::new(format!(
                        "Showing {} of {} on OpenVSX",
                        form.openvsx_results.len(),
                        form.openvsx_total
                    ))
                    .size(10.0)
                    .color(t.text_muted),
                );
                ui.add_space(3.0);
            }

            for ext in &form.openvsx_results {
                let ext_id_lower = ext.id.to_ascii_lowercase();
                let is_installed = registry
                    .plugins()
                    .iter()
                    .any(|p| p.manifest.id.eq_ignore_ascii_case(&ext_id_lower));
                let is_installing = form.installing_ids.contains(&ext_id_lower);

                egui::Frame::new()
                    .fill(t.bg_elevated)
                    .corner_radius(CornerRadius::same(4))
                    .stroke(Stroke::new(1.0, t.border_subtle))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        let card_w = ui.available_width().max(50.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(card_w, 20.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if is_installing {
                                    ui.label(
                                        RichText::new("Installing...")
                                            .size(10.0)
                                            .color(t.accent_amber),
                                    );
                                } else if is_installed {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("✓ Reinstall")
                                                    .size(10.0)
                                                    .color(t.accent_green),
                                            )
                                            .fill(t.bg_chrome),
                                        )
                                        .on_hover_text("Already installed — click to update/reinstall")
                                        .clicked()
                                    {
                                        *action =
                                            Some(PluginsPanelAction::InstallOpenVsx(Box::new(
                                                ext.clone(),
                                            )));
                                    }
                                } else if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Install")
                                                .size(10.5)
                                                .color(t.text_on_accent),
                                        )
                                        .min_size(Vec2::new(46.0, 18.0))
                                        .fill(t.accent_blue),
                                    )
                                    .on_hover_text(format!(
                                        "Download & install {} v{} (.vsix)",
                                        ext.id, ext.version
                                    ))
                                    .clicked()
                                {
                                    *action = Some(PluginsPanelAction::InstallOpenVsx(Box::new(
                                        ext.clone(),
                                    )));
                                }
                                ui.with_layout(
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(&ext.display_name)
                                                        .size(12.0)
                                                        .strong()
                                                        .color(t.text_bright),
                                                )
                                                .truncate()
                                                .frame(false),
                                            )
                                            .on_hover_text(
                                                "Click to open Extension Details & README",
                                            )
                                            .clicked()
                                        {
                                            *action = Some(
                                                PluginsPanelAction::OpenOpenVsxDetail(Box::new(
                                                    ext.clone(),
                                                )),
                                            );
                                        }
                                    },
                                );
                            },
                        );

                        let meta = format!(
                            "{}{} · v{} · ↓{}",
                            ext.id,
                            if ext.verified { " ✓" } else { "" },
                            ext.version,
                            format_downloads(ext.download_count),
                        );
                        ui.add(
                            egui::Label::new(RichText::new(meta).size(9.5).color(t.text_muted))
                                .truncate(),
                        );

                        if !ext.description.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&ext.description)
                                        .size(10.5)
                                        .color(t.text_secondary),
                                )
                                .wrap(),
                            );
                        }
                    });
                ui.add_space(5.0);
            }
        });
}

fn show_custom_plugin_form(
    ui: &mut egui::Ui,
    form: &mut PluginFormState,
    action: &mut Option<PluginsPanelAction>,
) {
    let t = theme::current();
    egui::Frame::new()
        .fill(t.bg_elevated)
        .corner_radius(CornerRadius::same(4))
        .stroke(Stroke::new(1.0, t.border_strong))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Custom External Plugin (plugin.toml)")
                    .size(11.5)
                    .strong()
                    .color(t.text_bright),
            );
            ui.add_space(4.0);

            let field_w = ui.available_width().max(40.0);
            ui.label(RichText::new("Plugin ID").size(10.5).color(t.text_muted));
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.id)
                    .hint_text("my-lang-lsp")
                    .clip_text(true),
            );

            ui.label(RichText::new("Display Name").size(10.5).color(t.text_muted));
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.name)
                    .hint_text("My Language Server")
                    .clip_text(true),
            );

            ui.label(
                RichText::new("Language ID (LSP languageId)")
                    .size(10.5)
                    .color(t.text_muted),
            );
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.language_id)
                    .hint_text("lang")
                    .clip_text(true),
            );

            ui.label(
                RichText::new("File Extensions (comma separated)")
                    .size(10.5)
                    .color(t.text_muted),
            );
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.extensions)
                    .hint_text("ext1, ext2")
                    .clip_text(true),
            );

            ui.label(RichText::new("LSP Command").size(10.5).color(t.text_muted));
            ui.add_sized(
                Vec2::new(field_w, 20.0),
                egui::TextEdit::singleline(&mut form.command)
                    .hint_text("language-server")
                    .clip_text(true),
            );

            ui.label(
                RichText::new("Arguments (optional, space separated)")
                    .size(10.5)
                    .color(t.text_muted),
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
                    egui::Label::new(RichText::new(err).size(11.0).color(t.accent_red)).wrap(),
                );
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Save & Install")
                                .size(11.5)
                                .color(t.text_on_accent),
                        )
                        .fill(t.accent_blue),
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
                    let args: Vec<String> = form.args.split_whitespace().map(String::from).collect();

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

#[allow(clippy::too_many_arguments)]
fn show_installed_plugin_card(
    ui: &mut egui::Ui,
    plugin: &yare_plugin::InstalledPlugin,
    status: Option<&PluginRuntimeStatus>,
    binary_status: Option<&LspBinaryStatus>,
    upstream_status: Option<&LspUpstreamStatus>,
    active_theme_id: Option<&str>,
    remote_connected: bool,
    target_env: &TargetEnvironment,
    is_installing_lsp: bool,
    form: &mut PluginFormState,
    action: &mut Option<PluginsPanelAction>,
) {
    let t = theme::current();
    let is_failed = matches!(status, Some(PluginRuntimeStatus::Failed { .. }));
    let border = if is_failed {
        t.accent_red
    } else {
        t.border_subtle
    };

    egui::Frame::new()
        .fill(t.bg_elevated)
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
                    if matches!(plugin.source, PluginSource::UserDir | PluginSource::AppDir)
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×").size(12.0).color(t.text_muted),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Uninstall extension")
                            .clicked()
                    {
                        *action = Some(PluginsPanelAction::RemovePlugin {
                            id: plugin.manifest.id.clone(),
                            manifest_path: plugin.manifest_path.clone(),
                        });
                    }
                    let toggle_label = if plugin.enabled { "On" } else { "Off" };
                    let toggle_color = if plugin.enabled {
                        t.accent_green
                    } else {
                        t.text_muted
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(toggle_label).size(10.5).color(toggle_color),
                            )
                            .min_size(Vec2::new(28.0, 18.0))
                            .fill(t.bg_chrome),
                        )
                        .on_hover_text(if plugin.enabled {
                            "Disable extension"
                        } else {
                            "Enable extension"
                        })
                        .clicked()
                    {
                        *action = Some(PluginsPanelAction::ToggleEnabled {
                            id: plugin.manifest.id.clone(),
                            enabled: !plugin.enabled,
                        });
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(&plugin.manifest.name)
                                        .size(12.0)
                                        .strong()
                                        .color(if plugin.enabled {
                                            t.text_bright
                                        } else {
                                            t.text_muted
                                        }),
                                )
                                .truncate()
                                .frame(false),
                            )
                            .on_hover_text("Click to open Extension Details, README & LSP settings")
                            .clicked()
                        {
                            *action = Some(PluginsPanelAction::OpenInstalledDetail(
                                plugin.manifest.id.clone(),
                            ));
                        }
                    });
                },
            );

            // Format, contribution capability pills, and live LSP status
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 2.0);
                let fmt_badge = match plugin.format {
                    PluginFormat::Vsix => "VSIX",
                    PluginFormat::Yare => "YARE",
                };
                ui.label(RichText::new(fmt_badge).size(9.5).color(t.text_muted));

                if plugin.source == PluginSource::WorkspaceDir {
                    ui.label(RichText::new("WS").size(9.5).color(t.text_muted));
                } else if plugin.source == PluginSource::AppDir {
                    ui.label(RichText::new("APP").size(9.5).color(t.text_muted));
                }

                if !plugin.manifest.themes.is_empty() {
                    ui.label(
                        RichText::new(format!("Theme({})", plugin.manifest.themes.len()))
                            .size(9.5)
                            .color(t.accent_cyan),
                    );
                }
                let sl_count = plugin
                    .manifest
                    .grammars
                    .iter()
                    .filter(|g| g.engine == GrammarEngine::SweetLine)
                    .count();
                let tm_count = plugin
                    .manifest
                    .grammars
                    .iter()
                    .filter(|g| g.engine == GrammarEngine::TextMate)
                    .count();
                if sl_count > 0 {
                    ui.label(
                        RichText::new(format!("SweetLine({sl_count})"))
                            .size(9.5)
                            .color(t.accent_green),
                    );
                }
                if tm_count > 0 {
                    ui.label(
                        RichText::new(format!("TextMate({tm_count})"))
                            .size(9.5)
                            .color(t.accent_amber),
                    );
                }
                if !plugin.manifest.snippets.is_empty() {
                    ui.label(
                        RichText::new(format!("Snippets({})", plugin.manifest.snippets.len()))
                            .size(9.5)
                            .color(t.accent_blue),
                    );
                }
                if !plugin.manifest.tasks.is_empty() {
                    ui.label(
                        RichText::new(format!("Tasks({})", plugin.manifest.tasks.len()))
                            .size(9.5)
                            .color(t.accent_cyan),
                    );
                }

                if plugin.enabled {
                    match status {
                        Some(PluginRuntimeStatus::Running {
                            scope,
                            semantic_tokens,
                            folding,
                            formatting,
                            ..
                        }) => {
                            ui.label(
                                RichText::new(format!("● {scope}"))
                                    .size(10.0)
                                    .color(t.accent_green),
                            );
                            if *semantic_tokens {
                                ui.label(RichText::new("Semantic").size(9.5).color(t.accent_cyan));
                            }
                            if *folding {
                                ui.label(RichText::new("Fold").size(9.5).color(t.accent_blue));
                            }
                            if *formatting {
                                ui.label(RichText::new("Fmt").size(9.5).color(t.text_secondary));
                            }
                        }
                        Some(PluginRuntimeStatus::Starting { scope }) => {
                            ui.label(
                                RichText::new(format!("◐ Starting ({scope})..."))
                                    .size(10.0)
                                    .color(t.accent_amber),
                            );
                        }
                        Some(PluginRuntimeStatus::Failed { scope, error }) => {
                            ui.label(
                                RichText::new(format!("✕ Failed ({scope})"))
                                    .size(10.0)
                                    .color(t.accent_red),
                            )
                            .on_hover_text(error);
                        }
                        None if plugin.manifest.lsp.is_some() => {
                            ui.label(RichText::new("○ LSP Idle").size(10.0).color(t.text_muted))
                                .on_hover_text(
                                    "LSP starts automatically when a matching file is opened",
                                );
                        }
                        None => {}
                    }
                }
            });

            if let Some(PluginRuntimeStatus::Failed { error, .. }) = status {
                ui.add(
                    egui::Label::new(RichText::new(error).size(10.0).color(t.accent_red))
                        .truncate(),
                )
                .on_hover_text(error);
            }

            let exts_text = format_plugin_extensions(&plugin.manifest);
            if !exts_text.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(exts_text).size(10.0).color(t.text_muted))
                        .truncate(),
                );
            }

            if let Some(lsp) = &plugin.manifest.lsp {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("LSP: {}", lsp.full_command()))
                            .size(10.0)
                            .monospace()
                            .color(t.text_secondary),
                    )
                    .truncate(),
                );
            }

            // Contributed VS Code Themes with 1-click Apply / Active switcher
            if plugin.enabled && !plugin.manifest.themes.is_empty() {
                ui.add_space(4.0);
                for th in &plugin.manifest.themes {
                    let is_active = active_theme_id == Some(th.id.as_str());
                    let th_w = ui.available_width().max(50.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(th_w, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            let btn_text = if is_active { "✓ Active" } else { "Apply" };
                            let btn_fill = if is_active {
                                t.accent_remote
                            } else {
                                t.accent_blue
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(btn_text)
                                            .size(10.0)
                                            .color(t.text_on_accent),
                                    )
                                    .fill(btn_fill),
                                )
                                .clicked()
                            {
                                *action = Some(PluginsPanelAction::ApplyTheme(if is_active {
                                    None
                                } else {
                                    Some(th.id.clone())
                                }));
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&th.label)
                                                .size(10.5)
                                                .color(if is_active {
                                                    t.text_bright
                                                } else {
                                                    t.text_primary
                                                }),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        },
                    );
                }
            }

            // Action strip: Edit manifest, Configure companion LSP, Restart LSP, Install Server
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 3.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new("Edit").size(10.5).color(t.text_primary))
                            .fill(t.bg_chrome),
                    )
                    .on_hover_text("Open manifest file in editor")
                    .clicked()
                {
                    *action = Some(PluginsPanelAction::EditManifest(
                        plugin.manifest_path.clone(),
                    ));
                }

                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Details")
                                .size(10.5)
                                .color(t.text_secondary),
                        )
                        .fill(t.bg_chrome),
                    )
                    .on_hover_text("Open Extension Details, README, Features & Remote LSP config")
                    .clicked()
                {
                    *action = Some(PluginsPanelAction::OpenInstalledDetail(
                        plugin.manifest.id.clone(),
                    ));
                }

                // Allow attaching/editing an external companion `yare-lsp.toml` on any .vsix or .yare
                // extension (including JS-hosted .vsix plugins using `activationEvents: onLanguage:*`).
                if plugin.manifest.themes.is_empty()
                    || !plugin.manifest.languages.is_empty()
                    || !plugin.manifest.activation_languages.is_empty()
                    || plugin.manifest.js_entrypoint.is_some()
                    || plugin.manifest.lsp.is_some()
                {
                    let editing_this =
                        form.lsp_edit_plugin_id.as_deref() == Some(plugin.manifest.id.as_str());
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(if editing_this { "Close LSP" } else { "LSP Cmd" })
                                    .size(10.5)
                                    .color(if editing_this {
                                        t.text_bright
                                    } else {
                                        t.accent_cyan
                                    }),
                            )
                            .fill(if editing_this {
                                t.bg_list_active
                            } else {
                                t.bg_chrome
                            }),
                        )
                        .on_hover_text("Configure external LSP command (yare-lsp.toml) for this .vsix")
                        .clicked()
                    {
                        if editing_this {
                            form.lsp_edit_plugin_id = None;
                        } else {
                            form.lsp_edit_plugin_id = Some(plugin.manifest.id.clone());
                            if let Some(lsp) = &plugin.manifest.lsp {
                                form.lsp_edit_command = lsp.command.clone();
                                form.lsp_edit_args = lsp.args.join(" ");
                                form.lsp_edit_triggers = lsp.trigger_characters.join(" ");
                            } else {
                                form.lsp_edit_command.clear();
                                form.lsp_edit_args.clear();
                                form.lsp_edit_triggers = ".".to_string();
                            }
                        }
                    }
                }

                if plugin.enabled
                    && plugin.manifest.lsp.is_some()
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Restart").size(10.5).color(t.text_primary),
                            )
                            .fill(t.bg_chrome),
                        )
                        .on_hover_text("Restart this extension's LSP server")
                        .clicked()
                {
                    *action = Some(PluginsPanelAction::RestartLsp(
                        plugin.manifest.id.clone(),
                    ));
                }

                if let Some(lsp) = &plugin.manifest.lsp
                    && !lsp.install.is_empty()
                {
                    let active_probe = match binary_status {
                        Some(LspBinaryStatus::Probed(p)) => Some(p),
                        _ => None,
                    };
                    let active_src = active_probe.and_then(|p| p.active_source(lsp.binary_source));
                    let active_ver = active_probe.and_then(|p| p.active_version(lsp.binary_source));
                    let update_ver = match (active_ver, upstream_status) {
                        (Some(inst), Some(LspUpstreamStatus::Latest(up)))
                            if is_newer_version(inst, &up.version) =>
                        {
                            Some(up.version.as_str())
                        }
                        _ => None,
                    };

                    if let Some(src) = active_src {
                        let color = if src == ResolvedBinarySource::Sandbox {
                            t.accent_green
                        } else {
                            t.text_muted
                        };
                        ui.label(RichText::new(src.label()).size(9.5).color(color));
                    }

                    if is_installing_lsp {
                        ui.label(
                            RichText::new("Installing...")
                                .size(10.5)
                                .color(t.accent_amber),
                        );
                    } else {
                        let plans = lsp.resolve_install_plans(&plugin.manifest.id, target_env);
                        if let Some(plan) = plans.iter().find(|p| p.recommended || p.available) {
                            let scope_prefix = if remote_connected { "Remote: " } else { "" };
                            let btn_label = if let Some(new_v) = update_ver {
                                format!("⬆ Update ({new_v})")
                            } else if active_src.is_some() && plan.scope == InstallScope::Sandbox {
                                "Sandbox Latest".to_string()
                            } else {
                                format!("Install ({})", plan.badge)
                            };
                            let highlight = is_failed || update_ver.is_some();
                            let fill = if update_ver.is_some() {
                                t.accent_green
                            } else if is_failed {
                                t.accent_blue
                            } else {
                                t.bg_chrome
                            };
                            let txt_color = if highlight {
                                t.text_on_accent
                            } else {
                                t.accent_cyan
                            };
                            let tip = format!(
                                "{scope_prefix}{}\nTarget: {}\n\nCommand:\n{}",
                                plan.label,
                                target_env.summary_label(),
                                plan.command
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(btn_label).size(10.5).color(txt_color),
                                    )
                                    .fill(fill),
                                )
                                .on_hover_text(tip)
                                .clicked()
                            {
                                *action = Some(PluginsPanelAction::InstallLspServer {
                                    plugin_id: plugin.manifest.id.clone(),
                                    plugin_name: plugin.manifest.name.clone(),
                                    command: plan.command.clone(),
                                    interactive: plan.interactive,
                                });
                            }
                        }
                    }
                }
            });

            // Inline companion `yare-lsp.toml` editor
            if form.lsp_edit_plugin_id.as_deref() == Some(plugin.manifest.id.as_str()) {
                ui.add_space(5.0);
                let field_w = ui.available_width().max(40.0);
                ui.label(
                    RichText::new("LSP Command (saved to yare-lsp.toml):")
                        .size(10.0)
                        .color(t.text_muted),
                );
                ui.add_sized(
                    Vec2::new(field_w, 20.0),
                    egui::TextEdit::singleline(&mut form.lsp_edit_command)
                        .hint_text("e.g. rust-analyzer / clangd / gopls")
                        .clip_text(true),
                );
                ui.label(
                    RichText::new("Args (space-separated):")
                        .size(10.0)
                        .color(t.text_muted),
                );
                ui.add_sized(
                    Vec2::new(field_w, 20.0),
                    egui::TextEdit::singleline(&mut form.lsp_edit_args)
                        .hint_text("e.g. --stdio")
                        .clip_text(true),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Save LSP").size(10.5).color(t.text_on_accent),
                            )
                            .fill(t.accent_blue),
                        )
                        .clicked()
                    {
                        let cmd = form.lsp_edit_command.trim().to_string();
                        let lsp_cfg = if cmd.is_empty() {
                            None
                        } else {
                            let existing = plugin.manifest.lsp.as_ref();
                            Some(PluginLspConfig {
                                command: cmd,
                                args: form
                                    .lsp_edit_args
                                    .split_whitespace()
                                    .map(String::from)
                                    .collect(),
                                version_args: existing
                                    .map(|l| l.version_args.clone())
                                    .unwrap_or_default(),
                                languages: existing
                                    .map(|l| l.languages.clone())
                                    .filter(|l| !l.is_empty())
                                    .unwrap_or_else(|| plugin.manifest.activation_languages.clone()),
                                fallback_commands: existing
                                    .map(|l| l.fallback_commands.clone())
                                    .unwrap_or_default(),
                                env: existing.map(|l| l.env.clone()).unwrap_or_default(),
                                extra_paths: existing
                                    .map(|l| l.extra_paths.clone())
                                    .unwrap_or_default(),
                                platform: existing.map(|l| l.platform.clone()).unwrap_or_default(),
                                initialization_options: existing
                                    .and_then(|l| l.initialization_options.clone()),
                                settings: existing.and_then(|l| l.settings.clone()),
                                trigger_characters: form
                                    .lsp_edit_triggers
                                    .split_whitespace()
                                    .map(String::from)
                                    .collect(),
                                root_markers: existing
                                    .map(|l| l.root_markers.clone())
                                    .unwrap_or_default(),
                                binary_source: existing
                                    .map(|l| l.binary_source)
                                    .unwrap_or_default(),
                                target_version: existing.and_then(|l| l.target_version.clone()),
                                auto_check_updates: existing
                                    .map(|l| l.auto_check_updates)
                                    .unwrap_or(true),
                                install: existing.map(|l| l.install.clone()).unwrap_or_default(),
                                install_hint: existing.and_then(|l| l.install_hint.clone()),
                            })
                        };
                        form.lsp_edit_plugin_id = None;
                        *action = Some(PluginsPanelAction::SaveExtensionLsp {
                            ext_root: plugin.root_dir.clone(),
                            plugin_id: plugin.manifest.id.clone(),
                            lsp: lsp_cfg.map(Box::new),
                        });
                    }
                    if plugin.manifest.lsp.is_some()
                        && ui
                            .button(RichText::new("Clear").size(10.5).color(t.accent_red))
                            .clicked()
                    {
                        form.lsp_edit_plugin_id = None;
                        *action = Some(PluginsPanelAction::SaveExtensionLsp {
                            ext_root: plugin.root_dir.clone(),
                            plugin_id: plugin.manifest.id.clone(),
                            lsp: None,
                        });
                    }
                });
            }
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_panel_keeps_sidebar_width_stable_across_installed_and_openvsx_tabs() {
        let ctx = egui::Context::default();
        let screen_rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let registry = PluginRegistry::default();
        let status = HashMap::new();
        let mut form = PluginFormState {
            active_tab: PluginsPanelTab::OpenVsx,
            openvsx_loaded_once: true,
            openvsx_total: 120,
            openvsx_results: vec![OpenVsxExtension {
                id: "publisher.very-long-extension-identifier-name".to_string(),
                namespace: "publisher".to_string(),
                name: "very-long-extension-identifier-name".to_string(),
                display_name: "Extremely Long VS Code Theme and Language Extension Name".to_string(),
                version: "2.4.1".to_string(),
                description: "Full TextMate grammar, color theme, and snippet bundle imported directly from OpenVSX without any hardcoding.".to_string(),
                download_count: 1_420_000,
                verified: true,
                download_url: "https://open-vsx.org/api/demo.vsix".to_string(),
            }],
            ..Default::default()
        };

        let target_env = TargetEnvironment::local_current();
        let installing_lsp = HashSet::new();
        let binary_status = HashMap::new();
        let upstream_status = HashMap::new();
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
                                &binary_status,
                                &upstream_status,
                                None,
                                Some(Path::new("/home/dev/.config/yare/plugins")),
                                true,
                                &target_env,
                                &installing_lsp,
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
