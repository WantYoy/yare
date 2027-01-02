use egui::{Align2, Color32, RichText, Window};
use yare_plugin::ResolvedTask;
use yare_remote::{QuickRunPreset, parent_remote_path};

use crate::state::QuickRunState;
use crate::ui::theme;

/// Expand `{file}`, `{dir}`, and `{root}` template variables for remote execution.
pub fn expand_run_template(
    template: &str,
    active_file: Option<&str>,
    root_dir: &str,
) -> String {
    let file = active_file.unwrap_or("");
    let dir = active_file
        .map(parent_remote_path)
        .unwrap_or_else(|| root_dir.to_string());
    template
        .replace("{file}", file)
        .replace("{dir}", &dir)
        .replace("{root}", root_dir)
}

pub enum QuickRunAction {
    RunCommand(String),
}

pub fn show_quick_run_modal(
    ctx: &egui::Context,
    state: &mut QuickRunState,
    plugin_tasks: &[ResolvedTask],
    presets: &[QuickRunPreset],
    active_file: Option<&str>,
    root_dir: &str,
) -> Option<QuickRunAction> {
    if !state.open {
        return None;
    }

    let mut action = None;
    let mut keep_open = state.open;

    Window::new("Quick Run on Remote Host")
        .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 68.0))
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(580.0, 360.0))
        .open(&mut keep_open)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(
                    "Commands run directly inside the remote host PTY (zero local build cache).",
                )
                .size(12.0)
                .color(theme::text_secondary()),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                let edit = ui.add_sized(
                    egui::vec2(470.0, 26.0),
                    egui::TextEdit::singleline(&mut state.custom_command)
                        .hint_text("Enter remote command... (supports {file}, {dir}, {root})"),
                );
                if state.request_focus {
                    edit.request_focus();
                    state.request_focus = false;
                }
                let enter_pressed =
                    edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Run").clicked() || enter_pressed)
                    && !state.custom_command.trim().is_empty()
                {
                    let expanded = expand_run_template(
                        state.custom_command.trim(),
                        active_file,
                        root_dir,
                    );
                    action = Some(QuickRunAction::RunCommand(expanded));
                    state.open = false;
                }
            });

            if let Some(f) = active_file {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Active file: {f}"))
                        .size(11.5)
                        .color(theme::text_muted()),
                );
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .max_height(230.0)
                .show(ui, |ui| {
                    if !plugin_tasks.is_empty() {
                        ui.label(
                            RichText::new("Plugin Tasks")
                                .strong()
                                .size(12.0)
                                .color(theme::text_secondary()),
                        );
                        ui.add_space(4.0);
                        for task in plugin_tasks {
                            let expanded =
                                expand_run_template(&task.command, active_file, root_dir);
                            ui.horizontal(|ui| {
                                let btn = ui.add_sized(
                                    egui::vec2(160.0, 24.0),
                                    egui::Button::new(&task.name),
                                );
                                let btn = if !task.description.is_empty() {
                                    btn.on_hover_text(format!(
                                        "{}\n[{}]",
                                        task.description, task.plugin_name
                                    ))
                                } else {
                                    btn.on_hover_text(&task.plugin_name)
                                };
                                if btn.clicked() {
                                    action = Some(QuickRunAction::RunCommand(expanded.clone()));
                                    state.open = false;
                                }
                                ui.label(
                                    RichText::new(expanded)
                                        .monospace()
                                        .size(12.0)
                                        .color(Color32::from_rgb(0xA9, 0xB1, 0xD6)),
                                );
                            });
                        }
                    }

                    if !presets.is_empty() {
                        if !plugin_tasks.is_empty() {
                            ui.add_space(8.0);
                        }
                        ui.label(
                            RichText::new("User Presets")
                                .strong()
                                .size(12.0)
                                .color(theme::text_secondary()),
                        );
                        ui.add_space(4.0);
                        for preset in presets {
                            let expanded =
                                expand_run_template(&preset.command, active_file, root_dir);
                            ui.horizontal(|ui| {
                                if ui
                                    .add_sized(
                                        egui::vec2(160.0, 24.0),
                                        egui::Button::new(&preset.name),
                                    )
                                    .clicked()
                                {
                                    action = Some(QuickRunAction::RunCommand(expanded.clone()));
                                    state.open = false;
                                }
                                ui.label(
                                    RichText::new(expanded)
                                        .monospace()
                                        .size(12.0)
                                        .color(Color32::from_rgb(0xA9, 0xB1, 0xD6)),
                                );
                            });
                        }
                    }

                    if plugin_tasks.is_empty() && presets.is_empty() {
                        ui.label(
                            RichText::new(
                                "No tasks yet. Install a language `.yare` plugin declaring `[[tasks]]`, or add `[[quick_run]]` presets to config.toml.",
                            )
                            .size(11.5)
                            .color(theme::text_muted()),
                        );
                    }
                });
        });

    if !keep_open {
        state.open = false;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.open = false;
    }

    action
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
