use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Key, Pos2, RichText, Sense, Stroke, Vec2,
    text::LayoutJob,
};
use yare_lsp::{
    LspCallHierarchyItem, LspCodeAction, LspParameterLabel, LspRange, LspWorkspaceSymbol,
};

use crate::state::{
    CallHierarchyDirection, CallHierarchyState, CodeActionPopupState, LspScope, ReferenceEntry,
    RenameModalState, SignatureHelpPopupState, SymbolOutlineState, WorkspaceSymbolState,
};
use crate::ui::problems_panel::ProblemJump;
use crate::ui::theme;

/// Renders the floating LSP Signature Help card above the active call site, highlighting the
/// active parameter with bold accent text.
pub fn show_signature_help_popup(
    ctx: &egui::Context,
    anchor: Pos2,
    state: &mut SignatureHelpPopupState,
) {
    let Some(help) = &state.help else {
        return;
    };
    let Some(sig) = help.signatures.get(help.active_signature) else {
        return;
    };

    let area = egui::Area::new(Id::unique("yare_lsp_signature_help"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .pivot(Align2::LEFT_BOTTOM);

    area.show(ctx, |ui| {
        egui::Frame::new()
            .fill(theme::bg_elevated())
            .stroke(Stroke::new(1.0, theme::border_strong()))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_max_width(520.0);
                ui.horizontal(|ui| {
                    if help.signatures.len() > 1 {
                        ui.label(
                            RichText::new(format!(
                                "{}/{}",
                                help.active_signature + 1,
                                help.signatures.len()
                            ))
                            .size(10.5)
                            .monospace()
                            .color(theme::accent_blue()),
                        );
                    }
                    let job = build_highlighted_signature_job(
                        &sig.label,
                        sig.parameters.get(help.active_parameter).map(|p| &p.label),
                    );
                    ui.label(job);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×").size(11.5).color(theme::text_muted()),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            state.open = false;
                        }
                    });
                });

                if let Some(param) = sig.parameters.get(help.active_parameter)
                    && let Some(pdoc) = &param.documentation
                    && !pdoc.trim().is_empty()
                {
                    let snippet: String = pdoc.trim().chars().take(220).collect();
                    ui.label(
                        RichText::new(snippet)
                            .size(11.5)
                            .color(theme::text_secondary()),
                    );
                } else if let Some(sdoc) = &sig.documentation
                    && !sdoc.trim().is_empty()
                {
                    let snippet: String = sdoc.trim().chars().take(220).collect();
                    ui.label(
                        RichText::new(snippet)
                            .size(11.5)
                            .color(theme::text_secondary()),
                    );
                }
            });
    });
}

fn build_highlighted_signature_job(
    label: &str,
    active_param: Option<&LspParameterLabel>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let base_fmt = egui::TextFormat {
        font_id: FontId::monospace(12.0),
        color: theme::text_primary(),
        ..Default::default()
    };
    let active_fmt = egui::TextFormat {
        font_id: FontId::monospace(12.0),
        color: theme::accent_amber(),
        underline: Stroke::new(1.0, theme::accent_amber()),
        ..Default::default()
    };

    let highlight_bytes: Option<(usize, usize)> = match active_param {
        Some(LspParameterLabel::Offsets(start_u16, end_u16)) => {
            let s = utf16_to_byte(label, *start_u16 as usize);
            let e = utf16_to_byte(label, *end_u16 as usize);
            (s < e && e <= label.len()).then_some((s, e))
        }
        Some(LspParameterLabel::Simple(needle)) if !needle.is_empty() => {
            label.find(needle.as_str()).map(|s| (s, s + needle.len()))
        }
        _ => None,
    };

    if let Some((s, e)) = highlight_bytes {
        if s > 0 {
            job.append(&label[..s], 0.0, base_fmt.clone());
        }
        job.append(&label[s..e], 0.0, active_fmt);
        if e < label.len() {
            job.append(&label[e..], 0.0, base_fmt);
        }
    } else {
        job.append(label, 0.0, base_fmt);
    }
    job
}

fn utf16_to_byte(s: &str, u16_off: usize) -> usize {
    let mut acc = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if acc >= u16_off {
            return byte_idx;
        }
        acc += ch.len_utf16();
    }
    s.len()
}

