use egui::{Align2, Pos2, RichText, Sense, Vec2};
use yare_lsp::{LspDiagnostic, LspSeverity};

use crate::ui::theme;

pub struct ProblemEntry {
    pub path: String,
    pub is_remote: bool,
    pub diagnostic: LspDiagnostic,
}

pub struct ProblemJump {
    pub path: String,
    pub is_remote: bool,
    pub line: usize,
    pub column: usize,
}

pub fn show_problems_panel(ui: &mut egui::Ui, problems: &[ProblemEntry]) -> Option<ProblemJump> {
    let mut jump = None;

    if problems.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("No problems have been detected in the workspace.")
                    .size(12.5)
                    .color(theme::text_muted()),
            );
        });
        return None;
    }

    egui::ScrollArea::vertical()
        .id_salt("yare_problems_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for item in problems {
                let d = &item.diagnostic;
                let (icon, icon_color) = match d.severity {
                    LspSeverity::Error => ("✕", theme::accent_red()),
                    LspSeverity::Warning => ("▲", theme::accent_amber()),
                    LspSeverity::Information => ("ℹ", theme::accent_blue()),
                    LspSeverity::Hint => ("·", theme::text_muted()),
                };
                let file_name = item
                    .path
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&item.path);
                let loc = format!(
                    "{file_name} [{}, {}]",
                    d.range.start.line + 1,
                    d.range.start.character + 1
                );
                let first_line_msg = d.message.lines().next().unwrap_or(&d.message);
                let source_tag = d
                    .source
                    .as_deref()
                    .map(|s| format!("  ({s})"))
                    .unwrap_or_default();

                let row_w = ui.available_width().max(240.0);
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(row_w, 22.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 2.0, theme::bg_hover());
                }

                let cy = rect.center().y;
                let painter = ui.painter_at(rect);
                painter.text(
                    Pos2::new(rect.min.x + 10.0, cy),
                    Align2::CENTER_CENTER,
                    icon,
                    egui::FontId::proportional(11.5),
                    icon_color,
                );
                let text = format!("{first_line_msg}{source_tag}");
                painter.text(
                    Pos2::new(rect.min.x + 24.0, cy),
                    Align2::LEFT_CENTER,
                    &text,
                    egui::FontId::proportional(12.0),
                    theme::text_primary(),
                );
                painter.text(
                    Pos2::new(rect.max.x - 10.0, cy),
                    Align2::RIGHT_CENTER,
                    &loc,
                    egui::FontId::monospace(11.0),
                    theme::text_secondary(),
                );

                if resp.on_hover_text(&d.message).clicked() {
                    jump = Some(ProblemJump {
                        path: item.path.clone(),
                        is_remote: item.is_remote,
                        line: d.range.start.line as usize,
                        column: d.range.start.character as usize,
                    });
                }
            }
        });

    jump
}
