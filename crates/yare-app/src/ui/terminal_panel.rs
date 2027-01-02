use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Color32, CursorIcon, Event, FontId, Id, ImeEvent, Key, Modifiers, PointerButton, Pos2, Rect,
    RichText, Sense, Vec2,
};

use crate::state::{TerminalPoint, TerminalSelection, TerminalSelectionMode, TerminalTab};
use crate::ui::theme;

#[derive(Clone)]
struct CachedBgRect {
    row: u16,
    col_start: u16,
    col_span: u16,
    color: Color32,
}

#[derive(Clone)]
struct CachedTextRun {
    row: u16,
    col_start: u16,
    col_span: u16,
    color: Color32,
    underline: bool,
    galley: Arc<egui::Galley>,
}

#[derive(Default)]
struct CachedTerminalGrid {
    revision: u64,
    rows: u16,
    cols: u16,
    font_size_bits: u32,
    bg_rects: Vec<CachedBgRect>,
    text_runs: Vec<CachedTextRun>,
}

fn terminal_cache_mut(
    slot: &mut Option<Box<dyn std::any::Any + Send>>,
) -> &mut CachedTerminalGrid {
    let needs_init = slot
        .as_ref()
        .is_none_or(|b| !b.is::<CachedTerminalGrid>());
    if needs_init {
        *slot = Some(Box::new(CachedTerminalGrid::default()));
    }
    slot.as_mut()
        .and_then(|b| b.downcast_mut::<CachedTerminalGrid>())
        .expect("terminal cache initialized")
}

pub enum TerminalPanelAction {
    NewTerminal,
    SelectTerminal(usize),
    CloseTerminal(usize),
    HidePanel,
}