/// Renders the `Ctrl+.` floating Code Actions / Quick Fix menu and returns the chosen action.
pub fn show_code_action_popup(
    ctx: &egui::Context,
    anchor: Pos2,
    state: &mut CodeActionPopupState,
) -> Option<LspCodeAction> {
    if !state.open || state.actions.is_empty() {
        return None;
    }

    let mut chosen: Option<LspCodeAction> = None;
    let count = state.actions.len();
    state.selected = state.selected.min(count - 1);

    ctx.input(|i| {
        if i.key_pressed(Key::Escape) {
            state.open = false;
        } else if i.key_pressed(Key::ArrowDown) {
            state.selected = (state.selected + 1) % count;
        } else if i.key_pressed(Key::ArrowUp) {
            state.selected = if state.selected == 0 {
                count - 1
            } else {
                state.selected - 1
            };
        } else if i.key_pressed(Key::Enter) {
            chosen = Some(state.actions[state.selected].clone());
            state.open = false;
        }
    });
    if chosen.is_some() || !state.open {
        return chosen;
    }

    egui::Area::new(Id::unique("yare_lsp_code_actions"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::bg_elevated())
                .stroke(Stroke::new(1.0, theme::border_strong()))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(6, 5))
                .show(ui, |ui| {
                    ui.set_min_width(260.0);
                    ui.set_max_width(460.0);
                    ui.label(
                        RichText::new("Code Actions / Quick Fix  (Enter to apply, Esc to close)")
                            .size(10.5)
                            .color(theme::text_muted()),
                    );
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("yare_code_action_scroll")
                        .max_height(220.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            for (idx, action) in state.actions.iter().enumerate() {
                                let is_sel = idx == state.selected;
                                let row_w = ui.available_width().max(240.0);
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(row_w, 22.0),
                                    Sense::click(),
                                );
                                if is_sel {
                                    ui.painter().rect_filled(rect, 3.0, theme::bg_list_active());
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(rect, 3.0, theme::bg_hover());
                                }
                                let p = ui.painter_at(rect);
                                let cy = rect.center().y;
                                let badge = if action.is_preferred { "★" } else { "⚡" };
                                let badge_col = if action.is_preferred {
                                    theme::accent_amber()
                                } else {
                                    theme::accent_blue()
                                };
                                p.text(
                                    Pos2::new(rect.min.x + 8.0, cy),
                                    Align2::LEFT_CENTER,
                                    badge,
                                    FontId::proportional(11.5),
                                    badge_col,
                                );
                                p.text(
                                    Pos2::new(rect.min.x + 24.0, cy),
                                    Align2::LEFT_CENTER,
                                    &action.title,
                                    FontId::proportional(12.0),
                                    if is_sel {
                                        theme::text_bright()
                                    } else {
                                        theme::text_primary()
                                    },
                                );
                                if let Some(kind) = &action.kind {
                                    let short_kind = kind.split('.').next().unwrap_or(kind);
                                    p.text(
                                        Pos2::new(rect.max.x - 8.0, cy),
                                        Align2::RIGHT_CENTER,
                                        short_kind,
                                        FontId::monospace(10.0),
                                        theme::text_muted(),
                                    );
                                }
                                if resp.hovered() {
                                    state.selected = idx;
                                }
                                if resp.clicked() {
                                    chosen = Some(action.clone());
                                    state.open = false;
                                }
                            }
                        });
                });
        });

    chosen
}

/// Renders the `F2` Rename Symbol modal and returns `Some(new_name)` when confirmed.
pub fn show_rename_modal(
    ctx: &egui::Context,
    state: &mut RenameModalState,
) -> Option<String> {
    if !state.open {
        return None;
    }

    let mut confirmed: Option<String> = None;
    let mut keep_open = state.open;
    egui::Window::new("Rename Symbol (F2)")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, -60.0])
        .default_width(360.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Enter the new symbol name across the workspace:")
                    .size(12.0)
                    .color(theme::text_secondary()),
            );
            ui.add_space(4.0);
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.new_name)
                    .desired_width(f32::INFINITY)
                    .font(FontId::monospace(13.0)),
            );
            if state.request_focus {
                resp.request_focus();
                state.request_focus = false;
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let esc = ui.input(|i| i.key_pressed(Key::Escape));
            if esc {
                state.open = false;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let valid = !state.new_name.trim().is_empty();
                if ui
                    .add_enabled(valid, egui::Button::new("Rename"))
                    .clicked()
                    || (enter && valid)
                {
                    confirmed = Some(state.new_name.trim().to_string());
                    state.open = false;
                }
                if ui.button("Cancel").clicked() {
                    state.open = false;
                }
            });
        });

    if !keep_open {
        state.open = false;
    }
    confirmed
}

