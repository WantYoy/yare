use std::num::NonZeroU16;
use std::ops::Range;
use std::time::{Duration, Instant};

use gpui::{
    App, BorderStyle, Bounds, ClipboardItem, ContentMask, Context, Corners, CursorStyle, Edges,
    Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, KeyDownEvent, LayoutId,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, SharedString, Style, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, fill, font, point, px, quad, relative, size,
};
use yare_workbench::state::{
    TerminalPoint, TerminalSelection, TerminalSelectionMode, TerminalTab,
};
use yare_workbench::theme::Rgba;

use crate::model::WorkbenchModel;
use crate::theme::{GpuiPalette, rgba_to_hsla};

const TERMINAL_FONT_SIZE: f32 = 13.5;
const TERMINAL_PAD_X: f32 = 8.0;
const TERMINAL_PAD_Y: f32 = 6.0;

#[derive(Clone)]
struct CachedBgRect {
    row: u16,
    col_start: u16,
    col_span: u16,
    color: Hsla,
}

#[derive(Clone)]
struct CachedTextRun {
    row: u16,
    col_start: u16,
    color: Hsla,
    underline: bool,
    text: SharedString,
}

#[derive(Default)]
struct CachedTerminalGrid {
    revision: u64,
    rows: u16,
    cols: u16,
    is_light: bool,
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

/// Bridges focus, VT100 keyboard encoding, clipboard copy/paste, char/word/line mouse selection,
/// scrollback wheel, and native IME commits to the active remote PTY [`TerminalTab`].
pub struct TerminalInputTarget {
    pub model: Entity<WorkbenchModel>,
    pub focus_handle: FocusHandle,
}

impl TerminalInputTarget {
    pub fn new(model: Entity<WorkbenchModel>, focus_handle: FocusHandle) -> Self {
        Self {
            model,
            focus_handle,
        }
    }

    pub fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.model.update(cx, |m, cx| {
            m.close_transient_menus();
            if event.button == MouseButton::Right {
                m.terminal_context = Some(event.position);
                cx.notify();
                return;
            }
            if event.button != MouseButton::Left {
                return;
            }
            let Some(bounds) = m.last_terminal_bounds else {
                return;
            };
            let (cell_w, cell_h) = m.measurer(cx).measure_cell_metrics(TERMINAL_FONT_SIZE);
            let origin = point(
                bounds.origin.x + px(TERMINAL_PAD_X),
                bounds.origin.y + px(TERMINAL_PAD_Y),
            );
            let Some(active_idx) = m.wb.active_terminal else {
                return;
            };
            let Some(term) = m.wb.terminals.get_mut(active_idx) else {
                return;
            };

            let (vis_row, char_pt) = pointer_to_terminal_point(
                term.parser.screen(),
                term.scrollback_offset,
                origin,
                cell_w,
                cell_h,
                event.position,
                true,
            );
            let (_, cell_pt) = pointer_to_terminal_point(
                term.parser.screen(),
                term.scrollback_offset,
                origin,
                cell_w,
                cell_h,
                event.position,
                false,
            );

            let now = Instant::now();
            let is_multi = term
                .last_click_at
                .is_some_and(|t| now.duration_since(t) <= Duration::from_millis(400))
                && term
                    .last_click_cell
                    .is_some_and(|(r, c)| r == cell_pt.row && c.abs_diff(cell_pt.col) <= 1);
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
            cx.notify();
        });
    }

