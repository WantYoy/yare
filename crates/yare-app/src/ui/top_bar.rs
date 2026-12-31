use egui::{Color32, RichText, Stroke};
use yare_remote::ConnectionInfo;

use crate::ui::theme;

pub enum TopBarAction {
    OpenConnectModal,
    Disconnect,
    SaveActiveTab,
    OpenQuickRun,
    ToggleTerminal,
    OpenNewTerminal,
    ToggleSidebar,
    ToggleFind,
    ZoomIn,
    ZoomOut,
}

#[allow(clippy::too_many_arguments)]
pub fn show_top_bar(
    ui: &mut egui::Ui,
    connection: Option<&ConnectionInfo>,
    connecting: bool,
    has_dirty_active: bool,
    has_active_tab: bool,
    sidebar_visible: bool,
    terminal_visible: bool,
    font_size: f32,
) -> Option<TopBarAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;

        // Brand mark
        ui.label(
            RichText::new("yare")
                .strong()
                .size(16.0)
                .color(theme::ACCENT_BLUE),
        );

        ui.separator();

        // Connection status pill
        match connection {
            Some(info) => {
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(10, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, theme::ACCENT_GREEN);
                            ui.label(
                                RichText::new(format!(
                                    "{} ({}@{}:{})",
                                    info.label, info.username, info.host, info.port
                                ))
                                .size(12.5)
                                .color(theme::TEXT_PRIMARY),
                            );
                        });
                    });

                if ui.button("Switch Host").clicked() {
                    action = Some(TopBarAction::OpenConnectModal);
                }
                if ui.button("Disconnect").clicked() {
                    action = Some(TopBarAction::Disconnect);
                }
            }
            None => {
                let status_label = if connecting {
                    "Connecting..."
                } else {
                    "Not Connected"
                };
                let dot_color = if connecting {
                    theme::ACCENT_AMBER
                } else {
                    theme::TEXT_MUTED
                };
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(10, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, dot_color);
                            ui.label(
                                RichText::new(status_label)
                                    .size(12.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });
                    });

                if ui
                    .add_enabled(
                        !connecting,
                        egui::Button::new(
                            RichText::new("Connect SSH...").color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(0x36, 0x52, 0x8F)),
                    )
                    .clicked()
                {
                    action = Some(TopBarAction::OpenConnectModal);
                }
            }
        }

        ui.separator();

        // Editor & Remote actions
        let save_label = if has_dirty_active {
            "Save* (Ctrl+S)"
        } else {
            "Save"
        };
        if ui
            .add_enabled(has_active_tab, egui::Button::new(save_label))
            .clicked()
        {
            action = Some(TopBarAction::SaveActiveTab);
        }

        if ui
            .add_enabled(has_active_tab, egui::Button::new("Find"))
            .on_hover_text("Find / Replace (Ctrl+F / Ctrl+H)")
            .clicked()
        {
            action = Some(TopBarAction::ToggleFind);
        }

        if ui
            .add_enabled(
                connection.is_some(),
                egui::Button::new(
                    RichText::new("Run (F5)").color(if connection.is_some() {
                        theme::ACCENT_GREEN
                    } else {
                        theme::TEXT_MUTED
                    }),
                ),
            )
            .on_hover_text("Quick Run command on remote host (Ctrl+Shift+R / F5)")
            .clicked()
        {
            action = Some(TopBarAction::OpenQuickRun);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let term_label = if terminal_visible {
                "Terminal [On]"
            } else {
                "Terminal"
            };
            if ui
                .button(term_label)
                .on_hover_text("Toggle Remote Terminal (Ctrl+`)")
                .clicked()
            {
                action = Some(TopBarAction::ToggleTerminal);
            }

            if connection.is_some() && ui.button("+ Shell").clicked() {
                action = Some(TopBarAction::OpenNewTerminal);
            }

            let tree_label = if sidebar_visible {
                "Files [On]"
            } else {
                "Files"
            };
            if ui.button(tree_label).clicked() {
                action = Some(TopBarAction::ToggleSidebar);
            }

            ui.separator();
            if ui.button("+").on_hover_text("Increase font size").clicked() {
                action = Some(TopBarAction::ZoomIn);
            }
            ui.label(
                RichText::new(format!("{:.0}px", font_size))
                    .size(11.5)
                    .color(theme::TEXT_SECONDARY),
            );
            if ui.button("-").on_hover_text("Decrease font size").clicked() {
                action = Some(TopBarAction::ZoomOut);
            }
        });
    });

    action
}
