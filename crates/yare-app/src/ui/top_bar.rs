use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use yare_remote::ConnectionInfo;

use crate::ui::theme;

pub enum TopBarAction {
    NewUntitledFile,
    OpenLocalFile,
    OpenLocalFolder,
    SaveActiveTab,
    SaveAsActiveTab,
    CloseActiveTab,
    ToggleFind,
    ToggleReplace,
    LspTriggerCompletion,
    LspHover,
    LspGotoDefinition,
    LspFormatDocument,
    ToggleSidebar,
    ToggleTerminal,
    ToggleWordWrap,
    OpenNewTerminal,
    OpenQuickRun,
    OpenConnectModal,
    Disconnect,
    ZoomIn,
    ZoomOut,
}

#[allow(clippy::too_many_arguments)]
pub fn show_top_bar(
    ui: &mut egui::Ui,
    connection: Option<&ConnectionInfo>,
    connecting: bool,
    local_root_name: Option<&str>,
    has_dirty_active: bool,
    has_active_tab: bool,
    sidebar_visible: bool,
    terminal_visible: bool,
    wrap_lines: bool,
) -> Option<TopBarAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;

        // Crisp monogram badge
        let (logo_rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::hover());
        ui.painter()
            .rect_filled(logo_rect, 3.0, theme::accent_blue());
        ui.painter().text(
            logo_rect.center(),
            egui::Align2::CENTER_CENTER,
            "Y",
            egui::FontId::proportional(12.5),
            theme::text_on_accent(),
        );
        ui.add_space(4.0);

        // Classic VS Code top menu bar
        ui.menu_button(
            RichText::new("File").size(12.5).color(theme::text_primary()),
            |ui| {
                ui.set_min_width(210.0);
                if menu_item(ui, "New Text File", "Ctrl+N", true) {
                    action = Some(TopBarAction::NewUntitledFile);
                    ui.close();
                }
                ui.separator();
                if menu_item(ui, "Open File...", "Ctrl+O", true) {
                    action = Some(TopBarAction::OpenLocalFile);
                    ui.close();
                }
                if menu_item(ui, "Open Folder...", "Ctrl+Shift+O", true) {
                    action = Some(TopBarAction::OpenLocalFolder);
                    ui.close();
                }
                ui.separator();
                if menu_item(ui, "Save", "Ctrl+S", has_active_tab) {
                    action = Some(TopBarAction::SaveActiveTab);
                    ui.close();
                }
                if menu_item(ui, "Save As...", "Ctrl+Shift+S", has_active_tab) {
                    action = Some(TopBarAction::SaveAsActiveTab);
                    ui.close();
                }
                ui.separator();
                if menu_item(ui, "Close Editor", "Ctrl+W", has_active_tab) {
                    action = Some(TopBarAction::CloseActiveTab);
                    ui.close();
                }
            },
        );

        ui.menu_button(
            RichText::new("Edit").size(12.5).color(theme::text_primary()),
            |ui| {
                ui.set_min_width(190.0);
                if menu_item(ui, "Find", "Ctrl+F", has_active_tab) {
                    action = Some(TopBarAction::ToggleFind);
                    ui.close();
                }
                if menu_item(ui, "Replace", "Ctrl+H", has_active_tab) {
                    action = Some(TopBarAction::ToggleReplace);
                    ui.close();
                }
                ui.separator();
                if menu_item(ui, "Trigger Suggest", "Ctrl+Space", has_active_tab) {
                    action = Some(TopBarAction::LspTriggerCompletion);
                    ui.close();
                }
                if menu_item(ui, "Show Hover Info", "Ctrl+K", has_active_tab) {
                    action = Some(TopBarAction::LspHover);
                    ui.close();
                }
                if menu_item(ui, "Go to Definition", "F12", has_active_tab) {
                    action = Some(TopBarAction::LspGotoDefinition);
                    ui.close();
                }
                if menu_item(ui, "Format Document", "Shift+Alt+F", has_active_tab) {
                    action = Some(TopBarAction::LspFormatDocument);
                    ui.close();
                }
            },
        );

        ui.menu_button(
            RichText::new("View").size(12.5).color(theme::text_primary()),
            |ui| {
                ui.set_min_width(210.0);
                if menu_item(
                    ui,
                    if sidebar_visible {
                        "Hide Side Bar"
                    } else {
                        "Show Side Bar"
                    },
                    "Ctrl+B",
                    true,
                ) {
                    action = Some(TopBarAction::ToggleSidebar);
                    ui.close();
                }
                if menu_item(
                    ui,
                    if terminal_visible {
                        "Hide Terminal Panel"
                    } else {
                        "Show Terminal Panel"
                    },
                    "Ctrl+`",
                    true,
                ) {
                    action = Some(TopBarAction::ToggleTerminal);
                    ui.close();
                }
                ui.separator();
                if menu_item(
                    ui,
                    if wrap_lines {
                        "Disable Word Wrap"
                    } else {
                        "Enable Word Wrap"
                    },
                    "Alt+Z",
                    true,
                ) {
                    action = Some(TopBarAction::ToggleWordWrap);
                    ui.close();
                }
                ui.separator();
                if menu_item(ui, "Zoom In", "Ctrl+Wheel Up", true) {
                    action = Some(TopBarAction::ZoomIn);
                    ui.close();
                }
                if menu_item(ui, "Zoom Out", "Ctrl+Wheel Down", true) {
                    action = Some(TopBarAction::ZoomOut);
                    ui.close();
                }
            },
        );

        ui.menu_button(
            RichText::new("Remote").size(12.5).color(theme::text_primary()),
            |ui| {
                ui.set_min_width(230.0);
                if menu_item(
                    ui,
                    if connection.is_some() {
                        "Switch Remote Host..."
                    } else {
                        "Connect SSH / Relay Host..."
                    },
                    "",
                    !connecting,
                ) {
                    action = Some(TopBarAction::OpenConnectModal);
                    ui.close();
                }
                if menu_item(ui, "New Remote Shell", "", connection.is_some()) {
                    action = Some(TopBarAction::OpenNewTerminal);
                    ui.close();
                }
                if menu_item(ui, "Quick Run on Remote...", "F5", connection.is_some()) {
                    action = Some(TopBarAction::OpenQuickRun);
                    ui.close();
                }
                if connection.is_some() {
                    ui.separator();
                    if ui
                        .button(RichText::new("Disconnect Remote").color(theme::accent_red()))
                        .clicked()
                    {
                        action = Some(TopBarAction::Disconnect);
                        ui.close();
                    }
                }
            },
        );

        ui.add_space(12.0);

        // Center VS Code-style workspace / connection command pill
        let center_label = if let Some(info) = connection {
            format!("{}  ({}@{})", info.label, info.username, info.host)
        } else if connecting {
            "Connecting to remote host...".to_string()
        } else if let Some(folder) = local_root_name {
            format!("{folder}  —  yare")
        } else {
            "yare  —  Local & Remote Code Editor".to_string()
        };

        let pill_w = (ui.available_width() - 180.0).clamp(180.0, 420.0);
        let pill_btn = egui::Button::new(
            RichText::new(center_label)
                .size(12.0)
                .color(theme::text_secondary()),
        )
        .fill(theme::bg_elevated())
        .stroke(Stroke::new(1.0, theme::border_strong()))
        .corner_radius(egui::CornerRadius::same(4));
        if ui
            .add_sized(Vec2::new(pill_w, 22.0), pill_btn)
            .on_hover_text("Click to connect or switch Remote SSH / Relay host")
            .clicked()
        {
            action = Some(TopBarAction::OpenConnectModal);
        }

        // Right layout toggles + dirty Save indicator
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            if layout_toggle_icon(
                ui,
                terminal_visible,
                "Toggle Bottom Panel (Ctrl+`)",
                draw_panel_bottom_icon,
            ) {
                action = Some(TopBarAction::ToggleTerminal);
            }
            if layout_toggle_icon(
                ui,
                sidebar_visible,
                "Toggle Primary Side Bar (Ctrl+B)",
                draw_sidebar_left_icon,
            ) {
                action = Some(TopBarAction::ToggleSidebar);
            }

            if connection.is_some() {
                ui.add_space(4.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Run")
                                .size(11.5)
                                .color(theme::accent_green()),
                        )
                        .frame(false),
                    )
                    .on_hover_text("Quick Run on Remote Host (F5)")
                    .clicked()
                {
                    action = Some(TopBarAction::OpenQuickRun);
                }
            }

            if has_dirty_active {
                ui.add_space(4.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Save ●")
                                .size(11.5)
                                .color(theme::accent_amber()),
                        )
                        .frame(false),
                    )
                    .on_hover_text("Save Active File (Ctrl+S)")
                    .clicked()
                {
                    action = Some(TopBarAction::SaveActiveTab);
                }
            }
        });
    });

    action
}