    pub fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.model.update(cx, |m, cx| {
            let Some(bounds) = m.last_terminal_bounds else {
                return;
            };
            let Some(active_idx) = m.wb.active_terminal else {
                return;
            };
            if active_idx >= m.wb.terminals.len() || !m.wb.terminals[active_idx].selecting {
                return;
            }
            let (cell_w, cell_h) = m.measurer(cx).measure_cell_metrics(TERMINAL_FONT_SIZE);
            let origin = point(
                bounds.origin.x + px(TERMINAL_PAD_X),
                bounds.origin.y + px(TERMINAL_PAD_Y),
            );
            let term = &mut m.wb.terminals[active_idx];
            if event.position.y < bounds.origin.y {
                let max_sb = term.parser.screen().scrollback_len();
                if term.scrollback_offset < max_sb {
                    term.scrollback_offset = (term.scrollback_offset + 1).min(max_sb);
                    term.parser.screen_mut().set_scrollback(term.scrollback_offset);
                    term.render_revision = term.render_revision.wrapping_add(1);
                }
            } else if event.position.y > bounds.origin.y + bounds.size.height
                && term.scrollback_offset > 0
            {
                term.scrollback_offset = term.scrollback_offset.saturating_sub(1);
                term.parser.screen_mut().set_scrollback(term.scrollback_offset);
                term.render_revision = term.render_revision.wrapping_add(1);
            }
            update_terminal_drag_selection(term, origin, cell_w, cell_h, event.position);
            cx.notify();
        });
    }

    pub fn handle_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        self.model.update(cx, |m, cx| {
            let Some(bounds) = m.last_terminal_bounds else {
                return;
            };
            let Some(active_idx) = m.wb.active_terminal else {
                return;
            };
            if active_idx >= m.wb.terminals.len() || !m.wb.terminals[active_idx].selecting {
                return;
            }
            let (cell_w, cell_h) = m.measurer(cx).measure_cell_metrics(TERMINAL_FONT_SIZE);
            let origin = point(
                bounds.origin.x + px(TERMINAL_PAD_X),
                bounds.origin.y + px(TERMINAL_PAD_Y),
            );
            let term = &mut m.wb.terminals[active_idx];
            update_terminal_drag_selection(term, origin, cell_w, cell_h, event.position);
            term.selecting = false;
            if term.selection.is_some_and(|s| s.is_empty()) {
                term.selection = None;
            }
            cx.notify();
        });
    }

    pub fn handle_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dy = match event.delta {
            ScrollDelta::Pixels(p) => f32::from(p.y),
            ScrollDelta::Lines(l) => l.y * 24.0,
        };
        if dy.abs() <= 1.0 {
            return;
        }
        self.model.update(cx, |m, cx| {
            let Some(active_idx) = m.wb.active_terminal else {
                return;
            };
            let Some(term) = m.wb.terminals.get_mut(active_idx) else {
                return;
            };
            let prev = term.scrollback_offset;
            let max_sb = term.parser.screen().scrollback_len();
            if dy > 0.0 {
                term.scrollback_offset = (term.scrollback_offset + 3).min(max_sb);
            } else {
                term.scrollback_offset = term.scrollback_offset.saturating_sub(3);
            }
            if term.scrollback_offset != prev {
                term.parser.screen_mut().set_scrollback(term.scrollback_offset);
                term.render_revision = term.render_revision.wrapping_add(1);
                cx.notify();
            }
        });
    }

    pub fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let mods = ks.modifiers;
        let primary = mods.control || mods.platform;
        let key = ks.key.as_str();

        self.model.update(cx, |m, cx| {
            let Some(active_idx) = m.wb.active_terminal else {
                return;
            };
            let Some(term) = m.wb.terminals.get_mut(active_idx) else {
                return;
            };

            // Smart Ctrl+C (copy selection if non-empty, else SIGINT) & Ctrl+Shift+C (always copy)
            if primary && key == "c" && !mods.alt {
                if let Some(sel) = term.selection.filter(|s| !s.is_empty()) {
                    let text = extract_terminal_selection(&mut term.parser, sel);
                    if !text.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    term.selection = None;
                    term.selecting = false;
                    cx.notify();
                    return;
                }
                if mods.shift {
                    return;
                }
            }

            // Paste via Ctrl+V / Ctrl+Shift+V (supports bracketed paste mode)
            if primary && key == "v" && !mods.alt && !term.exited {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
                    && !text.is_empty()
                {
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
                    cx.notify();
                }
                return;
            }

            // Ctrl+Shift+A selects all visible rows
            if primary && mods.shift && !mods.alt && key == "a" {
                select_all_visible(term);
                cx.notify();
                return;
            }

            if !term.exited
                && let Some(bytes) = encode_terminal_key(key, mods)
            {
                term.selection = None;
                term.selecting = false;
                reset_scrollback(term);
                let _ = term.writer.write_bytes(bytes);
                cx.notify();
            }
        });
    }
}