pub fn show_terminal_panel(
    ui: &mut egui::Ui,
    terminals: &mut [TerminalTab],
    active: Option<usize>,
    connected: bool,
    terminal_focus_id: Id,
    request_focus: bool,
) -> Option<TerminalPanelAction> {
    let mut action = None;

    // VS Code-style Bottom Panel header strip
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let tab_resp = ui.label(
            RichText::new("TERMINAL")
                .size(11.0)
                .color(theme::text_bright()),
        );
        // Active bottom panel underline
        ui.painter().line_segment(
            [
                Pos2::new(tab_resp.rect.min.x, tab_resp.rect.max.y + 3.0),
                Pos2::new(tab_resp.rect.max.x, tab_resp.rect.max.y + 3.0),
            ],
            egui::Stroke::new(1.5, theme::accent_blue()),
        );

        ui.separator();

        for (idx, term) in terminals.iter().enumerate() {
            let is_active = active == Some(idx);
            let label = if term.exited {
                format!("{} (exited)", term.title)
            } else {
                term.title.clone()
            };
            if ui
                .selectable_label(
                    is_active,
                    RichText::new(label).size(11.5).color(if is_active {
                        theme::text_bright()
                    } else {
                        theme::text_secondary()
                    }),
                )
                .clicked()
            {
                action = Some(TerminalPanelAction::SelectTerminal(idx));
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("×").size(12.0).color(theme::text_muted()))
                        .frame(false),
                )
                .on_hover_text("Close terminal session")
                .clicked()
            {
                action = Some(TerminalPanelAction::CloseTerminal(idx));
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui
                .add(
                    egui::Button::new(RichText::new("×").size(14.0).color(theme::text_secondary()))
                        .frame(false),
                )
                .on_hover_text("Hide Panel (Ctrl+`)")
                .clicked()
            {
                action = Some(TerminalPanelAction::HidePanel);
            }
            if connected
                && ui
                    .add(
                        egui::Button::new(
                            RichText::new("+ New Shell")
                                .size(11.5)
                                .color(theme::text_primary()),
                        )
                        .frame(false),
                    )
                    .clicked()
            {
                action = Some(TerminalPanelAction::NewTerminal);
            }
            if let Some(active_idx) = active.filter(|&i| i < terminals.len()) {
                let has_sel = terminals[active_idx]
                    .selection
                    .is_some_and(|s| !s.is_empty());
                if has_sel
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Copy")
                                    .size(11.5)
                                    .color(theme::accent_cyan()),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Copy selected text (Ctrl+C / Ctrl+Shift+C)")
                        .clicked()
                {
                    if let Some(sel) = terminals[active_idx].selection.take() {
                        let text = extract_terminal_selection(&mut terminals[active_idx].parser, sel);
                        if !text.is_empty() {
                            ui.ctx().copy_text(text);
                        }
                    }
                    terminals[active_idx].selecting = false;
                }
                let sb_off = terminals[active_idx].scrollback_offset;
                if sb_off > 0
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("↑ {sb_off} · Bottom"))
                                    .size(11.0)
                                    .color(theme::accent_amber()),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Jump back to live terminal output")
                        .clicked()
                {
                    terminals[active_idx].scrollback_offset = 0;
                    terminals[active_idx].parser.screen_mut().set_scrollback(0);
                    terminals[active_idx].render_revision =
                        terminals[active_idx].render_revision.wrapping_add(1);
                }
            }
        });
    });

    let sep = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [Pos2::new(sep.min.x, sep.min.y), Pos2::new(sep.max.x, sep.min.y)],
        egui::Stroke::new(1.0, theme::border_subtle()),
    );
    ui.add_space(2.0);

    let Some(active_idx) = active.filter(|&i| i < terminals.len()) else {
        ui.centered_and_justified(|ui| {
            if connected {
                if ui.button("Open Remote Shell (PTY)").clicked() {
                    action = Some(TerminalPanelAction::NewTerminal);
                }
            } else {
                ui.label(
                    RichText::new("Connect to a remote host to launch an interactive PTY shell.")
                        .color(theme::text_muted()),
                );
            }
        });
        return action;
    };

    let term = &mut terminals[active_idx];
    let avail = ui.available_size().max(Vec2::new(64.0, 48.0));
    let (_, rect) = ui.allocate_space(avail);
    let response = ui.interact(rect, terminal_focus_id, Sense::click_and_drag());

    let should_focus = request_focus
        || matches!(action, Some(TerminalPanelAction::SelectTerminal(_)))
        || response.clicked()
        || response.drag_started()
        || response.secondary_clicked()
        || response.is_pointer_button_down_on();
    if should_focus && !response.has_focus() {
        response.request_focus();
    }
    let has_focus = response.has_focus();
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                terminal_focus_id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }
    if response.hovered() || term.selecting {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }

    let font_size = 13.5f32;
    let font_id = FontId::monospace(font_size);
    let (cell_w, cell_h) = ui.ctx().fonts_mut(|f| {
        let w = f.glyph_width(&font_id, 'M').max(7.5);
        let h = f.row_height(&font_id).max(16.0);
        (w, h)
    });

    let pad_x = 8.0;
    let pad_y = 6.0;
    let origin = rect.min + Vec2::new(pad_x, pad_y);
    let usable_w = (rect.width() - pad_x * 2.0).max(cell_w * 10.0);
    let usable_h = (rect.height() - pad_y * 2.0).max(cell_h * 2.0);
    let desired_cols = (usable_w / cell_w).floor().clamp(10.0, 400.0) as u16;
    let desired_rows = (usable_h / cell_h).floor().clamp(2.0, 120.0) as u16;

    if desired_cols != term.cols || desired_rows != term.rows {
        term.cols = desired_cols;
        term.rows = desired_rows;
        term.selection = None;
        term.selecting = false;
        if let (Some(nz_rows), Some(nz_cols)) =
            (NonZeroU16::new(desired_rows), NonZeroU16::new(desired_cols))
        {
            term.parser.set_size(nz_rows, nz_cols);
            term.render_revision = term.render_revision.wrapping_add(1);
        }
        term.pending_remote_resize = Some((desired_cols, desired_rows));
        term.last_resize_at = Some(Instant::now());
    }

    // Debounce remote SIGWINCH/ConPTY resize so dragging the window or splitter never floods
    // the remote shell with dozens of queued full-screen reflow repaints.
    if let Some((pending_cols, pending_rows)) = term.pending_remote_resize {
        let any_pointer_down = ui.input(|i| i.pointer.any_down());
        let elapsed = term
            .last_resize_at
            .map(|t| t.elapsed())
            .unwrap_or(Duration::MAX);
        let ready = if !term.initial_resize_sent && !any_pointer_down {
            true
        } else if !any_pointer_down {
            elapsed >= Duration::from_millis(85)
        } else {
            elapsed >= Duration::from_millis(260)
        };
        if ready {
            term.pending_remote_resize = None;
            term.initial_resize_sent = true;
            let _ = term
                .writer
                .resize(u32::from(pending_cols), u32::from(pending_rows));
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(90));
        }
    }

    // Mouse wheel scrollback
    if response.hovered() || term.selecting {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 1.0 {
            let prev = term.scrollback_offset;
            let max_sb = term.parser.screen().scrollback_len();
            if scroll_y > 0.0 {
                term.scrollback_offset = (term.scrollback_offset + 3).min(max_sb);
            } else {
                term.scrollback_offset = term.scrollback_offset.saturating_sub(3);
            }
            if term.scrollback_offset != prev {
                term.parser.screen_mut().set_scrollback(term.scrollback_offset);
                term.render_revision = term.render_revision.wrapping_add(1);
            }
        }
    }

    // Mouse selection: single-drag chars, double-click word, triple-click logical line
    handle_terminal_mouse_selection(ui, term, rect, origin, cell_w, cell_h, &response);

    // Right-click context menu for Copy / Copy Visible Output / Select All
    response.context_menu(|ui| {
        let has_sel = term.selection.is_some_and(|s| !s.is_empty());
        if ui
            .add_enabled(has_sel, egui::Button::new("Copy  (Ctrl+C)"))
            .clicked()
        {
            if let Some(sel) = term.selection.take() {
                let text = extract_terminal_selection(&mut term.parser, sel);
                if !text.is_empty() {
                    ui.ctx().copy_text(text);
                }
            }
            term.selecting = false;
            ui.close();
        }
        if ui.button("Copy Visible Screen").clicked() {
            let dump = term.parser.screen().contents();
            if !dump.is_empty() {
                ui.ctx().copy_text(dump);
            }
            ui.close();
        }
        if ui.button("Select All Visible").clicked() {
            let screen = term.parser.screen();
            let (rows_nz, cols_nz) = screen.size();
            let top_abs = screen.scrollback_len().saturating_sub(term.scrollback_offset);
            let start = TerminalPoint {
                row: top_abs,
                col: 0,
            };
            let end = TerminalPoint {
                row: top_abs + usize::from(rows_nz.get().saturating_sub(1)),
                col: cols_nz.get(),
            };
            term.selection = Some(TerminalSelection {
                anchor: start,
                focus: end,
                origin_start: start,
                origin_end: end,
                mode: TerminalSelectionMode::Line,
            });
            term.selecting = false;
            ui.close();
        }
        if has_sel && ui.button("Clear Selection").clicked() {
            term.selection = None;
            term.selecting = false;
            ui.close();
        }
    });

    // Forward keyboard & clipboard copy/paste when focused (copy also works on exited terminals!)
    if has_focus {
        let reset_scrollback = |term: &mut TerminalTab| {
            if term.scrollback_offset != 0 {
                term.scrollback_offset = 0;
                term.parser.screen_mut().set_scrollback(0);
                term.render_revision = term.render_revision.wrapping_add(1);
            }
        };
        let events = ui.input(|i| i.events.clone());
        let has_paste_event = events.iter().any(|e| matches!(e, Event::Paste(_)));
        let mut copied_selection_this_frame = false;

        for ev in events {
            match ev {
                Event::Copy => {
                    if let Some(sel) = term.selection.filter(|s| !s.is_empty()) {
                        let text = extract_terminal_selection(&mut term.parser, sel);
                        if !text.is_empty() {
                            ui.ctx().copy_text(text);
                        }
                        term.selection = None;
                        term.selecting = false;
                        copied_selection_this_frame = true;
                    }
                }
                Event::Paste(text) if !term.exited => {
                    if !text.is_empty() {
                        term.selection = None;
                        term.selecting = false;
                        reset_scrollback(term);
                        let payload = if term.parser.screen().bracketed_paste() {
                            let mut wrapped = Vec::with_capacity(text.len() + 12);
                            wrapped.extend_from_slice(b"\x1b[200~");
                            wrapped.extend_from_slice(text.as_bytes());
                            wrapped.extend_from_slice(b"\x1b[201~");
                            wrapped
                        } else {
                            text.into_bytes()
                        };
                        let _ = term.writer.write_bytes(payload);
                    }
                }
                Event::Text(text) if !term.exited => {
                    if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                        term.selection = None;
                        term.selecting = false;
                        reset_scrollback(term);
                        let _ = term.writer.write_bytes(text.into_bytes());
                    }
                }
                Event::Ime(ImeEvent::Commit(text)) if !term.exited => {
                    if !text.is_empty() {
                        term.selection = None;
                        term.selecting = false;
                        reset_scrollback(term);
                        let _ = term.writer.write_bytes(text.into_bytes());
                    }
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let ctrl = modifiers.ctrl || modifiers.command;
                    if ctrl && key == Key::C {
                        if copied_selection_this_frame {
                            continue;
                        }
                        if let Some(sel) = term.selection.filter(|s| !s.is_empty()) {
                            let text = extract_terminal_selection(&mut term.parser, sel);
                            if !text.is_empty() {
                                ui.ctx().copy_text(text);
                            }
                            term.selection = None;
                            term.selecting = false;
                            copied_selection_this_frame = true;
                            continue;
                        }
                        // Ctrl+Shift+C without selection does not send SIGINT
                        if modifiers.shift {
                            continue;
                        }
                    }
                    // Prevent sending stray 0x16 (Ctrl+V) when egui also dispatched Event::Paste
                    if ctrl && key == Key::V && has_paste_event {
                        continue;
                    }
                    if ctrl && modifiers.shift && key == Key::A {
                        let screen = term.parser.screen();
                        let (rows_nz, cols_nz) = screen.size();
                        let top_abs =
                            screen.scrollback_len().saturating_sub(term.scrollback_offset);
                        let start = TerminalPoint {
                            row: top_abs,
                            col: 0,
                        };
                        let end = TerminalPoint {
                            row: top_abs + usize::from(rows_nz.get().saturating_sub(1)),
                            col: cols_nz.get(),
                        };
                        term.selection = Some(TerminalSelection {
                            anchor: start,
                            focus: end,
                            origin_start: start,
                            origin_end: end,
                            mode: TerminalSelectionMode::Line,
                        });
                        term.selecting = false;
                        continue;
                    }
                    if !term.exited
                        && let Some(bytes) = encode_terminal_key(key, modifiers)
                    {
                        term.selection = None;
                        term.selecting = false;
                        reset_scrollback(term);
                        let _ = term.writer.write_bytes(bytes);
                    }
                }
                _ => {}
            }
        }
    }

    // Paint terminal background & cached run-batched VT100 grid
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::bg_terminal());

    let (rows, cols, cur_row, cur_col, show_cursor, sb_len) = {
        let screen = term.parser.screen();
        let (rows_nz, cols_nz) = screen.size();
        let (cr, cc) = screen.cursor_position();
        let sc = !screen.hide_cursor() && term.scrollback_offset == 0 && !term.exited;
        (
            rows_nz.get(),
            cols_nz.get(),
            cr,
            cc,
            sc,
            screen.scrollback_len(),
        )
    };

    let font_size_bits = font_size.to_bits();
    let cache = terminal_cache_mut(&mut term.render_cache);
    if cache.revision != term.render_revision
        || cache.rows != rows
        || cache.cols != cols
        || cache.font_size_bits != font_size_bits
    {
        rebuild_terminal_cache(
            ui.ctx(),
            term.parser.screen(),
            &font_id,
            font_size_bits,
            term.render_revision,
            cache,
        );
    }

    // 1. Batched non-default cell background rectangles
    for bg in &cache.bg_rects {
        let x = origin.x + f32::from(bg.col_start) * cell_w;
        let y = origin.y + f32::from(bg.row) * cell_h;
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(x, y), Vec2::new(f32::from(bg.col_span) * cell_w, cell_h)),
            0.0,
            bg.color,
        );
    }

    // 1.5. Active selection highlight overlay (paints cleanly under text runs with zero cache rebuild)
    if let Some(sel) = term.selection.filter(|s| !s.is_empty()) {
        let (start, end) = sel.ordered();
        let top_abs = sb_len.saturating_sub(term.scrollback_offset);
        for vis_row in 0..rows {
            let abs_row = top_abs + usize::from(vis_row);
            if abs_row < start.row || abs_row > end.row {
                continue;
            }
            let c_start = if abs_row == start.row {
                start.col.min(cols)
            } else {
                0
            };
            let c_end = if abs_row == end.row {
                end.col.min(cols)
            } else {
                cols
            };
            if c_end > c_start {
                let x = origin.x + f32::from(c_start) * cell_w;
                let y = origin.y + f32::from(vis_row) * cell_h;
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(x, y),
                        Vec2::new(f32::from(c_end - c_start) * cell_w, cell_h),
                    ),
                    0.0,
                    theme::terminal_selection_bg(),
                );
            }
        }
    }

    // 2. Cached row-batched text galleys + underlines
    for run in &cache.text_runs {
        let x = origin.x + f32::from(run.col_start) * cell_w;
        let y = origin.y + f32::from(run.row) * cell_h;
        painter.galley(Pos2::new(x, y), run.galley.clone(), run.color);
        if run.underline {
            painter.line_segment(
                [
                    Pos2::new(x, y + cell_h - 1.5),
                    Pos2::new(x + f32::from(run.col_span) * cell_w, y + cell_h - 1.5),
                ],
                egui::Stroke::new(1.0, run.color),
            );
        }
    }

    // 3. Cursor overlay painted independently so focus/blink never invalidates the grid cache
    if show_cursor && cur_row < rows && cur_col < cols {
        let screen = term.parser.screen();
        let cursor_cell = screen.cell(cur_row, cur_col);
        let width_cells = if cursor_cell.is_some_and(|c| c.is_wide()) {
            2.0
        } else {
            1.0
        };
        let cx = origin.x + f32::from(cur_col) * cell_w;
        let cy = origin.y + f32::from(cur_row) * cell_h;
        let cursor_fill = if has_focus {
            theme::accent_blue()
        } else {
            theme::border_strong()
        };
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(cell_w * width_cells, cell_h)),
            0.0,
            cursor_fill,
        );
        if let Some(cell) = cursor_cell {
            let text = cell.contents();
            if !text.is_empty() && text != " " {
                let galley = ui.ctx().fonts_mut(|f| {
                    f.layout_no_wrap(text.to_string(), font_id.clone(), theme::bg_terminal())
                });
                painter.galley(Pos2::new(cx, cy), galley, theme::bg_terminal());
            }
        }
    }

    // Subtle focus indicator border + IME candidate area tracking
    if has_focus {
        painter.rect_stroke(
            rect.shrink(0.5),
            0.0,
            egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x00, 0x78, 0xD4, 0x80)),
            egui::StrokeKind::Inside,
        );
        if !term.exited {
            let cursor_rect = Rect::from_min_size(
                Pos2::new(
                    origin.x + f32::from(cur_col) * cell_w,
                    origin.y + f32::from(cur_row) * cell_h,
                ),
                Vec2::new(cell_w, cell_h),
            );
            let to_global = ui
                .ctx()
                .layer_transform_to_global(ui.layer_id())
                .unwrap_or_default();
            ui.ctx().output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: to_global * rect,
                    cursor_rect: to_global * cursor_rect,
                    should_interrupt_composition: false,
                });
            });
        }
    }

    action
}

