use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::state::SidebarView;
use crate::ui::theme;

pub enum ActivityBarAction {
    ToggleExplorer,
    OpenSearch,
    TogglePlugins,
    OpenRemoteModal,
    OpenQuickRun,
    ToggleTerminal,
    ToggleSettings,
}

#[allow(clippy::too_many_arguments)]
pub fn show_activity_bar(
    ui: &mut egui::Ui,
    sidebar_visible: bool,
    sidebar_view: SidebarView,
    find_open: bool,
    remote_connected: bool,
    remote_connecting: bool,
    terminal_visible: bool,
    settings_open: bool,
    lsp_update_count: usize,
) -> Option<ActivityBarAction> {
    let mut action = None;

    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(4.0);

        if activity_icon_button(
            ui,
            sidebar_visible && sidebar_view == SidebarView::Explorer,
            "Explorer (Ctrl+B)",
            None,
            draw_explorer_icon,
        ) {
            action = Some(ActivityBarAction::ToggleExplorer);
        }

        if activity_icon_button(
            ui,
            find_open,
            "Search in File (Ctrl+F)",
            None,
            draw_search_icon,
        ) {
            action = Some(ActivityBarAction::OpenSearch);
        }

        let ext_tooltip = if lsp_update_count > 0 {
            format!(
                "Extensions & LSP Plugins (Ctrl+Shift+X) — {lsp_update_count} LSP update(s) available"
            )
        } else {
            "Extensions & LSP Plugins (Ctrl+Shift+X)".to_string()
        };
        let ext_badge = if lsp_update_count > 0 {
            Some(theme::accent_amber())
        } else {
            None
        };
        if activity_icon_button(
            ui,
            sidebar_visible && sidebar_view == SidebarView::Plugins,
            &ext_tooltip,
            ext_badge,
            draw_extensions_icon,
        ) {
            action = Some(ActivityBarAction::TogglePlugins);
        }

        let remote_badge = if remote_connected {
            Some(theme::accent_remote())
        } else if remote_connecting {
            Some(theme::accent_amber())
        } else {
            None
        };
        if activity_icon_button(
            ui,
            remote_connected,
            if remote_connected {
                "Remote Connected — Switch / Manage Host"
            } else {
                "Remote Explorer — Connect SSH / Relay Tunnel"
            },
            remote_badge,
            draw_remote_icon,
        ) {
            action = Some(ActivityBarAction::OpenRemoteModal);
        }

        if activity_icon_button(
            ui,
            false,
            "Run Command on Remote Host (F5)",
            None,
            draw_run_icon,
        ) {
            action = Some(ActivityBarAction::OpenQuickRun);
        }

        // Push bottom utility icons (Terminal + Settings) to the bottom of the Activity Bar
        let bottom_height = 96.0;
        let spacer = (ui.available_height() - bottom_height).max(8.0);
        ui.add_space(spacer);

        if activity_icon_button(
            ui,
            terminal_visible,
            "Toggle Remote Terminal (Ctrl+`)",
            None,
            draw_terminal_icon,
        ) {
            action = Some(ActivityBarAction::ToggleTerminal);
        }

        if activity_icon_button(
            ui,
            settings_open,
            "Editor Settings (Font, Wrap, Indentation)",
            None,
            draw_settings_icon,
        ) {
            action = Some(ActivityBarAction::ToggleSettings);
        }
    });

    action
}

fn activity_icon_button(
    ui: &mut egui::Ui,
    active: bool,
    tooltip: &str,
    badge_dot: Option<Color32>,
    draw_icon: fn(&egui::Painter, Rect, Color32),
) -> bool {
    let size = Vec2::new(46.0, 44.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();

    let painter = ui.painter();
    if active {
        // Signature VS Code 2px left active indicator bar
        let bar = Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height()));
        painter.rect_filled(bar, 0.0, theme::accent_blue());
    }
    if hovered {
        painter.rect_filled(rect.shrink2(Vec2::new(2.0, 1.0)), 3.0, theme::bg_hover());
    }

    let icon_color = if active || hovered {
        theme::text_bright()
    } else {
        theme::text_muted()
    };

    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(20.0));
    draw_icon(painter, icon_rect, icon_color);

    if let Some(dot_color) = badge_dot {
        let dot_center = Pos2::new(rect.max.x - 11.0, rect.max.y - 11.0);
        painter.circle_filled(dot_center, 4.5, theme::bg_chrome());
        painter.circle_filled(dot_center, 3.2, dot_color);
    }

    response.on_hover_text(tooltip).clicked()
}

fn draw_explorer_icon(painter: &egui::Painter, r: Rect, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    // Back sheet
    let back = Rect::from_min_max(
        Pos2::new(r.min.x + 2.0, r.min.y + 1.0),
        Pos2::new(r.max.x - 5.0, r.max.y - 4.0),
    );
    painter.rect_stroke(back, 1.5, stroke, StrokeKind::Inside);
    // Front sheet
    let front = Rect::from_min_max(
        Pos2::new(r.min.x + 6.0, r.min.y + 5.0),
        Pos2::new(r.max.x - 1.0, r.max.y),
    );
    painter.rect_filled(front, 1.5, theme::bg_chrome());
    painter.rect_stroke(front, 1.5, stroke, StrokeKind::Inside);
    // Subtle text lines on front sheet
    let y1 = front.min.y + 5.0;
    let y2 = front.min.y + 9.0;
    painter.line_segment(
        [Pos2::new(front.min.x + 3.0, y1), Pos2::new(front.max.x - 3.0, y1)],
        Stroke::new(1.2, color),
    );
    painter.line_segment(
        [Pos2::new(front.min.x + 3.0, y2), Pos2::new(front.max.x - 5.0, y2)],
        Stroke::new(1.2, color),
    );
}

