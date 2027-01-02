use egui::{
    Color32, PointerButton, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, Vec2,
    ViewportCommand,
};
use yare_remote::ConnectionInfo;

use crate::ui::theme;

pub enum TopBarAction {
    NewUntitledFile,
    OpenLocalFile,
    OpenLocalFolder,
    AddWorkspaceFolder,
    OpenCurrentFileAsWorkspace,
    OpenRecentWorkspace(String),
    ClearRecentWorkspaces,
    CloseWorkspace,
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
    workspace_title: Option<&str>,
    has_local_workspace: bool,
    recent_workspaces: &[String],
    can_open_file_as_workspace: bool,
    has_dirty_active: bool,
    has_active_tab: bool,
    sidebar_visible: bool,
    terminal_visible: bool,
    wrap_lines: bool,
) -> Option<TopBarAction> {
    let mut action = None;
    let bar_rect = ui.max_rect();
    let is_maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));

    // Register title-bar background drag / double-click FIRST so menus, pills, layout icons, and
    // window control buttons rendered afterwards always take pointer priority.
    let drag_resp = ui.interact(
        bar_rect,
        ui.scope_id().with("yare_titlebar_drag"),
        Sense::click_and_drag(),
    );

    let mut left_end_x = bar_rect.min.x + 8.0;
    let mut right_start_x = bar_rect.max.x;

    // 1. Left group: monogram + File / Edit / View / Remote menus
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(bar_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(4.0);

            // Crisp monogram badge
            let (logo_rect, _) = ui.allocate_exact_size(Vec2::new(20.0, 19.0), Sense::hover());
            ui.painter()
                .rect_filled(logo_rect, 3.0, theme::accent_blue());
            ui.painter().text(
                logo_rect.center(),
                egui::Align2::CENTER_CENTER,
                "Y",
                egui::FontId::proportional(12.0),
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
                    if menu_item(ui, "Open Folder as Workspace...", "Ctrl+Shift+O", true) {
                        action = Some(TopBarAction::OpenLocalFolder);
                        ui.close();
                    }
                    if menu_item(ui, "Add Folder to Workspace...", "", has_local_workspace) {
                        action = Some(TopBarAction::AddWorkspaceFolder);
                        ui.close();
                    }
                    if menu_item(
                        ui,
                        "Open Current File's Project as Workspace",
                        "",
                        can_open_file_as_workspace,
                    ) {
                        action = Some(TopBarAction::OpenCurrentFileAsWorkspace);
                        ui.close();
                    }
                    if !recent_workspaces.is_empty() {
                        ui.menu_button(
                            RichText::new("Open Recent Workspace")
                                .size(12.0)
                                .color(theme::text_primary()),
                            |ui| {
                                ui.set_min_width(240.0);
                                for ws in recent_workspaces {
                                    let short = std::path::Path::new(ws)
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or(ws.as_str());
                                    if ui
                                        .button(
                                            RichText::new(format!("{short}  —  {ws}"))
                                                .size(11.5)
                                                .color(theme::text_primary()),
                                        )
                                        .clicked()
                                    {
                                        action = Some(TopBarAction::OpenRecentWorkspace(ws.clone()));
                                        ui.close();
                                    }
                                }
                                ui.separator();
                                if ui
                                    .button(
                                        RichText::new("Clear Recent Workspaces")
                                            .size(11.5)
                                            .color(theme::text_muted()),
                                    )
                                    .clicked()
                                {
                                    action = Some(TopBarAction::ClearRecentWorkspaces);
                                    ui.close();
                                }
                            },
                        );
                    }
                    if menu_item(ui, "Close Workspace", "", has_local_workspace) {
                        action = Some(TopBarAction::CloseWorkspace);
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
                RichText::new("Remote")
                    .size(12.5)
                    .color(theme::text_primary()),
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

            left_end_x = ui.cursor().min.x;
        },
    );

    // 2. Right group: native-proportioned window controls + layout toggles + Run / Save
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(bar_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let bar_h = bar_rect.height().max(28.0);

            // Close (flush top-right for Fitts's Law)
            if window_control_button(ui, bar_h, "Close", true, draw_close_icon) {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            // Maximize / Restore
            if window_control_button(
                ui,
                bar_h,
                if is_maximized { "Restore" } else { "Maximize" },
                false,
                if is_maximized {
                    draw_restore_icon
                } else {
                    draw_maximize_icon
                },
            ) {
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
            }
            // Minimize
            if window_control_button(ui, bar_h, "Minimize", false, draw_minimize_icon) {
                ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
            }

            // Hairline divider separating window controls from workbench layout toggles
            ui.add_space(6.0);
            let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 14.0), Sense::hover());
            ui.painter().line_segment(
                [sep_rect.center_top(), sep_rect.center_bottom()],
                Stroke::new(1.0, theme::border_strong()),
            );
            ui.add_space(6.0);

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

            right_start_x = ui.cursor().max.x;
        },
    );

    // 3. Truly centered VS Code-style workspace / remote command pill
    let avail_center_w = (right_start_x - left_end_x - 24.0).max(0.0);
    if avail_center_w >= 140.0 {
        let center_label = if let Some(info) = connection {
            format!("{}  ({}@{})", info.label, info.username, info.host)
        } else if connecting {
            "Connecting to remote host...".to_string()
        } else if let Some(folder) = workspace_title {
            format!("{folder}  —  yare")
        } else {
            "yare  —  Local & Remote Code Editor".to_string()
        };

        let pill_w = avail_center_w.min(400.0);
        let ideal_left = (bar_rect.center().x - pill_w * 0.5)
            .clamp(left_end_x + 12.0, right_start_x - 12.0 - pill_w);
        let pill_rect = Rect::from_min_size(
            Pos2::new(ideal_left, bar_rect.center().y - 11.0),
            Vec2::new(pill_w, 22.0),
        );

        ui.scope_builder(UiBuilder::new().max_rect(pill_rect), |ui| {
            let pill_btn = egui::Button::new(
                RichText::new(center_label)
                    .size(12.0)
                    .color(theme::text_secondary()),
            )
            .fill(theme::bg_elevated())
            .stroke(Stroke::new(1.0, theme::border_strong()))
            .corner_radius(egui::CornerRadius::same(4));
            if ui
                .add_sized(pill_rect.size(), pill_btn)
                .on_hover_text("Click to connect or switch Remote SSH / Relay host")
                .clicked()
            {
                action = Some(TopBarAction::OpenConnectModal);
            }
        });
    }

    // Native window drag & double-click maximize on empty title-bar space
    if drag_resp.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    } else if drag_resp.double_clicked_by(PointerButton::Primary) {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
    }

    // Crisp bottom hairline border separating title bar from workspace
    ui.painter().line_segment(
        [bar_rect.left_bottom(), bar_rect.right_bottom()],
        Stroke::new(1.0, theme::border_subtle()),
    );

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