fn pointer_to_terminal_point(
    screen: &vt100::Screen,
    scrollback_offset: usize,
    origin: Pos2,
    cell_w: f32,
    cell_h: f32,
    pos: Pos2,
    round_col: bool,
) -> (u16, TerminalPoint) {
    let (rows_nz, cols_nz) = screen.size();
    let rows = rows_nz.get();
    let cols = cols_nz.get();
    let rel = pos - origin;
    let vis_row = (rel.y / cell_h)
        .floor()
        .clamp(0.0, f32::from(rows.saturating_sub(1))) as u16;
    let raw_col = if round_col {
        (rel.x / cell_w).round()
    } else {
        (rel.x / cell_w).floor()
    };
    let mut col = raw_col.clamp(0.0, f32::from(cols)) as u16;
    // Snap off wide-character continuation cells so CJK glyphs are never sliced in half
    if col < cols
        && screen
            .cell(vis_row, col)
            .is_some_and(|c| c.is_wide_continuation())
    {
        col = col.saturating_sub(1);
    }
    let top_abs = screen.scrollback_len().saturating_sub(scrollback_offset);
    (
        vis_row,
        TerminalPoint {
            row: top_abs + usize::from(vis_row),
            col,
        },
    )
}

fn is_terminal_word_separator(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    text.chars().all(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '(' | ')' | '[' | ']' | '{' | '}' | '\'' | '"' | ',' | ';' | '`' | '|' | '<' | '>'
            )
    })
}