fn draw_search_icon(painter: &egui::Painter, r: Rect, color: Color32) {
    let stroke = Stroke::new(1.6, color);
    let center = Pos2::new(r.min.x + 8.5, r.min.y + 8.5);
    painter.circle_stroke(center, 6.2, stroke);
    painter.line_segment(
        [
            Pos2::new(center.x + 4.4, center.y + 4.4),
            Pos2::new(r.max.x - 1.5, r.max.y - 1.5),
        ],
        Stroke::new(1.9, color),
    );
}

fn draw_remote_icon(painter: &egui::Painter, r: Rect, color: Color32) {
    // Classic VS Code `><` remote chevrons inside a clean frame
    let stroke = Stroke::new(1.6, color);
    let cy = r.center().y;
    let left_x = r.min.x + 3.0;
    let mid_l = r.center().x - 1.5;
    let mid_r = r.center().x + 1.5;
    let right_x = r.max.x - 3.0;
    let dy = 5.0;

    // Left '>'
    painter.line_segment([Pos2::new(left_x, cy - dy), Pos2::new(mid_l, cy)], stroke);
    painter.line_segment([Pos2::new(mid_l, cy), Pos2::new(left_x, cy + dy)], stroke);
    // Right '<'
    painter.line_segment([Pos2::new(right_x, cy - dy), Pos2::new(mid_r, cy)], stroke);
    painter.line_segment([Pos2::new(mid_r, cy), Pos2::new(right_x, cy + dy)], stroke);
}

fn draw_run_icon(painter: &egui::Painter, r: Rect, color: Color32) {
    let pts = vec![
        Pos2::new(r.min.x + 5.0, r.min.y + 2.5),
        Pos2::new(r.max.x - 3.0, r.center().y),
        Pos2::new(r.min.x + 5.0, r.max.y - 2.5),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        Color32::TRANSPARENT,
        Stroke::new(1.6, color),
    ));
}

fn draw_terminal_icon(painter: &egui::Painter, r: Rect, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let box_rect = r.shrink(1.0);
    painter.rect_stroke(box_rect, 2.0, stroke, StrokeKind::Inside);
    // `>_` inside box
    let cy = box_rect.center().y;
    painter.line_segment(
        [
            Pos2::new(box_rect.min.x + 4.0, cy - 3.0),
            Pos2::new(box_rect.min.x + 7.5, cy),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(box_rect.min.x + 7.5, cy),
            Pos2::new(box_rect.min.x + 4.0, cy + 3.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(box_rect.min.x + 9.5, cy + 3.0),
            Pos2::new(box_rect.max.x - 4.0, cy + 3.0),
        ],
        stroke,
    );
}

fn draw_extensions_icon(painter: &egui::Painter, r: Rect, color: Color32) {
    // Classic VS Code 4-blocks Extensions icon (3 aligned squares + 1 offset top-right square)
    let stroke = Stroke::new(1.4, color);
    let s = 6.5;
    let gap = 2.0;
    let x0 = r.min.x + 2.0;
    let y0 = r.min.y + 3.5;
    // Bottom-left
    painter.rect_stroke(
        Rect::from_min_size(Pos2::new(x0, y0 + s + gap), Vec2::splat(s)),
        1.0,
        stroke,
        StrokeKind::Inside,
    );
    // Bottom-right
    painter.rect_stroke(
        Rect::from_min_size(Pos2::new(x0 + s + gap, y0 + s + gap), Vec2::splat(s)),
        1.0,
        stroke,
        StrokeKind::Inside,
    );
    // Top-left
    painter.rect_stroke(
        Rect::from_min_size(Pos2::new(x0, y0), Vec2::splat(s)),
        1.0,
        stroke,
        StrokeKind::Inside,
    );
    // Offset top-right block
    painter.rect_stroke(
        Rect::from_min_size(Pos2::new(x0 + s + gap + 1.5, y0 - 2.0), Vec2::splat(s)),
        1.0,
        stroke,
        StrokeKind::Inside,
    );
}

fn draw_settings_icon(painter: &egui::Painter, r: Rect, color: Color32) {
    // Crisp minimalist sliders icon (3 horizontal tracks with knobs) — cleaner at 20px than gear teeth
    let stroke = Stroke::new(1.4, color);
    let tracks = [(0.22, 0.35), (0.50, 0.70), (0.78, 0.42)];
    for (fy, fx) in tracks {
        let y = r.min.y + r.height() * fy;
        let x0 = r.min.x + 2.0;
        let x1 = r.max.x - 2.0;
        let kx = x0 + (x1 - x0) * fx;
        painter.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], stroke);
        painter.circle_filled(Pos2::new(kx, y), 2.3, theme::bg_chrome());
        painter.circle_stroke(Pos2::new(kx, y), 2.3, stroke);
    }
}
