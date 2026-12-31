use std::num::NonZeroU16;

use egui::{Color32, Event, FontId, Id, ImeEvent, Key, Modifiers, Pos2, Rect, RichText, Sense, Vec2};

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
                Event::Ime(ImeEvent::Commit(text)) => {
                    if !text.is_empty() {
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
}