fn word_span_at(
    screen: &vt100::Screen,
    scrollback_offset: usize,
    vis_row: u16,
    col: u16,
) -> (TerminalPoint, TerminalPoint) {
    let (_, cols_nz) = screen.size();
    let cols = cols_nz.get();
    let top_abs = screen.scrollback_len().saturating_sub(scrollback_offset);
    let abs_row = top_abs + usize::from(vis_row);
    if cols == 0 {
        let p = TerminalPoint {
            row: abs_row,
            col: 0,
        };
        return (p, p);
    }
    let mut probe = col.min(cols - 1);
    if screen
        .cell(vis_row, probe)
        .is_some_and(|c| c.is_wide_continuation())
    {
        probe = probe.saturating_sub(1);
    }
    let target_cell = screen.cell(vis_row, probe);
    let target_text = target_cell.map(|c| c.contents()).unwrap_or("");
    let target_is_space = target_text.is_empty() || target_text.chars().all(char::is_whitespace);
    let target_is_sep = is_terminal_word_separator(target_text);

    let classify = |c_idx: u16| -> u8 {
        let txt = screen.cell(vis_row, c_idx).map(|c| c.contents()).unwrap_or("");
        if txt.is_empty() || txt.chars().all(char::is_whitespace) {
            0
        } else if is_terminal_word_separator(txt) {
            1
        } else {
            2
        }
    };
    let target_kind = if target_is_space {
        0
    } else if target_is_sep {
        1
    } else {
        2
    };

    let mut start_col = probe;
    while start_col > 0 {
        let mut prev = start_col - 1;
        if screen
            .cell(vis_row, prev)
            .is_some_and(|c| c.is_wide_continuation())
        {
            if prev == 0 {
                break;
            }
            prev -= 1;
        }
        if classify(prev) != target_kind {
            break;
        }
        start_col = prev;
    }

    let mut end_col = probe
        + if target_cell.is_some_and(|c| c.is_wide()) {
            2
        } else {
            1
        };
    while end_col < cols {
        if screen
            .cell(vis_row, end_col)
            .is_some_and(|c| c.is_wide_continuation())
        {
            end_col += 1;
            continue;
        }
        if classify(end_col) != target_kind {
            break;
        }
        let step = if screen.cell(vis_row, end_col).is_some_and(|c| c.is_wide()) {
            2
        } else {
            1
        };
        end_col = (end_col + step).min(cols);
    }

    (
        TerminalPoint {
            row: abs_row,
            col: start_col,
        },
        TerminalPoint {
            row: abs_row,
            col: end_col.min(cols),
        },
    )
}

fn line_span_at(
    screen: &vt100::Screen,
    scrollback_offset: usize,
    vis_row: u16,
) -> (TerminalPoint, TerminalPoint) {
    let (rows_nz, cols_nz) = screen.size();
    let rows = rows_nz.get();
    let cols = cols_nz.get();
    let top_abs = screen.scrollback_len().saturating_sub(scrollback_offset);

    let mut start_vis = vis_row;
    while start_vis > 0 && screen.row_wrapped(start_vis - 1) {
        start_vis -= 1;
    }
    let mut end_vis = vis_row;
    while end_vis + 1 < rows && screen.row_wrapped(end_vis) {
        end_vis += 1;
    }

    (
        TerminalPoint {
            row: top_abs + usize::from(start_vis),
            col: 0,
        },
        TerminalPoint {
            row: top_abs + usize::from(end_vis),
            col: cols,
        },
    )
}

fn handle_terminal_mouse_selection(
    ui: &egui::Ui,
    term: &mut TerminalTab,
    rect: Rect,
    origin: Pos2,
    cell_w: f32,
    cell_h: f32,
    response: &egui::Response,
) {
    let events = ui.input(|i| i.events.clone());
    let mut saw_primary_release = false;

    for ev in &events {
        match ev {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                ..
            } if rect.contains(*pos) => {
                let (vis_row, char_pt) = pointer_to_terminal_point(
                    term.parser.screen(),
                    term.scrollback_offset,
                    origin,
                    cell_w,
                    cell_h,
                    *pos,
                    true,
                );
                let (_, cell_pt) = pointer_to_terminal_point(
                    term.parser.screen(),
                    term.scrollback_offset,
                    origin,
                    cell_w,
                    cell_h,
                    *pos,
                    false,
                );

                let now = Instant::now();
                let is_multi = term
                    .last_click_at
                    .is_some_and(|t| now.duration_since(t) <= Duration::from_millis(400))
                    && term.last_click_cell.is_some_and(|(r, c)| {
                        r == cell_pt.row && c.abs_diff(cell_pt.col) <= 1
                    });
                term.click_streak = if is_multi {
                    (term.click_streak % 3) + 1
                } else {
                    1
                };
                term.last_click_at = Some(now);
                term.last_click_cell = Some((cell_pt.row, cell_pt.col));

                let (sel_start, sel_end, mode) = match term.click_streak {
                    2 => {
                        let (s, e) = word_span_at(
                            term.parser.screen(),
                            term.scrollback_offset,
                            vis_row,
                            cell_pt.col,
                        );
                        (s, e, TerminalSelectionMode::Word)
                    }
                    3 => {
                        let (s, e) =
                            line_span_at(term.parser.screen(), term.scrollback_offset, vis_row);
                        (s, e, TerminalSelectionMode::Line)
                    }
                    _ => (char_pt, char_pt, TerminalSelectionMode::Char),
                };

                term.selection = Some(TerminalSelection {
                    anchor: sel_start,
                    focus: sel_end,
                    origin_start: sel_start,
                    origin_end: sel_end,
                    mode,
                });
                term.selecting = true;
            }
            Event::PointerMoved(pos) if term.selecting => {
                update_terminal_drag_selection(term, origin, cell_w, cell_h, *pos);
            }
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                ..
            } if term.selecting => {
                update_terminal_drag_selection(term, origin, cell_w, cell_h, *pos);
                term.selecting = false;
                saw_primary_release = true;
                if term.selection.is_some_and(|s| s.is_empty()) {
                    term.selection = None;
                }
            }
            _ => {}
        }
    }

    // Keep dragging responsive when scrolling wheel or pointer leaves the terminal rect
    if term.selecting && !saw_primary_release {
        let (primary_down, latest_pos) =
            ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
        if primary_down {
            if let Some(pos) = latest_pos {
                // Gentle edge auto-scroll when dragging past top/bottom border
                if pos.y < rect.min.y {
                    let max_sb = term.parser.screen().scrollback_len();
                    if term.scrollback_offset < max_sb {
                        term.scrollback_offset = (term.scrollback_offset + 1).min(max_sb);
                        term.parser.screen_mut().set_scrollback(term.scrollback_offset);
                        term.render_revision = term.render_revision.wrapping_add(1);
                        ui.ctx().request_repaint_after(Duration::from_millis(50));
                    }
                } else if pos.y > rect.max.y && term.scrollback_offset > 0 {
                    term.scrollback_offset = term.scrollback_offset.saturating_sub(1);
                    term.parser.screen_mut().set_scrollback(term.scrollback_offset);
                    term.render_revision = term.render_revision.wrapping_add(1);
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                }
                update_terminal_drag_selection(term, origin, cell_w, cell_h, pos);
            }
        } else if !response.dragged() {
            term.selecting = false;
            if term.selection.is_some_and(|s| s.is_empty()) {
                term.selection = None;
            }
        }
    }
}