fn window_control_button(
    ui: &mut egui::Ui,
    height: f32,
    tooltip: &str,
    is_close: bool,
    draw: fn(&egui::Painter, Pos2, Color32),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0, height), Sense::click());
    let hovered = resp.hovered();
    let fg = if hovered && is_close {
        ui.painter()
            .rect_filled(rect, 0.0, Color32::from_rgb(0xE8, 0x11, 0x23));
        Color32::WHITE
    } else {
        if hovered {
            ui.painter().rect_filled(rect, 0.0, theme::bg_hover());
        }
        if hovered {
            theme::text_bright()
        } else {
            theme::text_secondary()
        }
    };
    draw(ui.painter(), rect.center(), fg);
    resp.on_hover_text(tooltip).clicked()
}

fn draw_minimize_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    painter.line_segment(
        [Pos2::new(c.x - 5.0, c.y + 0.5), Pos2::new(c.x + 5.0, c.y + 0.5)],
        Stroke::new(1.2, color),
    );
}

fn draw_maximize_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let r = Rect::from_center_size(c, Vec2::splat(9.5));
    painter.rect_stroke(r, 0.5, Stroke::new(1.15, color), StrokeKind::Inside);
}

fn draw_restore_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.15, color);
    let front = Rect::from_center_size(Pos2::new(c.x - 1.2, c.y + 1.2), Vec2::splat(8.0));
    painter.rect_stroke(front, 0.5, stroke, StrokeKind::Inside);
    // Back upper-right L-frame
    let back_left = front.min.x + 2.2;
    let back_top = front.min.y - 2.2;
    let back_right = front.max.x + 2.2;
    let back_bottom = front.max.y - 2.2;
    painter.line_segment([Pos2::new(back_left, front.min.y), Pos2::new(back_left, back_top)], stroke);
    painter.line_segment([Pos2::new(back_left, back_top), Pos2::new(back_right, back_top)], stroke);
    painter.line_segment([Pos2::new(back_right, back_top), Pos2::new(back_right, back_bottom)], stroke);
    painter.line_segment([Pos2::new(back_right, back_bottom), Pos2::new(front.max.x, back_bottom)], stroke);
}

fn draw_close_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.25, color);
    let d = 4.5;
    painter.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], stroke);
    painter.line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_bar(ctx: &egui::Context, raw: egui::RawInput) -> Vec<ViewportCommand> {
        let mut out = ctx.run_ui(raw, |ui| {
            egui::Panel::top("test_yare_top_bar")
                .exact_size(32.0)
                .frame(egui::Frame::new().inner_margin(egui::Margin::ZERO))
                .show(ui, |ui| {
                    show_top_bar(
                        ui,
                        None,
                        false,
                        None,
                        false,
                        &[],
                        false,
                        false,
                        false,
                        true,
                        false,
                        false,
                    );
                });
        });
        out.textures_delta.clear();
        out.viewport_output
            .values()
            .flat_map(|vo| vo.commands.iter().cloned())
            .collect()
    }

    #[test]
    fn frameless_top_bar_routes_window_buttons_and_empty_space_drag_cleanly() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0));

        // Warm-up layout frame
        let _ = render_bar(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
        );

        // 1. Click Close button at far top-right (x=1180, y=16) -> ViewportCommand::Close (no StartDrag)
        let close_pos = Pos2::new(1180.0, 16.0);
        let _ = render_bar(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(close_pos),
                    egui::Event::PointerButton {
                        pos: close_pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        let cmds = render_bar(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerButton {
                    pos: close_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );
        assert!(
            cmds.iter().any(|c| matches!(c, ViewportCommand::Close)),
            "expected ViewportCommand::Close, got {cmds:?}"
        );
        assert!(
            !cmds.iter().any(|c| matches!(c, ViewportCommand::StartDrag)),
            "clicking Close must not start window drag: {cmds:?}"
        );

        // 2. Drag empty space between left menus and centered pill (x=310, y=16) -> StartDrag
        let gap_start = Pos2::new(310.0, 16.0);
        let gap_drag = Pos2::new(330.0, 16.0);
        let _ = render_bar(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(gap_start),
                    egui::Event::PointerButton {
                        pos: gap_start,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        let drag_cmds = render_bar(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(gap_drag)],
                ..Default::default()
            },
        );
        assert!(
            drag_cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::StartDrag)),
            "expected ViewportCommand::StartDrag on empty titlebar drag, got {drag_cmds:?}"
        );
    }
}
