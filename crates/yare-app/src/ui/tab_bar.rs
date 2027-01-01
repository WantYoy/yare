use egui::{Align2, Pos2, Rect, Sense, Stroke, Vec2};

use crate::state::EditorTab;
use crate::ui::theme;

pub enum TabBarAction {
    Select(usize),
    Close(usize),
    NewUntitled,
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
    let t = theme::current();

    egui::Frame::new()
        .fill(t.bg_chrome)
        .inner_margin(egui::Margin::ZERO)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;

                let scroll_w = (ui.available_width() - 34.0).max(80.0);
                egui::ScrollArea::horizontal()
                    .id_salt("yare_editor_tab_strip")
                    .max_width(scroll_w)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (idx, tab) in tabs.iter().enumerate() {
                                let is_active = active == Some(idx);
                                let display_title = if tab.saving {
                                    format!("{} (saving...)", tab.title)
                                } else {
                                    tab.title.clone()
                                };

                                // Measure tab width tightly
                                let title_w = ui.fonts_mut(|f| {
                                    f.layout_no_wrap(
                                        display_title.clone(),
                                        egui::FontId::proportional(12.5),
                                        t.text_primary,
                                    )
                                    .size()
                                    .x
                                });
                                let tab_w = (title_w + 56.0).clamp(96.0, 260.0);
                                let tab_h = 34.0;
                                let (tab_rect, tab_resp) =
                                    ui.allocate_exact_size(Vec2::new(tab_w, tab_h), Sense::click());

                                let close_rect = Rect::from_center_size(
                                    Pos2::new(tab_rect.max.x - 14.0, tab_rect.center().y),
                                    Vec2::splat(18.0),
                                );
                                let pointer_in_close = tab_resp
                                    .hover_pos()
                                    .is_some_and(|p| close_rect.contains(p));

                                let bg = if is_active {
                                    t.bg_editor
                                } else if tab_resp.hovered() {
                                    t.bg_hover
                                } else {
                                    t.bg_tab_inactive
                                };

                                let painter = ui.painter();
                                painter.rect_filled(tab_rect, 0.0, bg);

                                // Right hairline separator between tabs
                                painter.line_segment(
                                    [
                                        Pos2::new(tab_rect.max.x, tab_rect.min.y),
                                        Pos2::new(tab_rect.max.x, tab_rect.max.y),
                                    ],
                                    Stroke::new(1.0, t.border_subtle),
                                );

                                if is_active {
                                    let top_accent = if tab.source.is_remote() {
                                        t.accent_remote
                                    } else {
                                        t.accent_blue
                                    };
                                    painter.rect_filled(
                                        Rect::from_min_size(tab_rect.min, Vec2::new(tab_w, 2.0)),
                                        0.0,
                                        top_accent,
                                    );
                                } else {
                                    painter.line_segment(
                                        [
                                            Pos2::new(tab_rect.min.x, tab_rect.max.y - 0.5),
                                            Pos2::new(tab_rect.max.x, tab_rect.max.y - 0.5),
                                        ],
                                        Stroke::new(1.0, t.border_subtle),
                                    );
                                }

                                // Crisp vector file outline icon (accented dynamically if an installed extension claims this file)
                                let icon_color = if tab.language_id.is_some() {
                                    t.accent_cyan
                                } else {
                                    t.text_muted
                                };
                                theme::paint_file_outline_icon(
                                    painter,
                                    Pos2::new(tab_rect.min.x + 14.0, tab_rect.center().y),
                                    icon_color,
                                );

                                // Tab title
                                let text_color = if tab.dirty {
                                    t.accent_amber
                                } else if is_active {
                                    t.text_bright
                                } else {
                                    t.text_secondary
                                };
                                let title_clip = Rect::from_min_max(
                                    Pos2::new(tab_rect.min.x + 26.0, tab_rect.min.y),
                                    Pos2::new(tab_rect.max.x - 24.0, tab_rect.max.y),
                                );
                                painter.with_clip_rect(title_clip).text(
                                    Pos2::new(tab_rect.min.x + 28.0, tab_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    &display_title,
                                    egui::FontId::proportional(12.5),
                                    text_color,
                                );

                                // Dirty dot or close `×`
                                if pointer_in_close {
                                    painter.rect_filled(close_rect, 3.0, t.bg_hover);
                                }
                                if tab.dirty && !pointer_in_close && !tab_resp.hovered() {
                                    painter.circle_filled(
                                        close_rect.center(),
                                        3.5,
                                        t.text_primary,
                                    );
                                } else if is_active || tab_resp.hovered() || tab.dirty {
                                    painter.text(
                                        close_rect.center(),
                                        Align2::CENTER_CENTER,
                                        "×",
                                        egui::FontId::proportional(14.0),
                                        if pointer_in_close {
                                            t.text_bright
                                        } else {
                                            t.text_secondary
                                        },
                                    );
                                }

                                let resp_with_tip = tab_resp.on_hover_text(&tab.path);
                                if resp_with_tip.clicked() {
                                    if pointer_in_close {
                                        action = Some(TabBarAction::Close(idx));
                                    } else {
                                        action = Some(TabBarAction::Select(idx));
                                    }
                                }
                                if resp_with_tip.middle_clicked() {
                                    action = Some(TabBarAction::Close(idx));
                                }
                            }
                        });
                    });

                // Right-side `+` button to create a new scratch tab immediately
                let (plus_rect, plus_resp) =
                    ui.allocate_exact_size(Vec2::new(32.0, 34.0), Sense::click());
                if plus_resp.hovered() {
                    ui.painter()
                        .rect_filled(plus_rect.shrink(4.0), 3.0, t.bg_hover);
                }
                ui.painter().text(
                    plus_rect.center(),
                    Align2::CENTER_CENTER,
                    "+",
                    egui::FontId::proportional(16.0),
                    if plus_resp.hovered() {
                        t.text_bright
                    } else {
                        t.text_secondary
                    },
                );
                if plus_resp
                    .on_hover_text("New Text File (Ctrl+N)")
                    .clicked()
                {
                    action = Some(TabBarAction::NewUntitled);
                }
            });
        });

    action
}