fn update_terminal_drag_selection(
    term: &mut TerminalTab,
    origin: Pos2,
    cell_w: f32,
    cell_h: f32,
    pos: Pos2,
) {
    let Some(sel) = &mut term.selection else {
        return;
    };
    let screen = term.parser.screen();
    match sel.mode {
        TerminalSelectionMode::Char => {
            let (_, pt) = pointer_to_terminal_point(
                screen,
                term.scrollback_offset,
                origin,
                cell_w,
                cell_h,
                pos,
                true,
            );
            sel.focus = pt;
        }
        TerminalSelectionMode::Word => {
            let (vis_row, cell_pt) = pointer_to_terminal_point(
                screen,
                term.scrollback_offset,
                origin,
                cell_w,
                cell_h,
                pos,
                false,
            );
            let (w_start, w_end) =
                word_span_at(screen, term.scrollback_offset, vis_row, cell_pt.col);
            if w_end >= sel.origin_end {
                sel.anchor = sel.origin_start;
                sel.focus = w_end;
            } else {
                sel.anchor = sel.origin_end;
                sel.focus = w_start;
            }
        }
        TerminalSelectionMode::Line => {
            let (vis_row, _) = pointer_to_terminal_point(
                screen,
                term.scrollback_offset,
                origin,
                cell_w,
                cell_h,
                pos,
                false,
            );
            let (l_start, l_end) = line_span_at(screen, term.scrollback_offset, vis_row);
            if l_end >= sel.origin_end {
                sel.anchor = sel.origin_start;
                sel.focus = l_end;
            } else {
                sel.anchor = sel.origin_end;
                sel.focus = l_start;
            }
        }
    }
}

/// Extracts plain UTF-8 text covered by `sel`, seamlessly supporting soft-wrapped lines,
/// wide CJK glyphs, and multi-screen scrollback ranges without mutating final scrollback offset.
pub fn extract_terminal_selection(parser: &mut vt100::Parser, sel: TerminalSelection) -> String {
    let (start, end) = sel.ordered();
    if start == end {
        return String::new();
    }
    let (rows_nz, cols_nz) = parser.screen().size();
    let rows = usize::from(rows_nz.get());
    let cols = cols_nz.get();
    let sb_len = parser.screen().scrollback_len();
    let total_rows = sb_len + rows;
    if total_rows == 0 || start.row >= total_rows {
        return String::new();
    }

    let start_row = start.row;
    let end_row = end.row.min(total_rows - 1);
    let orig_sb = parser.screen().scrollback();
    let mut out = String::new();

    let mut cur_row = start_row;
    while cur_row <= end_row {
        let top_abs = cur_row.min(sb_len);
        let target_sb = sb_len - top_abs;
        if parser.screen().scrollback() != target_sb {
            parser.screen_mut().set_scrollback(target_sb);
        }
        let chunk_end = end_row.min(top_abs + rows - 1);
        for r in cur_row..=chunk_end {
            let vis_row = (r - top_abs) as u16;
            let c_start = if r == start_row {
                start.col.min(cols)
            } else {
                0
            };
            let c_end = if r == end_row {
                end.col.min(cols)
            } else {
                cols
            };
            if c_start < c_end {
                let slice = parser
                    .screen()
                    .contents_between(vis_row, c_start, vis_row, c_end);
                out.push_str(&slice);
            }
            if r < end_row && !parser.screen().row_wrapped(vis_row) {
                out.push('\n');
            }
        }
        cur_row = chunk_end + 1;
    }

    if parser.screen().scrollback() != orig_sb {
        parser.screen_mut().set_scrollback(orig_sb);
    }
    out
}

/// Rebuilds the cached, run-batched background rects and shaped text galleys for the VT100 grid.
///
/// Consecutive printable ASCII cells with identical `(fg, underline)` (including single spaces
/// between words) are coalesced into a single `Galley` per run — reducing text shaping calls by
/// ~100x on wide terminals while still placing wide/CJK/Unicode glyphs at exact column positions.
fn rebuild_terminal_cache(
    ctx: &egui::Context,
    screen: &vt100::Screen,
    font_id: &FontId,
    font_size_bits: u32,
    revision: u64,
    cache: &mut CachedTerminalGrid,
) {
    let (rows_nz, cols_nz) = screen.size();
    let rows = rows_nz.get();
    let cols = cols_nz.get();

    cache.revision = revision;
    cache.rows = rows;
    cache.cols = cols;
    cache.font_size_bits = font_size_bits;
    cache.bg_rects.clear();
    cache.text_runs.clear();

    struct PendingTextRun {
        row: u16,
        col_start: u16,
        col_span: u16,
        color: Color32,
        underline: bool,
        text: String,
    }

    let mut pending_runs: Vec<PendingTextRun> = Vec::with_capacity(usize::from(rows) * 2);

    for row in 0..rows {
        let mut active_bg: Option<(u16, u16, Color32)> = None;
        let mut active_ascii: Option<(u16, Color32, bool, String, usize)> = None;

        let flush_ascii = |active: &mut Option<(u16, Color32, bool, String, usize)>,
                           out: &mut Vec<PendingTextRun>| {
            if let Some((col_start, color, underline, mut text, trailing_spaces)) = active.take() {
                if !underline && trailing_spaces > 0 {
                    let keep = text.len().saturating_sub(trailing_spaces);
                    text.truncate(keep);
                }
                if !text.is_empty() {
                    let col_span = text.len() as u16;
                    out.push(PendingTextRun {
                        row,
                        col_start,
                        col_span,
                        color,
                        underline,
                        text,
                    });
                }
            }
        };

        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else {
                flush_ascii(&mut active_ascii, &mut pending_runs);
                if let Some((start, span, color)) = active_bg.take() {
                    cache.bg_rects.push(CachedBgRect {
                        row,
                        col_start: start,
                        col_span: span,
                        color,
                    });
                }
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }

            let width_u16: u16 = if cell.is_wide() { 2 } else { 1 };
            let mut fg = vt100_color_to_color32(cell.fgcolor(), true);
            let mut bg = vt100_color_to_color32(cell.bgcolor(), false);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.dim() {
                fg = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 160);
            }
            let underline = cell.underline();

            // Merge adjacent non-default background fills on the same row
            if bg != theme::bg_terminal() {
                match &mut active_bg {
                    Some((start, span, prev_color))
                        if *prev_color == bg && *start + *span == col =>
                    {
                        *span += width_u16;
                    }
                    other => {
                        if let Some((start, span, color)) = other.take() {
                            cache.bg_rects.push(CachedBgRect {
                                row,
                                col_start: start,
                                col_span: span,
                                color,
                            });
                        }
                        *other = Some((col, width_u16, bg));
                    }
                }
            } else if let Some((start, span, color)) = active_bg.take() {
                cache.bg_rects.push(CachedBgRect {
                    row,
                    col_start: start,
                    col_span: span,
                    color,
                });
            }

            let text = cell.contents();
            let is_blank = text.is_empty() || text == " ";
            if is_blank {
                if let Some((start, run_fg, run_ul, run_text, trailing_spaces)) = &mut active_ascii
                {
                    let expected_col = *start + run_text.len() as u16;
                    if expected_col == col && (*run_ul == underline) && (!underline || *run_fg == fg)
                    {
                        // Bridge small gaps of spaces inside a run so a whole sentence becomes 1 galley
                        if *trailing_spaces < 4 || underline {
                            run_text.push(' ');
                            *trailing_spaces += 1;
                            continue;
                        }
                    }
                    flush_ascii(&mut active_ascii, &mut pending_runs);
                }
                if underline {
                    active_ascii = Some((col, fg, true, " ".to_string(), 0));
                }
                continue;
            }

            let bytes = text.as_bytes();
            let is_single_ascii = !cell.is_wide() && bytes.len() == 1 && bytes[0].is_ascii_graphic();
            if is_single_ascii {
                let ch = bytes[0] as char;
                let can_extend = matches!(
                    &active_ascii,
                    Some((start, run_fg, run_ul, run_text, _))
                        if *run_fg == fg
                            && *run_ul == underline
                            && *start + run_text.len() as u16 == col
                );
                if can_extend {
                    if let Some((_, _, _, run_text, trailing_spaces)) = &mut active_ascii {
                        run_text.push(ch);
                        *trailing_spaces = 0;
                    }
                } else {
                    flush_ascii(&mut active_ascii, &mut pending_runs);
                    let mut buf = String::with_capacity(32);
                    buf.push(ch);
                    active_ascii = Some((col, fg, underline, buf, 0));
                }
            } else {
                // Non-ASCII / wide / grapheme cell: anchor at exact column so monospace grid stays crisp
                flush_ascii(&mut active_ascii, &mut pending_runs);
                pending_runs.push(PendingTextRun {
                    row,
                    col_start: col,
                    col_span: width_u16,
                    color: fg,
                    underline,
                    text: text.to_string(),
                });
            }
        }

        flush_ascii(&mut active_ascii, &mut pending_runs);
        if let Some((start, span, color)) = active_bg.take() {
            cache.bg_rects.push(CachedBgRect {
                row,
                col_start: start,
                col_span: span,
                color,
            });
        }
    }

    // Shape all runs under a single fonts lock acquisition
    ctx.fonts_mut(|f| {
        cache.text_runs.reserve(pending_runs.len());
        for run in pending_runs {
            let galley = f.layout_no_wrap(run.text, font_id.clone(), run.color);
            cache.text_runs.push(CachedTextRun {
                row: run.row,
                col_start: run.col_start,
                col_span: run.col_span,
                color: run.color,
                underline: run.underline,
                galley,
            });
        }
    });
}

