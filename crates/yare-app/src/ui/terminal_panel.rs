use std::num::NonZeroU16;
use std::time::{Duration, Instant};

use egui::{Color32, Event, FontId, Id, ImeEvent, Key, Modifiers, Pos2, Rect, RichText, Sense, Vec2};

use crate::state::{CachedBgRect, CachedTerminalGrid, CachedTextRun, TerminalTab};
use crate::ui::theme;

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
                .color(theme::TEXT_BRIGHT),
        );
        // Active bottom panel underline
        ui.painter().line_segment(
            [
                Pos2::new(tab_resp.rect.min.x, tab_resp.rect.max.y + 3.0),
                Pos2::new(tab_resp.rect.max.x, tab_resp.rect.max.y + 3.0),
            ],
            egui::Stroke::new(1.5, theme::ACCENT_BLUE),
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
                        theme::TEXT_BRIGHT
                    } else {
                        theme::TEXT_SECONDARY
                    }),
                )
                .clicked()
            {
                action = Some(TerminalPanelAction::SelectTerminal(idx));
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("×").size(12.0).color(theme::TEXT_MUTED))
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
                    egui::Button::new(RichText::new("×").size(14.0).color(theme::TEXT_SECONDARY))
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
                                .color(theme::TEXT_PRIMARY),
                        )
                        .frame(false),
                    )
                    .clicked()
            {
                action = Some(TerminalPanelAction::NewTerminal);
            }
        });
    });

    let sep = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [Pos2::new(sep.min.x, sep.min.y), Pos2::new(sep.max.x, sep.min.y)],
        egui::Stroke::new(1.0, theme::BORDER_SUBTLE),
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
                        .color(theme::TEXT_MUTED),
                );
            }
        });
        return action;
    };

    let term = &mut terminals[active_idx];
    let avail = ui.available_size().max(Vec2::new(64.0, 48.0));
    let (_, rect) = ui.allocate_space(avail);
    let response = ui.interact(rect, terminal_focus_id, Sense::click());

    let should_focus = request_focus
        || matches!(action, Some(TerminalPanelAction::SelectTerminal(_)))
        || response.clicked()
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

    let font_size = 13.5f32;
    let font_id = FontId::monospace(font_size);
    let (cell_w, cell_h) = ui.ctx().fonts_mut(|f| {
        let w = f.glyph_width(&font_id, 'M').max(7.5);
        let h = f.row_height(&font_id).max(16.0);
        (w, h)
    });

    let pad_x = 8.0;
    let pad_y = 6.0;
    let usable_w = (rect.width() - pad_x * 2.0).max(cell_w * 10.0);
    let usable_h = (rect.height() - pad_y * 2.0).max(cell_h * 2.0);
    let desired_cols = (usable_w / cell_w).floor().clamp(10.0, 400.0) as u16;
    let desired_rows = (usable_h / cell_h).floor().clamp(2.0, 120.0) as u16;

    if desired_cols != term.cols || desired_rows != term.rows {
        term.cols = desired_cols;
        term.rows = desired_rows;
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
    if response.hovered() {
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

    // Forward keyboard & paste input to remote PTY when focused
    if has_focus && !term.exited {
        let reset_scrollback = |term: &mut TerminalTab| {
            if term.scrollback_offset != 0 {
                term.scrollback_offset = 0;
                term.parser.screen_mut().set_scrollback(0);
                term.render_revision = term.render_revision.wrapping_add(1);
            }
        };
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Paste(text) => {
                    if !text.is_empty() {
                        reset_scrollback(term);
                        let _ = term.writer.write_bytes(text.into_bytes());
                    }
                }
                Event::Text(text) => {
                    if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                        reset_scrollback(term);
                        let _ = term.writer.write_bytes(text.into_bytes());
                    }
                }
                Event::Ime(ImeEvent::Commit(text)) => {
                    if !text.is_empty() {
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
                    if (modifiers.ctrl || modifiers.command) && modifiers.shift && key == Key::C {
                        let dump = term.parser.screen().contents();
                        ui.ctx().copy_text(dump);
                        continue;
                    }
                    if let Some(bytes) = encode_terminal_key(key, modifiers) {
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
    painter.rect_filled(rect, 0.0, theme::BG_TERMINAL);

    let (rows, cols, cur_row, cur_col, show_cursor) = {
        let screen = term.parser.screen();
        let (rows_nz, cols_nz) = screen.size();
        let (cr, cc) = screen.cursor_position();
        let sc = !screen.hide_cursor() && term.scrollback_offset == 0 && !term.exited;
        (rows_nz.get(), cols_nz.get(), cr, cc, sc)
    };

    let font_size_bits = font_size.to_bits();
    if term.render_cache.revision != term.render_revision
        || term.render_cache.rows != rows
        || term.render_cache.cols != cols
        || term.render_cache.font_size_bits != font_size_bits
    {
        rebuild_terminal_cache(
            ui.ctx(),
            term.parser.screen(),
            &font_id,
            font_size_bits,
            term.render_revision,
            &mut term.render_cache,
        );
    }

    let origin = rect.min + Vec2::new(pad_x, pad_y);

    // 1. Batched non-default cell background rectangles
    for bg in &term.render_cache.bg_rects {
        let x = origin.x + f32::from(bg.col_start) * cell_w;
        let y = origin.y + f32::from(bg.row) * cell_h;
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(x, y), Vec2::new(f32::from(bg.col_span) * cell_w, cell_h)),
            0.0,
            bg.color,
        );
    }

    // 2. Cached row-batched text galleys + underlines
    for run in &term.render_cache.text_runs {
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
            theme::ACCENT_BLUE
        } else {
            theme::BORDER_STRONG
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
                    f.layout_no_wrap(text.to_string(), font_id.clone(), theme::BG_TERMINAL)
                });
                painter.galley(Pos2::new(cx, cy), galley, theme::BG_TERMINAL);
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
            if bg != theme::BG_TERMINAL {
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
                theme::TEXT_PRIMARY
            } else {
                theme::BG_TERMINAL
            }
        }
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(idx) => xterm_256_color(idx),
    }
}

fn xterm_256_color(idx: u8) -> Color32 {
    // VS Code Dark Modern terminal ANSI-16 palette
    const ANSI16: [(u8, u8, u8); 16] = [
        (0x18, 0x18, 0x18), // black
        (0xCD, 0x31, 0x31), // red
        (0x89, 0xD1, 0x85), // green
        (0xE5, 0xE5, 0x10), // yellow
        (0x24, 0x72, 0xC8), // blue
        (0xBC, 0x3F, 0xBC), // magenta
        (0x11, 0xA8, 0xCD), // cyan
        (0xE5, 0xE5, 0xE5), // white
        (0x66, 0x66, 0x66), // bright black
        (0xF1, 0x4C, 0x4C), // bright red
        (0x23, 0xD1, 0x8B), // bright green
        (0xF5, 0xF5, 0x43), // bright yellow
        (0x3B, 0x8E, 0xEA), // bright blue
        (0xD6, 0x70, 0xD6), // bright magenta
        (0x29, 0xB8, 0xDB), // bright cyan
        (0xFF, 0xFF, 0xFF), // bright white
    ];
    if (idx as usize) < ANSI16.len() {
        let (r, g, b) = ANSI16[idx as usize];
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
            theme::ACCENT_GREEN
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
            terminals[0].render_cache.text_runs.len(),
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
}
