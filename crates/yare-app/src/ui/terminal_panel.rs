use std::num::NonZeroU16;

use egui::{Color32, Event, FontId, Id, Key, Modifiers, Pos2, Rect, RichText, Sense, Vec2};

use crate::state::TerminalTab;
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
) -> Option<TerminalPanelAction> {
    let mut action = None;

    // Terminal tab header strip
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("REMOTE TERMINAL")
                .strong()
                .size(11.5)
                .color(theme::TEXT_SECONDARY),
        );
        ui.separator();

        for (idx, term) in terminals.iter().enumerate() {
            let is_active = active == Some(idx);
            let label = if term.exited {
                format!("{} (exited)", term.title)
            } else {
                term.title.clone()
            };
            if ui.selectable_label(is_active, label).clicked() {
                action = Some(TerminalPanelAction::SelectTerminal(idx));
            }
            if ui
                .small_button("×")
                .on_hover_text("Close terminal session")
                .clicked()
            {
                action = Some(TerminalPanelAction::CloseTerminal(idx));
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Hide").clicked() {
                action = Some(TerminalPanelAction::HidePanel);
            }
            if connected && ui.small_button("+ New Shell").clicked() {
                action = Some(TerminalPanelAction::NewTerminal);
            }
        });
    });

    ui.separator();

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
    let (rect, response) = ui.allocate_exact_size(avail, Sense::click());

    if response.clicked() {
        ui.memory_mut(|m| m.request_focus(terminal_focus_id));
    }
    let has_focus = ui.memory(|m| m.has_focus(terminal_focus_id));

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
        }
        let _ = term
            .writer
            .resize(u32::from(desired_cols), u32::from(desired_rows));
    }

    // Mouse wheel scrollback
    if response.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 1.0 {
            let max_sb = term.parser.screen().scrollback_len();
            if scroll_y > 0.0 {
                term.scrollback_offset = (term.scrollback_offset + 3).min(max_sb);
            } else {
                term.scrollback_offset = term.scrollback_offset.saturating_sub(3);
            }
            term.parser.screen_mut().set_scrollback(term.scrollback_offset);
        }
    }

    // Forward keyboard & paste input to remote PTY when focused
    if has_focus && !term.exited {
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Paste(text) => {
                    if !text.is_empty() {
                        term.scrollback_offset = 0;
                        term.parser.screen_mut().set_scrollback(0);
                        let _ = term.writer.write_bytes(text.into_bytes());
                    }
                }
                Event::Text(text) => {
                    if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                        term.scrollback_offset = 0;
                        term.parser.screen_mut().set_scrollback(0);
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
                        term.scrollback_offset = 0;
                        term.parser.screen_mut().set_scrollback(0);
                        let _ = term.writer.write_bytes(bytes);
                    }
                }
                _ => {}
            }
        }
    }

    // Paint terminal background & VT100 cell grid
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::BG_TERMINAL);

    let screen = term.parser.screen();
    let (rows_nz, cols_nz) = screen.size();
    let rows = rows_nz.get();
    let cols = cols_nz.get();
    let (cur_row, cur_col) = screen.cursor_position();
    let show_cursor = !screen.hide_cursor() && term.scrollback_offset == 0 && !term.exited;

    let origin = rect.min + Vec2::new(pad_x, pad_y);

    for row in 0..rows {
        let y = origin.y + f32::from(row) * cell_h;
        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let x = origin.x + f32::from(col) * cell_w;
            let width_cells = if cell.is_wide() { 2.0 } else { 1.0 };

            let mut fg = vt100_color_to_color32(cell.fgcolor(), true);
            let mut bg = vt100_color_to_color32(cell.bgcolor(), false);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.dim() {
                fg = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 160);
            }

            let is_cursor_cell = show_cursor && row == cur_row && col == cur_col;
            if is_cursor_cell {
                let cursor_fill = if has_focus {
                    theme::ACCENT_BLUE
                } else {
                    theme::BORDER_STRONG
                };
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(x, y), Vec2::new(cell_w * width_cells, cell_h)),
                    0.0,
                    cursor_fill,
                );
                fg = theme::BG_TERMINAL;
            } else if bg != theme::BG_TERMINAL {
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(x, y), Vec2::new(cell_w * width_cells, cell_h)),
                    0.0,
                    bg,
                );
            }

            let text = cell.contents();
            if !text.is_empty() && text != " " {
                let galley = ui
                    .ctx()
                    .fonts_mut(|f| f.layout_no_wrap(text.to_string(), font_id.clone(), fg));
                painter.galley(Pos2::new(x, y), galley, fg);
            }

            if cell.underline() {
                painter.line_segment(
                    [
                        Pos2::new(x, y + cell_h - 1.5),
                        Pos2::new(x + cell_w * width_cells, y + cell_h - 1.5),
                    ],
                    egui::Stroke::new(1.0, fg),
                );
            }
        }
    }

    // Subtle focus indicator border
    if has_focus {
        painter.rect_stroke(
            rect.shrink(0.5),
            0.0,
            egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x7A, 0xA2, 0xF7, 0x70)),
            egui::StrokeKind::Inside,
        );
    }

    action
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
    const ANSI16: [(u8, u8, u8); 16] = [
        (0x15, 0x16, 0x1E), // black
        (0xF7, 0x76, 0x8E), // red
        (0x9E, 0xCE, 0x6A), // green
        (0xE0, 0xAF, 0x68), // yellow
        (0x7A, 0xA2, 0xF7), // blue
        (0xBB, 0x9A, 0xF7), // magenta
        (0x7D, 0xCF, 0xFF), // cyan
        (0xA9, 0xB1, 0xD6), // white
        (0x41, 0x48, 0x68), // bright black
        (0xFF, 0x89, 0x9D), // bright red
        (0xB9, 0xF2, 0x7C), // bright green
        (0xFF, 0xC7, 0x77), // bright yellow
        (0x8D, 0xB0, 0xFF), // bright blue
        (0xD2, 0xB5, 0xFF), // bright magenta
        (0xA4, 0xE5, 0xFF), // bright cyan
        (0xEB, 0xEF, 0xFF), // bright white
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
}