/// Renders the `Ctrl+Shift+O` Go to Symbol in File fuzzy modal and returns `(line, col)` on jump.
pub fn show_symbol_outline_modal(
    ctx: &egui::Context,
    state: &mut SymbolOutlineState,
) -> Option<(usize, usize)> {
    if !state.open {
        return None;
    }

    let query_lower = state.query.trim().to_ascii_lowercase();
    let filtered: Vec<usize> = state
        .symbols
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            if query_lower.is_empty() {
                true
            } else {
                s.name.to_ascii_lowercase().contains(&query_lower)
                    || s.container_name
                        .as_deref()
                        .is_some_and(|c| c.to_ascii_lowercase().contains(&query_lower))
            }
        })
        .map(|(i, _)| i)
        .collect();

    if !filtered.is_empty() {
        state.selected = state.selected.min(filtered.len() - 1);
    } else {
        state.selected = 0;
    }

    let mut jump: Option<(usize, usize)> = None;
    let mut keep_open = state.open;
    egui::Window::new("Go to Symbol in File (Ctrl+Shift+O)")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .anchor(Align2::CENTER_TOP, [0.0, 56.0])
        .default_width(500.0)
        .show(ctx, |ui| {
            let input_resp = ui.add(
                egui::TextEdit::singleline(&mut state.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Type symbol name to filter..."),
            );
            if state.request_focus {
                input_resp.request_focus();
                state.request_focus = false;
            }
            ui.input(|i| {
                if i.key_pressed(Key::Escape) {
                    state.open = false;
                } else if !filtered.is_empty() && i.key_pressed(Key::ArrowDown) {
                    state.selected = (state.selected + 1) % filtered.len();
                } else if !filtered.is_empty() && i.key_pressed(Key::ArrowUp) {
                    state.selected = if state.selected == 0 {
                        filtered.len() - 1
                    } else {
                        state.selected - 1
                    };
                } else if !filtered.is_empty() && i.key_pressed(Key::Enter) {
                    let sym = &state.symbols[filtered[state.selected]];
                    jump = Some((
                        sym.selection_range.start.line as usize,
                        sym.selection_range.start.character as usize,
                    ));
                    state.open = false;
                }
            });
            ui.add_space(4.0);
            if filtered.is_empty() {
                ui.label(
                    RichText::new("No matching symbols.")
                        .size(12.0)
                        .color(theme::text_muted()),
                );
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("yare_symbol_outline_scroll")
                .max_height(300.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (pos_idx, &sym_idx) in filtered.iter().enumerate() {
                        let sym = &state.symbols[sym_idx];
                        let is_sel = pos_idx == state.selected;
                        let row_w = ui.available_width().max(280.0);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 22.0), Sense::click());
                        if is_sel {
                            ui.painter().rect_filled(rect, 3.0, theme::bg_list_active());
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 3.0, theme::bg_hover());
                        }
                        let p = ui.painter_at(rect);
                        let cy = rect.center().y;
                        let indent = (sym.depth.min(5) as f32) * 12.0;
                        p.text(
                            Pos2::new(rect.min.x + 8.0 + indent, cy),
                            Align2::LEFT_CENTER,
                            sym.kind_badge(),
                            FontId::monospace(10.5),
                            symbol_kind_color(sym.kind),
                        );
                        let display = if let Some(container) = &sym.container_name {
                            format!("{}  ·  {container}", sym.name)
                        } else {
                            sym.name.clone()
                        };
                        p.text(
                            Pos2::new(rect.min.x + 42.0 + indent, cy),
                            Align2::LEFT_CENTER,
                            &display,
                            FontId::monospace(12.0),
                            if is_sel {
                                theme::text_bright()
                            } else {
                                theme::text_primary()
                            },
                        );
                        p.text(
                            Pos2::new(rect.max.x - 8.0, cy),
                            Align2::RIGHT_CENTER,
                            format!("Ln {}", sym.selection_range.start.line + 1),
                            FontId::monospace(10.5),
                            theme::text_muted(),
                        );
                        if resp.clicked() {
                            jump = Some((
                                sym.selection_range.start.line as usize,
                                sym.selection_range.start.character as usize,
                            ));
                            state.open = false;
                        }
                    }
                });
        });

    if !keep_open {
        state.open = false;
    }
    jump
}