fn menu_item(ui: &mut egui::Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let mut clicked = false;
    ui.add_enabled_ui(enabled, |ui| {
        let row_h = 22.0;
        let w = ui.available_width().max(180.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::click());
        if resp.hovered() && enabled {
            ui.painter()
                .rect_filled(rect, 3.0, theme::bg_list_active());
        }
        let fg = if !enabled {
            theme::text_muted()
        } else if resp.hovered() {
            theme::text_bright()
        } else {
            theme::text_primary()
        };
        ui.painter().text(
            Pos2::new(rect.min.x + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            fg,
        );
        if !shortcut.is_empty() {
            ui.painter().text(
                Pos2::new(rect.max.x - 8.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                shortcut,
                egui::FontId::proportional(11.0),
                if resp.hovered() && enabled {
                    theme::text_primary()
                } else {
                    theme::text_muted()
                },
            );
        }
        clicked = resp.clicked();
    });
    clicked
}

fn layout_toggle_icon(
    ui: &mut egui::Ui,
    active: bool,
    tooltip: &str,
    draw: fn(&egui::Painter, Rect, Color32, bool),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 3.0, theme::bg_hover());
    }
    let color = if active || resp.hovered() {
        theme::text_primary()
    } else {
        theme::text_muted()
    };
    draw(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::new(15.0, 13.0)),
        color,
        active,
    );
    resp.on_hover_text(tooltip).clicked()
}

fn draw_sidebar_left_icon(painter: &egui::Painter, r: Rect, color: Color32, active: bool) {
    painter.rect_stroke(r, 1.5, Stroke::new(1.2, color), StrokeKind::Inside);
    let split_x = r.min.x + 5.0;
    if active {
        painter.rect_filled(
            Rect::from_min_max(r.min + Vec2::splat(1.0), Pos2::new(split_x, r.max.y - 1.0)),
            0.0,
            color,
        );
    } else {
        painter.line_segment(
            [Pos2::new(split_x, r.min.y), Pos2::new(split_x, r.max.y)],
            Stroke::new(1.2, color),
        );
    }
}

fn draw_panel_bottom_icon(painter: &egui::Painter, r: Rect, color: Color32, active: bool) {
    painter.rect_stroke(r, 1.5, Stroke::new(1.2, color), StrokeKind::Inside);
    let split_y = r.max.y - 4.5;
    if active {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(r.min.x + 1.0, split_y),
                r.max - Vec2::splat(1.0),
            ),
            0.0,
            color,
        );
    } else {
        painter.line_segment(
            [Pos2::new(r.min.x, split_y), Pos2::new(r.max.x, split_y)],
            Stroke::new(1.2, color),
        );
    }
}