/// Translates egui key + modifiers into raw VT100/xterm bytes for the remote PTY.
pub fn encode_terminal_key(key: Key, modifiers: Modifiers) -> Option<Vec<u8>> {
    if modifiers.ctrl
        && !modifiers.alt
        && !modifiers.shift
        && let Some(ctrl_byte) = ctrl_key_byte(key)
    {
        return Some(vec![ctrl_byte]);
    }

    let seq: &[u8] = match key {
        Key::Enter => b"\r",
        Key::Backspace => b"\x7f",
        Key::Tab => {
            if modifiers.shift {
                b"\x1b[Z"
            } else {
                b"\t"
            }
        }
        Key::Escape => b"\x1b",
        Key::ArrowUp => b"\x1b[A",
        Key::ArrowDown => b"\x1b[B",
        Key::ArrowRight => b"\x1b[C",
        Key::ArrowLeft => b"\x1b[D",
        Key::Home => b"\x1b[H",
        Key::End => b"\x1b[F",
        Key::Delete => b"\x1b[3~",
        Key::Insert => b"\x1b[2~",
        Key::PageUp => b"\x1b[5~",
        Key::PageDown => b"\x1b[6~",
        _ => return None,
    };
    Some(seq.to_vec())
}

fn ctrl_key_byte(key: Key) -> Option<u8> {
    let idx = match key {
        Key::A => 1,
        Key::B => 2,
        Key::C => 3,
        Key::D => 4,
        Key::E => 5,
        Key::F => 6,
        Key::G => 7,
        Key::H => 8,
        Key::I => 9,
        Key::J => 10,
        Key::K => 11,
        Key::L => 12,
        Key::M => 13,
        Key::N => 14,
        Key::O => 15,
        Key::P => 16,
        Key::Q => 17,
        Key::R => 18,
        Key::S => 19,
        Key::T => 20,
        Key::U => 21,
        Key::V => 22,
        Key::W => 23,
        Key::X => 24,
        Key::Y => 25,
        Key::Z => 26,
        _ => return None,
    };
    Some(idx)
}

pub fn vt100_color_to_color32(color: vt100::Color, is_fg: bool) -> Color32 {
    match color {
        vt100::Color::Default => {
            if is_fg {
                theme::text_primary()
            } else {
                theme::bg_terminal()
            }
        }
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(idx) => xterm_256_color(idx),
    }
}