/// Renders the clickable `REFERENCES` bottom panel list.
pub fn show_references_panel(
    ui: &mut egui::Ui,
    title: &str,
    refs: &[ReferenceEntry],
) -> Option<ProblemJump> {
    if refs.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("Press Shift+F12 on a symbol to find references across the workspace.")
                    .size(12.5)
                    .color(theme::text_muted()),
            );
        });
        return None;
    }

    let mut jump = None;
    if !title.is_empty() {
        ui.label(
            RichText::new(format!("{title} ({} results)", refs.len()))
                .size(11.5)
                .color(theme::text_secondary()),
        );
        ui.add_space(2.0);
    }

    egui::ScrollArea::vertical()
        .id_salt("yare_references_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for entry in refs {
                let file_name = entry
                    .path
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&entry.path);
                let row_w = ui.available_width().max(240.0);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 22.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 2.0, theme::bg_hover());
                }
                let cy = rect.center().y;
                let p = ui.painter_at(rect);
                p.text(
                    Pos2::new(rect.min.x + 10.0, cy),
                    Align2::LEFT_CENTER,
                    file_name,
                    FontId::monospace(12.0),
                    theme::text_primary(),
                );
                p.text(
                    Pos2::new(rect.min.x + 180.0, cy),
                    Align2::LEFT_CENTER,
                    &entry.path,
                    FontId::monospace(11.0),
                    theme::text_muted(),
                );
                p.text(
                    Pos2::new(rect.max.x - 10.0, cy),
                    Align2::RIGHT_CENTER,
                    format!("[{}, {}]", entry.line + 1, entry.column + 1),
                    FontId::monospace(11.0),
                    theme::accent_blue(),
                );
                if resp.clicked() {
                    jump = Some(ProblemJump {
                        path: entry.path.clone(),
                        is_remote: entry.is_remote,
                        line: entry.line,
                        column: entry.column,
                    });
                }
            }
        });

    jump
}

fn symbol_kind_color(kind: u32) -> Color32 {
    match kind {
        5 | 10 | 11 | 23 | 26 => theme::accent_amber(),
        6 | 9 | 12 => theme::accent_blue(),
        2..=4 => theme::accent_green(),
        _ => theme::text_secondary(),
    }
}

pub enum WorkspaceSymbolAction {
    QueryChanged,
    Jump(LspWorkspaceSymbol),
}