impl Focusable for TerminalInputTarget {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for TerminalInputTarget {
    fn text_for_range(
        &mut self,
        _range: Range<usize>,
        _adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        Some(String::new())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() || text.chars().all(|c| c.is_control()) {
            return;
        }
        let bytes = text.as_bytes().to_vec();
        self.model.update(cx, |m, cx| {
            if let Some(idx) = m.wb.active_terminal
                && let Some(term) = m.wb.terminals.get_mut(idx)
                && !term.exited
            {
                term.selection = None;
                term.selecting = false;
                reset_scrollback(term);
                let _ = term.writer.write_bytes(bytes);
                cx.notify();
            }
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        _new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let m = self.model.read(cx);
        let (cell_w, cell_h) = m.measurer(cx).measure_cell_metrics(TERMINAL_FONT_SIZE);
        let term = m.wb.active_terminal.and_then(|i| m.wb.terminals.get(i))?;
        let (cur_row, cur_col) = term.parser.screen().cursor_position();
        Some(Bounds::new(
            point(
                element_bounds.origin.x + px(TERMINAL_PAD_X + f32::from(cur_col) * cell_w),
                element_bounds.origin.y + px(TERMINAL_PAD_Y + f32::from(cur_row) * cell_h),
            ),
            size(px(cell_w), px(cell_h)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }
}

pub fn reset_scrollback(term: &mut TerminalTab) {
    if term.scrollback_offset != 0 {
        term.scrollback_offset = 0;
        term.parser.screen_mut().set_scrollback(0);
        term.render_revision = term.render_revision.wrapping_add(1);
    }
}

pub fn select_all_visible(term: &mut TerminalTab) {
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
}

/// Flushes any debounced remote PTY resize events during background ticks.
pub fn flush_pending_terminal_resizes(m: &mut WorkbenchModel) {
    let is_dragging_splitter = m.active_splitter.is_some();
    for term in &mut m.wb.terminals {
        if let Some((pending_cols, pending_rows)) = term.pending_remote_resize {
            let elapsed = term
                .last_resize_at
                .map(|t| t.elapsed())
                .unwrap_or(Duration::MAX);
            let ready = if !term.initial_resize_sent && !is_dragging_splitter {
                true
            } else if !is_dragging_splitter {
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
            }
        }
    }
}

/// GPU-accelerated GPUI [`Element`] rendering a run-batched `vt100` terminal grid with active
/// selection overlay, cursor block, focus border, and native IME support.
pub struct TerminalElement {
    pub model: Entity<WorkbenchModel>,
    pub input_target: Entity<TerminalInputTarget>,
}

pub struct TerminalPrepaintState {
    hitbox: Hitbox,
    palette: GpuiPalette,
    font_family: SharedString,
    cell_w: f32,
    cell_h: f32,
    focused: bool,
    rows: u16,
    cols: u16,
    cur_row: u16,
    cur_col: u16,
    cursor_wide: bool,
    cursor_text: Option<SharedString>,
    show_cursor: bool,
    sb_len: usize,
    scrollback_offset: usize,
    selection: Option<TerminalSelection>,
    bg_rects: Vec<CachedBgRect>,
    text_runs: Vec<CachedTextRun>,
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = TerminalPrepaintState;

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name("yare_remote_terminal_canvas".into()))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let focus_handle = self.input_target.read(cx).focus_handle.clone();
        let focused = focus_handle.is_focused(window);

        self.model.update(cx, |m, cx| {
            m.last_terminal_bounds = Some(bounds);
            let palette = GpuiPalette::from(m.wb.active_theme);
            let font_family = m.font_family.clone();
            let (cell_w, cell_h) = m.measurer(cx).measure_cell_metrics(TERMINAL_FONT_SIZE);

            let Some(active_idx) = m.wb.active_terminal else {
                return TerminalPrepaintState {
                    hitbox,
                    palette,
                    font_family,
                    cell_w,
                    cell_h,
                    focused,
                    rows: 0,
                    cols: 0,
                    cur_row: 0,
                    cur_col: 0,
                    cursor_wide: false,
                    cursor_text: None,
                    show_cursor: false,
                    sb_len: 0,
                    scrollback_offset: 0,
                    selection: None,
                    bg_rects: Vec::new(),
                    text_runs: Vec::new(),
                };
            };
            let Some(term) = m.wb.terminals.get_mut(active_idx) else {
                return TerminalPrepaintState {
                    hitbox,
                    palette,
                    font_family,
                    cell_w,
                    cell_h,
                    focused,
                    rows: 0,
                    cols: 0,
                    cur_row: 0,
                    cur_col: 0,
                    cursor_wide: false,
                    cursor_text: None,
                    show_cursor: false,
                    sb_len: 0,
                    scrollback_offset: 0,
                    selection: None,
                    bg_rects: Vec::new(),
                    text_runs: Vec::new(),
                };
            };

            let usable_w = (f32::from(bounds.size.width) - TERMINAL_PAD_X * 2.0).max(cell_w * 10.0);
            let usable_h =
                (f32::from(bounds.size.height) - TERMINAL_PAD_Y * 2.0).max(cell_h * 2.0);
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

            let (rows, cols, cur_row, cur_col, show_cursor, sb_len, cursor_wide, cursor_text) = {
                let screen = term.parser.screen();
                let (rows_nz, cols_nz) = screen.size();
                let (cr, cc) = screen.cursor_position();
                let sc = !screen.hide_cursor() && term.scrollback_offset == 0 && !term.exited;
                let (cw, ct) = if sc && cr < rows_nz.get() && cc < cols_nz.get() {
                    if let Some(cell) = screen.cell(cr, cc) {
                        let txt = cell.contents();
                        let s = if !txt.is_empty() && txt != " " {
                            Some(SharedString::from(txt.to_string()))
                        } else {
                            None
                        };
                        (cell.is_wide(), s)
                    } else {
                        (false, None)
                    }
                } else {
                    (false, None)
                };
                (
                    rows_nz.get(),
                    cols_nz.get(),
                    cr,
                    cc,
                    sc,
                    screen.scrollback_len(),
                    cw,
                    ct,
                )
            };

            let cache = terminal_cache_mut(&mut term.render_cache);
            if cache.revision != term.render_revision
                || cache.rows != rows
                || cache.cols != cols
                || cache.is_light != palette.is_light
            {
                rebuild_terminal_cache(term.parser.screen(), palette, term.render_revision, cache);
            }

            TerminalPrepaintState {
                hitbox,
                palette,
                font_family,
                cell_w,
                cell_h,
                focused,
                rows,
                cols,
                cur_row,
                cur_col,
                cursor_wide,
                cursor_text,
                show_cursor,
                sb_len,
                scrollback_offset: term.scrollback_offset,
                selection: term.selection,
                bg_rects: cache.bg_rects.clone(),
                text_runs: cache.text_runs.clone(),
            }
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        state: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input_target.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input_target.clone()),
            cx,
        );
        window.set_cursor_style(CursorStyle::IBeam, &state.hitbox);

        let pal = state.palette;
        let origin = point(
            bounds.origin.x + px(TERMINAL_PAD_X),
            bounds.origin.y + px(TERMINAL_PAD_Y),
        );
        let cell_w = state.cell_w;
        let cell_h = state.cell_h;

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, pal.bg_terminal));

            // 1. Batched cell backgrounds
            for bg in &state.bg_rects {
                let b = Bounds::new(
                    point(
                        origin.x + px(f32::from(bg.col_start) * cell_w),
                        origin.y + px(f32::from(bg.row) * cell_h),
                    ),
                    size(px(f32::from(bg.col_span) * cell_w), px(cell_h)),
                );
                window.paint_quad(fill(b, bg.color));
            }

            // 2. Selection highlight overlay
            if let Some(sel) = state.selection.filter(|s| !s.is_empty()) {
                let (start, end) = sel.ordered();
                let top_abs = state.sb_len.saturating_sub(state.scrollback_offset);
                for vis_row in 0..state.rows {
                    let abs_row = top_abs + usize::from(vis_row);
                    if abs_row < start.row || abs_row > end.row {
                        continue;
                    }
                    let c_start = if abs_row == start.row {
                        start.col.min(state.cols)
                    } else {
                        0
                    };
                    let c_end = if abs_row == end.row {
                        end.col.min(state.cols)
                    } else {
                        state.cols
                    };
                    if c_end > c_start {
                        let b = Bounds::new(
                            point(
                                origin.x + px(f32::from(c_start) * cell_w),
                                origin.y + px(f32::from(vis_row) * cell_h),
                            ),
                            size(px(f32::from(c_end - c_start) * cell_w), px(cell_h)),
                        );
                        window.paint_quad(fill(b, pal.terminal_selection_bg));
                    }
                }
            }

            // 3. Row-batched text runs
            for run in &state.text_runs {
                let tr = TextRun {
                    len: run.text.len(),
                    font: font(state.font_family.clone()),
                    color: run.color,
                    background_color: None,
                    underline: if run.underline {
                        Some(UnderlineStyle {
                            color: Some(run.color),
                            thickness: px(1.0),
                            wavy: false,
                        })
                    } else {
                        None
                    },
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    run.text.clone(),
                    px(TERMINAL_FONT_SIZE),
                    &[tr],
                    None,
                );
                let _ = shaped.paint(
                    point(
                        origin.x + px(f32::from(run.col_start) * cell_w),
                        origin.y + px(f32::from(run.row) * cell_h),
                    ),
                    px(cell_h),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }

            // 4. Cursor block
            if state.show_cursor && state.cur_row < state.rows && state.cur_col < state.cols {
                let width_cells = if state.cursor_wide { 2.0 } else { 1.0 };
                let cx_pt = origin.x + px(f32::from(state.cur_col) * cell_w);
                let cy_pt = origin.y + px(f32::from(state.cur_row) * cell_h);
                let cursor_fill = if state.focused {
                    pal.accent_blue
                } else {
                    pal.border_strong
                };
                window.paint_quad(fill(
                    Bounds::new(point(cx_pt, cy_pt), size(px(cell_w * width_cells), px(cell_h))),
                    cursor_fill,
                ));
                if let Some(txt) = &state.cursor_text {
                    let tr = TextRun {
                        len: txt.len(),
                        font: font(state.font_family.clone()),
                        color: pal.bg_terminal,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let shaped = window.text_system().shape_line(
                        txt.clone(),
                        px(TERMINAL_FONT_SIZE),
                        &[tr],
                        None,
                    );
                    let _ = shaped.paint(
                        point(cx_pt, cy_pt),
                        px(cell_h),
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }

            // 5. Focus hairline border
            if state.focused {
                window.paint_quad(quad(
                    bounds,
                    Corners::default(),
                    Hsla::transparent_black(),
                    Edges::all(px(1.0)),
                    pal.accent_blue.opacity(0.5),
                    BorderStyle::Solid,
                ));
            }
        });
    }
}

fn rebuild_terminal_cache(
    screen: &vt100::Screen,
    pal: GpuiPalette,
    revision: u64,
    cache: &mut CachedTerminalGrid,
) {
    let (rows_nz, cols_nz) = screen.size();
    let rows = rows_nz.get();
    let cols = cols_nz.get();

    cache.revision = revision;
    cache.rows = rows;
    cache.cols = cols;
    cache.is_light = pal.is_light;
    cache.bg_rects.clear();
    cache.text_runs.clear();

    for row in 0..rows {
        let mut active_bg: Option<(u16, u16, Hsla)> = None;
        let mut active_ascii: Option<(u16, Hsla, bool, String, usize)> = None;

        let flush_ascii = |active: &mut Option<(u16, Hsla, bool, String, usize)>,
                           out: &mut Vec<CachedTextRun>| {
            if let Some((col_start, color, underline, mut text, trailing_spaces)) = active.take() {
                if !underline && trailing_spaces > 0 {
                    let keep = text.len().saturating_sub(trailing_spaces);
                    text.truncate(keep);
                }
                if !text.is_empty() {
                    out.push(CachedTextRun {
                        row,
                        col_start,
                        color,
                        underline,
                        text: SharedString::from(text),
                    });
                }
            }
        };

        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else {
                flush_ascii(&mut active_ascii, &mut cache.text_runs);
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
            let mut fg = vt100_color_to_hsla(cell.fgcolor(), true, pal);
            let mut bg = vt100_color_to_hsla(cell.bgcolor(), false, pal);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.dim() {
                fg = fg.opacity(0.62);
            }
            let underline = cell.underline();

            if bg != pal.bg_terminal {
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
                    if expected_col == col
                        && (*run_ul == underline)
                        && (!underline || *run_fg == fg)
                        && (*trailing_spaces < 4 || underline)
                    {
                        run_text.push(' ');
                        *trailing_spaces += 1;
                        continue;
                    }
                    flush_ascii(&mut active_ascii, &mut cache.text_runs);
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
                    flush_ascii(&mut active_ascii, &mut cache.text_runs);
                    let mut buf = String::with_capacity(32);
                    buf.push(ch);
                    active_ascii = Some((col, fg, underline, buf, 0));
                }
            } else {
                flush_ascii(&mut active_ascii, &mut cache.text_runs);
                cache.text_runs.push(CachedTextRun {
                    row,
                    col_start: col,
                    color: fg,
                    underline,
                    text: SharedString::from(text.to_string()),
                });
            }
        }

        flush_ascii(&mut active_ascii, &mut cache.text_runs);
        if let Some((start, span, color)) = active_bg.take() {
            cache.bg_rects.push(CachedBgRect {
                row,
                col_start: start,
                col_span: span,
                color,
            });
        }
    }
}

fn pointer_to_terminal_point(
    screen: &vt100::Screen,
    scrollback_offset: usize,
    origin: Point<Pixels>,
    cell_w: f32,
    cell_h: f32,
    pos: Point<Pixels>,
    round_col: bool,
) -> (u16, TerminalPoint) {
    let (rows_nz, cols_nz) = screen.size();
    let rows = rows_nz.get();
    let cols = cols_nz.get();
    let rel_x = f32::from(pos.x - origin.x);
    let rel_y = f32::from(pos.y - origin.y);
    let vis_row = (rel_y / cell_h)
        .floor()
        .clamp(0.0, f32::from(rows.saturating_sub(1))) as u16;
    let raw_col = if round_col {
        (rel_x / cell_w).round()
    } else {
        (rel_x / cell_w).floor()
    };
    let mut col = raw_col.clamp(0.0, f32::from(cols)) as u16;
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
    let classify = |c_idx: u16| -> u8 {
        let txt = screen
            .cell(vis_row, c_idx)
            .map(|c| c.contents())
            .unwrap_or("");
        if txt.is_empty() || txt.chars().all(char::is_whitespace) {
            0
        } else if is_terminal_word_separator(txt) {
            1
        } else {
            2
        }
    };
    let target_kind = classify(probe);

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

fn update_terminal_drag_selection(
    term: &mut TerminalTab,
    origin: Point<Pixels>,
    cell_w: f32,
    cell_h: f32,
    pos: Point<Pixels>,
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

/// Extracts plain UTF-8 text covered by `sel`, supporting soft-wrapped lines, wide CJK glyphs,
/// and scrollback ranges without mutating the final scrollback offset.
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

/// Translates GPUI key + modifiers into raw VT100/xterm bytes for the remote PTY.
pub fn encode_terminal_key(key: &str, modifiers: Modifiers) -> Option<Vec<u8>> {
    if modifiers.control
        && !modifiers.alt
        && !modifiers.shift
        && let Some(ctrl_byte) = ctrl_key_byte(key)
    {
        return Some(vec![ctrl_byte]);
    }
    let seq: &[u8] = match key {
        "enter" => b"\r",
        "backspace" => b"\x7f",
        "tab" => {
            if modifiers.shift {
                b"\x1b[Z"
            } else {
                b"\t"
            }
        }
        "escape" => b"\x1b",
        "up" => b"\x1b[A",
        "down" => b"\x1b[B",
        "right" => b"\x1b[C",
        "left" => b"\x1b[D",
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "delete" => b"\x1b[3~",
        "insert" => b"\x1b[2~",
        "pageup" => b"\x1b[5~",
        "pagedown" => b"\x1b[6~",
        _ => return None,
    };
    Some(seq.to_vec())
}

fn ctrl_key_byte(key: &str) -> Option<u8> {
    if key.len() == 1 {
        let b = key.as_bytes()[0].to_ascii_lowercase();
        if b.is_ascii_lowercase() {
            return Some(b - b'a' + 1);
        }
    }
    None
}

pub fn vt100_color_to_hsla(color: vt100::Color, is_fg: bool, pal: GpuiPalette) -> Hsla {
    match color {
        vt100::Color::Default => {
            if is_fg {
                pal.text_primary
            } else {
                pal.bg_terminal
            }
        }
        vt100::Color::Rgb(r, g, b) => rgba_to_hsla(Rgba::from_rgb(r, g, b)),
        vt100::Color::Idx(idx) => xterm_256_color(idx, pal),
    }
}

fn xterm_256_color(idx: u8, pal: GpuiPalette) -> Hsla {
    if idx == 2 {
        return pal.accent_green;
    }
    const ANSI16_DARK: [(u8, u8, u8); 16] = [
        (0x00, 0x00, 0x00),
        (0xFF, 0x6B, 0x6B),
        (0x63, 0xD4, 0x71),
        (0xF2, 0xCC, 0x60),
        (0x58, 0xA6, 0xFF),
        (0xD2, 0xA8, 0xFF),
        (0x56, 0xD4, 0xDD),
        (0xE6, 0xEA, 0xF0),
        (0x6E, 0x76, 0x81),
        (0xFF, 0x85, 0x85),
        (0x7E, 0xE7, 0x87),
        (0xFF, 0xDF, 0x7A),
        (0x79, 0xB8, 0xFF),
        (0xE2, 0xB8, 0xFF),
        (0x76, 0xE4, 0xEC),
        (0xFF, 0xFF, 0xFF),
    ];
    const ANSI16_LIGHT: [(u8, u8, u8); 16] = [
        (0x14, 0x18, 0x1F),
        (0xCF, 0x22, 0x2E),
        (0x1A, 0x7F, 0x37),
        (0x9A, 0x67, 0x00),
        (0x09, 0x69, 0xDA),
        (0x82, 0x50, 0xDF),
        (0x0B, 0x72, 0x85),
        (0x57, 0x60, 0x6A),
        (0x6E, 0x77, 0x81),
        (0xA4, 0x0E, 0x26),
        (0x11, 0x63, 0x29),
        (0x7D, 0x4E, 0x00),
        (0x05, 0x50, 0xAE),
        (0x66, 0x39, 0xBA),
        (0x08, 0x5C, 0x6E),
        (0x24, 0x29, 0x2F),
    ];
    let table = if pal.is_light {
        &ANSI16_LIGHT
    } else {
        &ANSI16_DARK
    };
    if (idx as usize) < table.len() {
        let (r, g, b) = table[idx as usize];
        return rgba_to_hsla(Rgba::from_rgb(r, g, b));
    }
    if idx < 232 {
        let n = idx - 16;
        let r = n / 36;
        let g = (n % 36) / 6;
        let b = n % 6;
        let scale = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
        return rgba_to_hsla(Rgba::from_rgb(scale(r), scale(g), scale(b)));
    }
    let gray = 8 + (idx - 232) * 10;
    rgba_to_hsla(Rgba::from_rgb(gray, gray, gray))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yare_workbench::theme::WorkbenchTheme;

    #[test]
    fn encodes_terminal_control_and_escape_keys() {
        let ctrl = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        assert_eq!(encode_terminal_key("c", ctrl), Some(vec![0x03]));
        assert_eq!(encode_terminal_key("d", ctrl), Some(vec![0x04]));
        assert_eq!(encode_terminal_key("l", ctrl), Some(vec![0x0C]));
        assert_eq!(
            encode_terminal_key("up", Modifiers::default()),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_terminal_key("enter", Modifiers::default()),
            Some(b"\r".to_vec())
        );
    }

    #[test]
    fn vt100_parses_ansi_colored_output_and_selection() {
        let mut parser = vt100::Parser::new(
            NonZeroU16::new(24).unwrap(),
            NonZeroU16::new(80).unwrap(),
            100,
        );
        parser.process(b"\x1b[32mhello\x1b[0m yare");
        let pal = GpuiPalette::from(WorkbenchTheme::default_neutral());
        let cell = parser.screen().cell(0, 0).unwrap();
        assert_eq!(cell.contents(), "h");
        assert_eq!(
            vt100_color_to_hsla(cell.fgcolor(), true, pal),
            pal.accent_green
        );

        let sel = TerminalSelection {
            anchor: TerminalPoint { row: 0, col: 0 },
            focus: TerminalPoint { row: 0, col: 10 },
            origin_start: TerminalPoint { row: 0, col: 0 },
            origin_end: TerminalPoint { row: 0, col: 10 },
            mode: TerminalSelectionMode::Char,
        };
        assert_eq!(extract_terminal_selection(&mut parser, sel), "hello yare");
    }
}