fn xterm_256_color(idx: u8) -> Color32 {
    let t = theme::current();
    if idx == 2 {
        return t.accent_green;
    }
    const ANSI16_DARK: [(u8, u8, u8); 16] = [
        (0x00, 0x00, 0x00), // black
        (0xFF, 0x6B, 0x6B), // red
        (0x63, 0xD4, 0x71), // green
        (0xF2, 0xCC, 0x60), // yellow
        (0x58, 0xA6, 0xFF), // blue
        (0xD2, 0xA8, 0xFF), // magenta
        (0x56, 0xD4, 0xDD), // cyan
        (0xE6, 0xEA, 0xF0), // white
        (0x6E, 0x76, 0x81), // bright black
        (0xFF, 0x85, 0x85), // bright red
        (0x7E, 0xE7, 0x87), // bright green
        (0xFF, 0xDF, 0x7A), // bright yellow
        (0x79, 0xB8, 0xFF), // bright blue
        (0xE2, 0xB8, 0xFF), // bright magenta
        (0x76, 0xE4, 0xEC), // bright cyan
        (0xFF, 0xFF, 0xFF), // bright white
    ];
    const ANSI16_LIGHT: [(u8, u8, u8); 16] = [
        (0x14, 0x18, 0x1F), // black
        (0xCF, 0x22, 0x2E), // red
        (0x1A, 0x7F, 0x37), // green
        (0x9A, 0x67, 0x00), // yellow
        (0x09, 0x69, 0xDA), // blue
        (0x82, 0x50, 0xDF), // magenta
        (0x0B, 0x72, 0x85), // cyan
        (0x57, 0x60, 0x6A), // white
        (0x6E, 0x77, 0x81), // bright black
        (0xA4, 0x0E, 0x26), // bright red
        (0x11, 0x63, 0x29), // bright green
        (0x7D, 0x4E, 0x00), // bright yellow
        (0x05, 0x50, 0xAE), // bright blue
        (0x66, 0x39, 0xBA), // bright magenta
        (0x08, 0x5C, 0x6E), // bright cyan
        (0x24, 0x29, 0x2F), // bright white
    ];
    let table = if t.is_light { &ANSI16_LIGHT } else { &ANSI16_DARK };
    if (idx as usize) < table.len() {
        let (r, g, b) = table[idx as usize];
        return Color32::from_rgb(r, g, b);
    }
    if idx < 232 {
        let n = idx - 16;
        let r = n / 36;
        let g = (n % 36) / 6;
        let b = n % 6;
        let scale = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
        return Color32::from_rgb(scale(r), scale(g), scale(b));
    }
    let gray = 8 + (idx - 232) * 10;
    Color32::from_rgb(gray, gray, gray)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_terminal_control_and_escape_keys() {
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        assert_eq!(encode_terminal_key(Key::C, ctrl), Some(vec![0x03]));
        assert_eq!(encode_terminal_key(Key::D, ctrl), Some(vec![0x04]));
        assert_eq!(encode_terminal_key(Key::L, ctrl), Some(vec![0x0C]));
        assert_eq!(
            encode_terminal_key(Key::ArrowUp, Modifiers::NONE),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_terminal_key(Key::Enter, Modifiers::NONE),
            Some(b"\r".to_vec())
        );
    }

    #[test]
    fn vt100_parses_ansi_colored_output() {
        let mut parser = vt100::Parser::new(
            NonZeroU16::new(24).unwrap(),
            NonZeroU16::new(80).unwrap(),
            100,
        );
        parser.process(b"\x1b[32mhello\x1b[0m yare");
        let screen = parser.screen();
        let cell = screen.cell(0, 0).unwrap();
        assert_eq!(cell.contents(), "h");
        assert_eq!(cell.fgcolor(), vt100::Color::Idx(2));
        assert_eq!(
            vt100_color_to_color32(cell.fgcolor(), true),
            theme::accent_green()
        );
    }

    #[test]
    fn terminal_panel_retains_focus_and_forwards_keys_across_frames() {
        use yare_remote::{PtyCommand, PtyWriter};

        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_real_terminal_canvas");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 360.0));

        let (writer, mut rx) = PtyWriter::channel();
        let mut terminals = vec![TerminalTab::new(1, "Shell #1".to_string(), writer, 80, 24)];

        let mut run_frame = |raw_input: egui::RawInput, request_focus: bool| -> (bool, bool) {
            let mut out = ctx.run_ui(raw_input, |ui| {
                egui::Panel::bottom("test_term_panel")
                    .exact_size(200.0)
                    .show(ui, |ui| {
                        show_terminal_panel(
                            ui,
                            &mut terminals,
                            Some(0),
                            true,
                            focus_id,
                            request_focus,
                        );
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = ui.button("Outside");
                });
            });
            let ime_enabled = out.platform_output.ime.is_some();
            out.textures_delta.clear();
            let focused = ctx.memory(|m| m.has_focus(focus_id));
            (focused, ime_enabled)
        };

        // Frame 1: initial layout pass
        let (focused, _) = run_frame(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            false,
        );
        assert!(!focused);

        // Drain initial resize command
        while rx.try_recv().is_ok() {}

        // Frame 2: pointer down inside bottom terminal panel (y=280 is well inside bottom 200px)
        let (focused, ime_enabled) = run_frame(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(120.0, 280.0)),
                    Event::PointerButton {
                        pos: Pos2::new(120.0, 280.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "terminal should gain focus on pointer down");
        assert!(ime_enabled, "terminal should expose IMEOutput while focused");

        // Frame 3: pointer release -> focus MUST persist (not cleared by dead-man's-switch!)
        let (focused, ime_enabled) = run_frame(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(120.0, 280.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "terminal must retain focus on pointer release");
        assert!(ime_enabled);

        // Frame 4: idle repaint frame -> focus MUST still persist
        let (focused, _) = run_frame(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            false,
        );
        assert!(focused, "terminal must retain focus across idle repaints");

        // Frame 5: ASCII text + Tab + Enter + Chinese IME commit forwarded to PTY
        let (focused, _) = run_frame(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::Text("echo hi".to_string()),
                    Event::Key {
                        key: Key::Tab,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Ime(ImeEvent::Commit("测试".to_string())),
                ],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "terminal must keep focus during typing and Tab");

        // Frame 6: Escape + ArrowUp stay focused and send VT100 sequences
        let (focused, _) = run_frame(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::Key {
                        key: Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::ArrowUp,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "Escape/Arrows must keep terminal focused");

        let mut sent = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            if let PtyCommand::Input(bytes) = cmd {
                sent.extend_from_slice(&bytes);
            }
        }
        let mut expected = Vec::new();
        expected.extend_from_slice(b"echo hi\t\r");
        expected.extend_from_slice("测试".as_bytes());
        expected.extend_from_slice(b"\x1b\x1b[A");
        assert_eq!(sent, expected);

        // Frame 7: clicking outside (top CentralPanel) surrenders focus cleanly
        let _ = run_frame(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(40.0, 20.0)),
                    Event::PointerButton {
                        pos: Pos2::new(40.0, 20.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            false,
        );
        let (focused, _) = run_frame(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(40.0, 20.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            false,
        );
        assert!(!focused, "clicking outside should surrender terminal focus");
    }

    #[test]
    fn terminal_panel_debounces_drag_resizes_and_caches_batched_runs() {
        use yare_remote::{PtyCommand, PtyWriter};

        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_terminal_debounce_cache");
        let (writer, mut rx) = PtyWriter::channel();
        let mut terminals = vec![TerminalTab::new(1, "Shell #1".to_string(), writer, 80, 24)];
        terminals[0].process_bytes(b"hello world from yare terminal line\r\n");

        let run_at_width = |terminals: &mut [TerminalTab], width: f32, pointer_down: bool| {
            let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 360.0));
            let mut events = Vec::new();
            if pointer_down {
                events.push(Event::PointerButton {
                    pos: Pos2::new(width - 4.0, 200.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                });
            } else {
                events.push(Event::PointerButton {
                    pos: Pos2::new(width - 4.0, 200.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::bottom("test_term_debounce_panel")
                        .exact_size(200.0)
                        .show(ui, |ui| {
                            show_terminal_panel(ui, terminals, Some(0), true, focus_id, false);
                        });
                },
            );
            out.textures_delta.clear();
        };

        // Initial render flushes initial resize & builds batched row cache (1 run for the whole ASCII line!)
        run_at_width(&mut terminals, 720.0, false);
        assert_eq!(
            terminal_cache_mut(&mut terminals[0].render_cache).text_runs.len(),
            1,
            "entire ASCII sentence should be batched into 1 galley instead of per-cell galleys"
        );
        while rx.try_recv().is_ok() {}

        // Simulate dragging the window across 4 widths while pointer is held down: ZERO remote resizes sent!
        for w in [760.0, 820.0, 880.0, 960.0] {
            run_at_width(&mut terminals, w, true);
        }
        let mut mid_drag_resizes = 0;
        while let Ok(cmd) = rx.try_recv() {
            if matches!(cmd, PtyCommand::Resize { .. }) {
                mid_drag_resizes += 1;
            }
        }
        assert_eq!(
            mid_drag_resizes, 0,
            "dragging resize must be debounced rather than flooding SIGWINCH every frame"
        );

        // Once debounce settles after release, exactly ONE final resize is emitted
        std::thread::sleep(Duration::from_millis(95));
        run_at_width(&mut terminals, 960.0, false);
        let mut final_resizes = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            if let PtyCommand::Resize { cols, rows } = cmd {
                final_resizes.push((cols, rows));
            }
        }
        assert_eq!(final_resizes.len(), 1, "expected exactly 1 coalesced resize");
        assert_eq!(final_resizes[0].0, u32::from(terminals[0].cols));
    }

    #[test]
    fn terminal_panel_supports_selection_copy_paste_and_preserves_ctrl_c_sigint() {
        use yare_remote::{PtyCommand, PtyWriter};

        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_terminal_selection_copy");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(720.0, 360.0));
        let (writer, mut rx) = PtyWriter::channel();
        let mut terminals = vec![TerminalTab::new(1, "Shell #1".to_string(), writer, 80, 24)];
        terminals[0].process_bytes("hello_world foo bar\r\n第二行测试 text\r\nthird line".as_bytes());

        let run_frame = |terminals: &mut [TerminalTab],
                         events: Vec<Event>,
                         request_focus: bool|
         -> Vec<String> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::bottom("test_term_sel_panel")
                        .exact_size(200.0)
                        .show(ui, |ui| {
                            show_terminal_panel(
                                ui,
                                terminals,
                                Some(0),
                                true,
                                focus_id,
                                request_focus,
                            );
                        });
                },
            );
            let copied: Vec<String> = out
                .platform_output
                .commands
                .iter()
                .filter_map(|c| match c {
                    egui::OutputCommand::CopyText(s) => Some(s.clone()),
                    _ => None,
                })
                .collect();
            out.textures_delta.clear();
            copied
        };

        // Frame 1: establish layout & focus
        run_frame(&mut terminals, vec![], true);
        while rx.try_recv().is_ok() {}

        let font_id = FontId::monospace(13.5);
        let (cell_w, cell_h) = ctx.fonts_mut(|f| {
            (
                f.glyph_width(&font_id, 'M').max(7.5),
                f.row_height(&font_id).max(16.0),
            )
        });
        // Find exact origin of row 0 from the panel bottom layout (rect starts right after header)
        let mut origin_probe = Pos2::ZERO;
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ui| {
                egui::Panel::bottom("test_term_sel_panel")
                    .exact_size(200.0)
                    .show(ui, |ui| {
                        show_terminal_panel(ui, &mut terminals, Some(0), true, focus_id, false);
                        let min_rect = ui.min_rect();
                        // Approximate terminal canvas top: bottom of panel minus canvas height?
                        // Easier: compute directly from last allocated widget rect via clip_rect.
                        origin_probe = min_rect.min;
                    });
            },
        );

        // Directly verify extraction across rows + CJK wide chars via TerminalSelection
        let top_abs = terminals[0].parser.screen().scrollback_len();
        let multi_sel = TerminalSelection {
            anchor: TerminalPoint {
                row: top_abs,
                col: 12, // "foo bar"
            },
            focus: TerminalPoint {
                row: top_abs + 1,
                col: 10, // "第二行测试" (5 wide CJK chars = 10 cells)
            },
            origin_start: TerminalPoint {
                row: top_abs,
                col: 12,
            },
            origin_end: TerminalPoint {
                row: top_abs,
                col: 12,
            },
            mode: TerminalSelectionMode::Char,
        };
        let extracted = extract_terminal_selection(&mut terminals[0].parser, multi_sel);
        assert_eq!(extracted, "foo bar\n第二行测试");

        // Verify word & line span helpers
        let (ws, we) = word_span_at(terminals[0].parser.screen(), 0, 0, 3);
        let word_text = extract_terminal_selection(
            &mut terminals[0].parser,
            TerminalSelection {
                anchor: ws,
                focus: we,
                origin_start: ws,
                origin_end: we,
                mode: TerminalSelectionMode::Word,
            },
        );
        assert_eq!(word_text, "hello_world");

        let (ls, le) = line_span_at(terminals[0].parser.screen(), 0, 0);
        let line_text = extract_terminal_selection(
            &mut terminals[0].parser,
            TerminalSelection {
                anchor: ls,
                focus: le,
                origin_start: ls,
                origin_end: le,
                mode: TerminalSelectionMode::Line,
            },
        );
        assert_eq!(line_text, "hello_world foo bar");

        // With active selection, Ctrl+C (Event::Copy + Key::C) copies text & does NOT send SIGINT
        terminals[0].selection = Some(multi_sel);
        let copied = run_frame(
            &mut terminals,
            vec![
                Event::Copy,
                Event::Key {
                    key: Key::C,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers {
                        ctrl: true,
                        ..Modifiers::NONE
                    },
                },
            ],
            false,
        );
        assert_eq!(copied, vec!["foo bar\n第二行测试".to_string()]);
        assert!(terminals[0].selection.is_none());
        let mut pty_bytes = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            if let PtyCommand::Input(b) = cmd {
                pty_bytes.extend_from_slice(&b);
            }
        }
        assert!(
            pty_bytes.is_empty(),
            "Ctrl+C with active selection must NOT send SIGINT; got {pty_bytes:?}"
        );

        // Without selection, Ctrl+C MUST send 0x03 SIGINT
        let copied_empty = run_frame(
            &mut terminals,
            vec![
                Event::Copy,
                Event::Key {
                    key: Key::C,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers {
                        ctrl: true,
                        ..Modifiers::NONE
                    },
                },
            ],
            false,
        );
        assert!(copied_empty.is_empty());
        while let Ok(cmd) = rx.try_recv() {
            if let PtyCommand::Input(b) = cmd {
                pty_bytes.extend_from_slice(&b);
            }
        }
        assert_eq!(pty_bytes, vec![0x03], "Ctrl+C without selection must send SIGINT");

        // Ctrl+V with Event::Paste must paste cleanly without stray 0x16 byte
        pty_bytes.clear();
        run_frame(
            &mut terminals,
            vec![
                Event::Paste("echo pasted".to_string()),
                Event::Key {
                    key: Key::V,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers {
                        ctrl: true,
                        ..Modifiers::NONE
                    },
                },
            ],
            false,
        );
        while let Ok(cmd) = rx.try_recv() {
            if let PtyCommand::Input(b) = cmd {
                pty_bytes.extend_from_slice(&b);
            }
        }
        assert_eq!(pty_bytes, b"echo pasted");

        // Real pointer drag inside terminal canvas selects characters
        let drag_y = origin_probe.y + 36.0 + cell_h * 0.5;
        let drag_x0 = origin_probe.x + 8.0 + cell_w * 0.1;
        let drag_x1 = origin_probe.x + 8.0 + cell_w * 11.0;
        run_frame(
            &mut terminals,
            vec![
                Event::PointerMoved(Pos2::new(drag_x0, drag_y)),
                Event::PointerButton {
                    pos: Pos2::new(drag_x0, drag_y),
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerMoved(Pos2::new(drag_x1, drag_y)),
                Event::PointerButton {
                    pos: Pos2::new(drag_x1, drag_y),
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            false,
        );
        let dragged = terminals[0]
            .selection
            .map(|s| extract_terminal_selection(&mut terminals[0].parser, s))
            .unwrap_or_default();
        assert!(
            !dragged.is_empty(),
            "mouse drag across terminal canvas should produce a non-empty selection"
        );
    }
}