/// Renders the `Ctrl+T` Go to Symbol in Workspace modal.
pub fn show_workspace_symbol_modal(
    ctx: &egui::Context,
    state: &mut WorkspaceSymbolState,
) -> Option<WorkspaceSymbolAction> {
    if !state.open {
        return None;
    }

    if !state.results.is_empty() {
        state.selected = state.selected.min(state.results.len() - 1);
    } else {
        state.selected = 0;
    }

    let is_remote = state.scope == Some(LspScope::Remote);
    let mut action: Option<WorkspaceSymbolAction> = None;
    let mut keep_open = state.open;

    egui::Window::new("Go to Symbol in Workspace (Ctrl+T)")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .anchor(Align2::CENTER_TOP, [0.0, 56.0])
        .default_width(560.0)
        .show(ctx, |ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Search functions, structs, classes across workspace..."),
            );
            if state.request_focus {
                resp.request_focus();
                state.request_focus = false;
            }
            if resp.changed() {
                state.query_changed_at = Some(std::time::Instant::now());
                action = Some(WorkspaceSymbolAction::QueryChanged);
            }
            ui.input(|i| {
                if i.key_pressed(Key::Escape) {
                    state.open = false;
                } else if !state.results.is_empty() && i.key_pressed(Key::ArrowDown) {
                    state.selected = (state.selected + 1) % state.results.len();
                } else if !state.results.is_empty() && i.key_pressed(Key::ArrowUp) {
                    state.selected = if state.selected == 0 {
                        state.results.len() - 1
                    } else {
                        state.selected - 1
                    };
                } else if !state.results.is_empty() && i.key_pressed(Key::Enter) {
                    action = Some(WorkspaceSymbolAction::Jump(
                        state.results[state.selected].clone(),
                    ));
                    state.open = false;
                }
            });
            ui.add_space(4.0);
            if state.results.is_empty() {
                let msg = if state.query.trim().is_empty() {
                    "Type a symbol name to query workspace LSP servers..."
                } else {
                    "No matching workspace symbols."
                };
                ui.label(RichText::new(msg).size(12.0).color(theme::text_muted()));
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("yare_ws_symbol_scroll")
                .max_height(320.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (idx, sym) in state.results.iter().enumerate() {
                        let is_sel = idx == state.selected;
                        let row_w = ui.available_width().max(300.0);
                        let (rect, row_resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 22.0), Sense::click());
                        if is_sel {
                            ui.painter().rect_filled(rect, 3.0, theme::bg_list_active());
                        } else if row_resp.hovered() {
                            ui.painter().rect_filled(rect, 3.0, theme::bg_hover());
                        }
                        let p = ui.painter_at(rect);
                        let cy = rect.center().y;
                        p.text(
                            Pos2::new(rect.min.x + 8.0, cy),
                            Align2::LEFT_CENTER,
                            sym.kind_badge(),
                            FontId::monospace(10.5),
                            symbol_kind_color(sym.kind),
                        );
                        let display = if let Some(c) = &sym.container_name {
                            format!("{}  ·  {c}", sym.name)
                        } else {
                            sym.name.clone()
                        };
                        p.text(
                            Pos2::new(rect.min.x + 42.0, cy),
                            Align2::LEFT_CENTER,
                            &display,
                            FontId::monospace(12.0),
                            if is_sel {
                                theme::text_bright()
                            } else {
                                theme::text_primary()
                            },
                        );
                        let path = yare_lsp::uri_to_path(&sym.location.uri, is_remote);
                        let file = path.rsplit(['/', '\\']).next().unwrap_or(&path);
                        p.text(
                            Pos2::new(rect.max.x - 8.0, cy),
                            Align2::RIGHT_CENTER,
                            format!("{file}:{}", sym.location.range.start.line + 1),
                            FontId::monospace(10.5),
                            theme::text_muted(),
                        );
                        if row_resp.clicked() {
                            action = Some(WorkspaceSymbolAction::Jump(sym.clone()));
                            state.open = false;
                        }
                    }
                });
        });

    if !keep_open {
        state.open = false;
    }
    action
}

pub enum CallHierarchyAction {
    SwitchDirection(CallHierarchyDirection),
    FocusItem(LspCallHierarchyItem),
    Jump(LspCallHierarchyItem, LspRange),
}

