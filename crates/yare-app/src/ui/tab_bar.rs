use egui::{CornerRadius, RichText, Stroke};

use crate::state::EditorTab;
use crate::ui::theme;

pub enum TabBarAction {
    Select(usize),
    Close(usize),
}

pub fn show_tab_bar(
    ui: &mut egui::Ui,
    tabs: &[EditorTab],
    active: Option<usize>,
) -> Option<TabBarAction> {
    if tabs.is_empty() {
        return None;
    }

    let mut action = None;

    egui::Frame::new()
        .fill(theme::BG_PANEL)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (idx, tab) in tabs.iter().enumerate() {
                            let is_active = active == Some(idx);
                            let bg = if is_active {
                                theme::BG_EDITOR
                            } else {
                                theme::BG_PANEL
                            };
                            let border = if is_active {
                                theme::ACCENT_BLUE
                            } else {
                                theme::BORDER_SUBTLE
                            };

                            egui::Frame::new()
                                .fill(bg)
                                .stroke(Stroke::new(1.0, border))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let label_text = if tab.saving {
                                            format!("{} (saving...)", tab.title)
                                        } else if tab.dirty {
                                            format!("● {}", tab.title)
                                        } else {
                                            tab.title.clone()
                                        };
                                        let label_color = if tab.dirty {
                                            theme::ACCENT_AMBER
                                        } else if is_active {
                                            theme::TEXT_PRIMARY
                                        } else {
                                            theme::TEXT_SECONDARY
                                        };

                                        let resp = ui
                                            .add(
                                                egui::Label::new(
                                                    RichText::new(label_text)
                                                        .size(12.5)
                                                        .color(label_color),
                                                )
                                                .sense(egui::Sense::click()),
                                            )
                                            .on_hover_text(&tab.path);
                                        if resp.clicked() {
                                            action = Some(TabBarAction::Select(idx));
                                        }
                                        if resp.middle_clicked() {
                                            action = Some(TabBarAction::Close(idx));
                                        }

                                        if ui
                                            .add(
                                                egui::Label::new(
                                                    RichText::new("×")
                                                        .size(13.0)
                                                        .color(theme::TEXT_MUTED),
                                                )
                                                .sense(egui::Sense::click()),
                                            )
                                            .clicked()
                                        {
                                            action = Some(TabBarAction::Close(idx));
                                        }
                                    });
                                });
                        }
                    });
                });
        });

    action
}