/// Renders the `Alt+Shift+H` Call Hierarchy modal (Incoming Callers / Outgoing Callees).
pub fn show_call_hierarchy_modal(
    ctx: &egui::Context,
    state: &mut CallHierarchyState,
) -> Option<CallHierarchyAction> {
    if !state.open {
        return None;
    }
    let Some(root) = state.root.clone() else {
        state.open = false;
        return None;
    };

    if !state.calls.is_empty() {
        state.selected = state.selected.min(state.calls.len() - 1);
    } else {
        state.selected = 0;
    }

    let is_remote = state.scope == Some(LspScope::Remote);
    let mut action: Option<CallHierarchyAction> = None;
    let mut keep_open = state.open;

    egui::Window::new("Call Hierarchy (Alt+Shift+H)")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .anchor(Align2::CENTER_TOP, [0.0, 56.0])
        .default_width(580.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(root.kind_badge())
                        .monospace()
                        .size(11.0)
                        .color(symbol_kind_color(root.kind)),
                );
                ui.label(
                    RichText::new(&root.name)
                        .monospace()
                        .strong()
                        .size(13.0)
                        .color(theme::text_bright()),
                );
                if let Some(detail) = &root.detail {
                    ui.label(
                        RichText::new(detail)
                            .monospace()
                            .size(11.0)
                            .color(theme::text_muted()),
                    );
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let inc_active = state.direction == CallHierarchyDirection::Incoming;
                let out_active = state.direction == CallHierarchyDirection::Outgoing;
                if ui
                    .selectable_label(inc_active, "Incoming Calls (Callers)")
                    .clicked()
                    && !inc_active
                {
                    action = Some(CallHierarchyAction::SwitchDirection(
                        CallHierarchyDirection::Incoming,
                    ));
                }
                if ui
                    .selectable_label(out_active, "Outgoing Calls (Callees)")
                    .clicked()
                    && !out_active
                {
                    action = Some(CallHierarchyAction::SwitchDirection(
                        CallHierarchyDirection::Outgoing,
                    ));
                }
                if ui
                    .small_button("Go to Root")
                    .on_hover_text("Jump to the focused symbol definition")
                    .clicked()
                {
                    let sel = root.selection_range;
                    action = Some(CallHierarchyAction::Jump(root.clone(), sel));
                    state.open = false;
                }
            });
            ui.separator();

            ui.input(|i| {
                if i.key_pressed(Key::Escape) {
                    state.open = false;
                } else if !state.calls.is_empty() && i.key_pressed(Key::ArrowDown) {
                    state.selected = (state.selected + 1) % state.calls.len();
                } else if !state.calls.is_empty() && i.key_pressed(Key::ArrowUp) {
                    state.selected = if state.selected == 0 {
                        state.calls.len() - 1
                    } else {
                        state.selected - 1
                    };
                } else if !state.calls.is_empty() && i.key_pressed(Key::Enter) {
                    let c = &state.calls[state.selected];
                    let target_range = c
                        .from_ranges
                        .first()
                        .copied()
                        .unwrap_or(c.item.selection_range);
                    action = Some(CallHierarchyAction::Jump(c.item.clone(), target_range));
                    state.open = false;
                }
            });

            if state.loading {
                ui.label(
                    RichText::new("Loading call hierarchy from LSP...")
                        .size(12.0)
                        .color(theme::text_muted()),
                );
                return;
            }
            if state.calls.is_empty() {
                let empty_msg = match state.direction {
                    CallHierarchyDirection::Incoming => "No incoming callers found.",
                    CallHierarchyDirection::Outgoing => "No outgoing callees found.",
                };
                ui.label(
                    RichText::new(empty_msg)
                        .size(12.0)
                        .color(theme::text_muted()),
                );
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt("yare_call_hierarchy_scroll")
                .max_height(320.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (idx, call) in state.calls.iter().enumerate() {
                        let is_sel = idx == state.selected;
                        let target_range = call
                            .from_ranges
                            .first()
                            .copied()
                            .unwrap_or(call.item.selection_range);
                        let path = yare_lsp::uri_to_path(&call.item.uri, is_remote);
                        let file = path.rsplit(['/', '\\']).next().unwrap_or(&path);

                        ui.horizontal(|ui| {
                            let row_w = (ui.available_width() - 56.0).max(240.0);
                            let (rect, row_resp) =
                                ui.allocate_exact_size(Vec2::new(row_w, 22.0), Sense::click());
                            if is_sel {
                                ui.painter().rect_filled(rect, 3.0, theme::bg_list_active());
                            } else if row_resp.hovered() {
                                ui.painter().rect_filled(rect, 3.0, theme::bg_hover());
                            }
                            let p = ui.painter_at(rect);
                            let cy = rect.center().y;
                            p.text(
                                Pos2::new(rect.min.x + 8.0, cy),
                                Align2::LEFT_CENTER,
                                call.item.kind_badge(),
                                FontId::monospace(10.5),
                                symbol_kind_color(call.item.kind),
                            );
                            let label = if let Some(d) = &call.item.detail {
                                format!("{}  ·  {d}", call.item.name)
                            } else {
                                call.item.name.clone()
                            };
                            p.text(
                                Pos2::new(rect.min.x + 42.0, cy),
                                Align2::LEFT_CENTER,
                                &label,
                                FontId::monospace(12.0),
                                if is_sel {
                                    theme::text_bright()
                                } else {
                                    theme::text_primary()
                                },
                            );
                            let calls_suffix = if call.from_ranges.len() > 1 {
                                format!(" ({}x)", call.from_ranges.len())
                            } else {
                                String::new()
                            };
                            p.text(
                                Pos2::new(rect.max.x - 8.0, cy),
                                Align2::RIGHT_CENTER,
                                format!("{file}:{}{calls_suffix}", target_range.start.line + 1),
                                FontId::monospace(10.5),
                                theme::text_muted(),
                            );
                            if row_resp.clicked() {
                                action = Some(CallHierarchyAction::Jump(
                                    call.item.clone(),
                                    target_range,
                                ));
                                state.open = false;
                            }
                            if ui
                                .small_button("Drill")
                                .on_hover_text("Focus Call Hierarchy on this symbol")
                                .clicked()
                            {
                                action = Some(CallHierarchyAction::FocusItem(call.item.clone()));
                            }
                        });
                    }
                });
        });

    if !keep_open {
        state.open = false;
    }
    action
}
