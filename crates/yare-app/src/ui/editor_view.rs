use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Event, FontId, Id, ImeEvent, Key, Modifiers, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use sweeteditor::{
    CurrentLineRenderMode, EditorActionResult, EditorRenderModel, FoldState, FontMetrics,
    GestureEvent, GestureEventType, HIT_TARGET_CODELENS, HIT_TARGET_LINK, KeyCode, MODIFIER_ALT,
    MODIFIER_CTRL, MODIFIER_META, MODIFIER_NONE, MODIFIER_SHIFT, PointerCursorType,
    RangeEffectUnderlineStyle, TextMeasurer, VisualLineKind, VisualRunType,
};

use yare_lsp::{LspCompletionItem, LspSeverity};

use crate::state::{CompletionPopupState, EditorTab, FindBarState, HoverPopupState};
use crate::ui::theme;

/// Implements SweetEditor's `TextMeasurer` against egui's font shaping engine (borrowed ctx).
pub struct EguiTextMeasurer<'a> {
    ctx: &'a egui::Context,
    font_size: f32,
    cached_row_height: Option<f32>,
}

/// Owned variant of [`EguiTextMeasurer`] for [`yare_workbench::TextMeasurerFactory`].
pub struct OwnedEguiTextMeasurer {
    ctx: egui::Context,
    font_size: f32,
    cached_row_height: Option<f32>,
}

impl OwnedEguiTextMeasurer {
    pub fn new(ctx: egui::Context, font_size: f32) -> Self {
        Self {
            ctx,
            font_size,
            cached_row_height: None,
        }
    }
}

impl TextMeasurer for OwnedEguiTextMeasurer {
    fn measure_text_width(&mut self, text: &str, font_style: i32) -> f32 {
        let mut inner = EguiTextMeasurer {
            ctx: &self.ctx,
            font_size: self.font_size,
            cached_row_height: self.cached_row_height,
        };
        let w = inner.measure_text_width(text, font_style);
        self.cached_row_height = inner.cached_row_height;
        w
    }

    fn measure_inlay_hint_width(&mut self, text: &str) -> f32 {
        let mut inner = EguiTextMeasurer {
            ctx: &self.ctx,
            font_size: self.font_size,
            cached_row_height: self.cached_row_height,
        };
        let w = inner.measure_inlay_hint_width(text);
        self.cached_row_height = inner.cached_row_height;
        w
    }

    fn font_metrics(&mut self) -> FontMetrics {
        let mut inner = EguiTextMeasurer {
            ctx: &self.ctx,
            font_size: self.font_size,
            cached_row_height: self.cached_row_height,
        };
        let m = inner.font_metrics();
        self.cached_row_height = inner.cached_row_height;
        m
    }
}

impl<'a> EguiTextMeasurer<'a> {
    pub fn new(ctx: &'a egui::Context, font_size: f32) -> Self {
        Self {
            ctx,
            font_size,
            cached_row_height: None,
        }
    }

    fn row_height(&mut self) -> f32 {
        if let Some(h) = self.cached_row_height {
            return h;
        }
        let font_id = FontId::monospace(self.font_size);
        let h = self
            .ctx
            .fonts_mut(|fonts| fonts.row_height(&font_id))
            .max(self.font_size * 1.25);
        self.cached_row_height = Some(h);
        h
    }
}

fn measure_exact_text_width(ctx: &egui::Context, text: &str, font_id: FontId) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut job =
        egui::text::LayoutJob::simple(text.to_string(), font_id, Color32::WHITE, f32::INFINITY);
    job.break_on_newline = false;
    job.round_output_to_gui = false;
    ctx.fonts_mut(|fonts| fonts.layout_job(job).intrinsic_size().x)
}

impl TextMeasurer for EguiTextMeasurer<'_> {
    fn measure_text_width(&mut self, text: &str, _font_style: i32) -> f32 {
        measure_exact_text_width(self.ctx, text, FontId::monospace(self.font_size))
    }

    fn measure_inlay_hint_width(&mut self, text: &str) -> f32 {
        measure_exact_text_width(
            self.ctx,
            text,
            FontId::monospace((self.font_size * 0.88).max(9.5)),
        )
    }

    fn font_metrics(&mut self) -> FontMetrics {
        let row_h = self.row_height();
        let ascent = (row_h * 0.78).max(1.0);
        let descent = (row_h - ascent).max(1.0);
        FontMetrics { ascent, descent }
    }
}

pub struct EditorViewOutput {
    pub save_requested: bool,
    pub open_find: bool,
    pub open_replace: bool,
    pub zoom_delta: f32,
    pub toggle_wrap: bool,
    pub request_completion: Option<(usize, usize, Option<String>, bool)>,
    pub accept_completion: Option<LspCompletionItem>,
    pub request_hover: Option<(usize, usize, bool)>,
    pub request_definition: Option<(usize, usize)>,
    pub request_references: Option<(usize, usize)>,
    pub request_implementation: Option<(usize, usize)>,
    pub request_type_definition: Option<(usize, usize)>,
    pub request_signature_help: Option<(usize, usize, Option<String>, bool)>,
    pub dismiss_signature_help: bool,
    pub request_code_action: Option<(usize, usize)>,
    pub request_rename: Option<(usize, usize)>,
    pub request_document_symbols: bool,
    pub request_workspace_symbols: bool,
    pub request_call_hierarchy: Option<(usize, usize)>,
    pub expand_selection: bool,
    pub shrink_selection: bool,
    pub typed_char: Option<(usize, usize, String)>,
    pub open_link_target: Option<String>,
    pub click_codelens_id: Option<i32>,
    pub request_format: bool,
    pub canvas_rect: Rect,
    /// Set when the user clicks a choice on the inline multi-highlighter conflict banner.
    /// `Some(Some(grammar_id))` enables that plugin; `Some(None)` disables highlighting for this file type.
    pub select_grammar: Option<Option<String>>,
}

#[allow(clippy::too_many_arguments)]
pub fn show_editor_view(
    ui: &mut egui::Ui,
    tab: &mut EditorTab,
    find_bar: &mut FindBarState,
    completion: &mut CompletionPopupState,
    hover: &mut HoverPopupState,
    lsp_trigger_chars: &[String],
    font_size: f32,
    wrap_lines: bool,
    remote_label: Option<&str>,
    editor_focus_id: Id,
    request_focus: bool,
) -> EditorViewOutput {
    let mut output = EditorViewOutput {
        save_requested: false,
        open_find: false,
        open_replace: false,
        zoom_delta: 0.0,
        toggle_wrap: false,
        request_completion: None,
        accept_completion: None,
        request_hover: None,
        request_definition: None,
        request_references: None,
        request_implementation: None,
        request_type_definition: None,
        request_signature_help: None,
        dismiss_signature_help: false,
        request_code_action: None,
        request_rename: None,
        request_document_symbols: false,
        request_workspace_symbols: false,
        request_call_hierarchy: None,
        expand_selection: false,
        shrink_selection: false,
        typed_char: None,
        open_link_target: None,
        click_codelens_id: None,
        request_format: false,
        canvas_rect: Rect::NOTHING,
        select_grammar: None,
    };

    let ctx = ui.ctx().clone();
    let mut measurer = EguiTextMeasurer::new(&ctx, font_size);
    let metrics = measurer.font_metrics();
    let ascent = metrics.ascent;
    let line_height = metrics.line_height();

    // VS Code-style slim breadcrumb strip
    let mut needs_rebuild = tab.render_model.is_none();
    match show_breadcrumb_bar(ui, tab, wrap_lines, remote_label, &mut output) {
        BreadcrumbFoldAction::FoldAll => {
            if let Ok(res) = tab.editor.fold_all() {
                apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                needs_rebuild = true;
            }
        }
        BreadcrumbFoldAction::UnfoldAll => {
            if let Ok(res) = tab.editor.unfold_all() {
                apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                needs_rebuild = true;
            }
        }
        BreadcrumbFoldAction::None => {}
    }

    // Inline multi-highlighter conflict banner: when 2+ enabled plugins provide syntax highlighting
    // for this file and the user has not chosen one yet, let the user pick with 1 click!
    if tab.grammar_conflict_unresolved && tab.grammar_candidates.len() >= 2 {
        show_highlighter_conflict_banner(ui, tab, &mut output);
    }

    // Floating Find / Replace bar inside top-right of the editor area
    let mut keep_cursor_comfortable = std::mem::take(&mut tab.ensure_cursor_comfort);
    if find_bar.open && show_find_bar(ui, tab, find_bar, &mut measurer) {
        keep_cursor_comfortable = true;
    }

    let avail = ui.available_size().max(egui::vec2(64.0, 64.0));
    let (_, rect) = ui.allocate_space(avail);
    let response = ui.interact(rect, editor_focus_id, Sense::click_and_drag());

    // Sync SweetEditor viewport whenever size changes
    let vp_w = rect.width().round().max(1.0) as i32;
    let vp_h = rect.height().round().max(1.0) as i32;
    if tab.last_viewport != (vp_w, vp_h) {
        tab.last_viewport = (vp_w, vp_h);
        let _ = tab.editor.set_viewport(vp_w, vp_h, &mut measurer);
        tab.render_model = None;
        needs_rebuild = true;
    }

    if (request_focus
        || response.clicked()
        || response.drag_started()
        || response.secondary_clicked()
        || response.is_pointer_button_down_on())
        && !response.has_focus()
    {
        response.request_focus();
        tab.cursor_blink_epoch = Instant::now();
    } else if response.gained_focus() {
        tab.cursor_blink_epoch = Instant::now();
    }

    let has_focus = response.has_focus();
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                editor_focus_id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }

    // Pointer / Mouse / Wheel forwarding to SweetEditor
    let modifiers = ui.input(|i| map_modifiers(i.modifiers));
    if response.hovered()
        || response.dragged()
        || response.drag_stopped()
        || response.clicked()
        || response.secondary_clicked()
        || response.is_pointer_button_down_on()
        || tab.mouse_primary_down
    {
        let events = ui.input(|i| i.events.clone());
        for ev in &events {
            match ev {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: mods,
                } if rect.contains(*pos)
                    || (!pressed
                        && *button == egui::PointerButton::Primary
                        && (tab.mouse_primary_down || response.drag_stopped())) =>
                {
                    let local = *pos - rect.min;
                    let ev_type = match (button, pressed) {
                        (egui::PointerButton::Primary, true) => Some(GestureEventType::MouseDown),
                        (egui::PointerButton::Primary, false) => Some(GestureEventType::MouseUp),
                        (egui::PointerButton::Secondary, true) => {
                            Some(GestureEventType::MouseRightDown)
                        }
                        _ => None,
                    };
                    if let Some(gt) = ev_type {
                        if gt == GestureEventType::MouseDown {
                            tab.mouse_primary_down = true;
                            completion.open = false;
                            hover.open = false;
                        } else if gt == GestureEventType::MouseUp {
                            tab.mouse_primary_down = false;
                        }
                        let ge = GestureEvent::mouse(gt, local.x, local.y, map_modifiers(*mods));
                        let mut hit_link_target: Option<String> = None;
                        if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            if res.hit_target.target_type == HIT_TARGET_CODELENS
                                && res.hit_target.icon_id > 0
                            {
                                output.click_codelens_id = Some(res.hit_target.icon_id);
                            } else if res.hit_target.target_type == HIT_TARGET_LINK {
                                hit_link_target = tab.editor.link_target_at(
                                    res.hit_target.line.max(0) as usize,
                                    res.hit_target.column.max(0) as usize,
                                );
                            }
                        }
                        if let Some(target) = hit_link_target {
                            output.open_link_target = Some(target);
                        } else if gt == GestureEventType::MouseUp
                            && rect.contains(*pos)
                            && (mods.ctrl || mods.command)
                        {
                            // VS Code Ctrl+Click -> open DocumentLink if present, else Go to Definition
                            let pos = tab.editor.cursor_position();
                            let line_u = pos.line.max(0) as usize;
                            let col_u = pos.column.max(0) as usize;
                            if let Some(target) = tab.editor.link_target_at(line_u, col_u) {
                                output.open_link_target = Some(target);
                            } else {
                                output.request_definition = Some((line_u, col_u));
                            }
                        }
                    }
                }
                Event::PointerMoved(pos)
                    if tab.mouse_primary_down
                        || response.dragged()
                        || (response.hovered() && rect.contains(*pos)) =>
                {
                    let local = *pos - rect.min;
                    let ge = GestureEvent::mouse(
                        GestureEventType::MouseMove,
                        local.x,
                        local.y,
                        modifiers,
                    );
                    if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                        apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                    }
                }
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers: mods,
                    ..
                } if response.hovered() => {
                    if mods.ctrl || mods.command {
                        if delta.y.abs() > f32::EPSILON {
                            output.zoom_delta += if delta.y > 0.0 { 1.0 } else { -1.0 };
                        }
                    } else {
                        let pointer = ui
                            .input(|i| i.pointer.hover_pos())
                            .unwrap_or(rect.center());
                        let local = pointer - rect.min;
                        // Convert MouseWheelUnit into pixels: on Windows/Linux standard mouse
                        // wheels emit MouseWheelUnit::Line (e.g. ±1..3 lines per notch), whereas
                        // trackpads emit MouseWheelUnit::Point.
                        let px_delta = match unit {
                            egui::MouseWheelUnit::Point => *delta,
                            egui::MouseWheelUnit::Line => *delta * (line_height * 2.0).max(40.0),
                            egui::MouseWheelUnit::Page => *delta * rect.height(),
                        };
                        let ge = GestureEvent::wheel(
                            local.x,
                            local.y,
                            px_delta.x,
                            px_delta.y,
                            map_modifiers(*mods),
                        );
                        if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Safety net: if window focus loss or PointerGone swallowed the release event while dragging,
    // synthesize MouseUp so SweetEditor never remains stuck in drag-selection mode.
    if tab.mouse_primary_down && !ui.input(|i| i.pointer.primary_down()) {
        tab.mouse_primary_down = false;
        let last_local = ui
            .input(|i| i.pointer.latest_pos())
            .map(|p| p - rect.min)
            .unwrap_or(Vec2::ZERO);
        let ge = GestureEvent::mouse(
            GestureEventType::MouseUp,
            last_local.x,
            last_local.y,
            modifiers,
        );
        if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
        }
    }

    // Compute live filtered completion list if open for this tab
    let completion_active = completion.open && completion.tab_path == tab.path;
    let current_prefix = if completion_active {
        extract_identifier_prefix(tab)
    } else {
        String::new()
    };
    let filtered_indices: Vec<usize> = if completion_active {
        filter_completion_indices(&completion.items, &current_prefix)
    } else {
        Vec::new()
    };
    if completion_active && !filtered_indices.is_empty() {
        completion.selected = completion.selected.min(filtered_indices.len() - 1);
    } else if completion_active && filtered_indices.is_empty() {
        completion.selected = 0;
    }

    // Keyboard, Clipboard & IME forwarding when the editor has focus
    if has_focus {
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Copy => {
                    let sel = tab.editor.selected_text();
                    if !sel.is_empty() {
                        ctx.copy_text(sel);
                    }
                }
                Event::Cut => {
                    let sel = tab.editor.selected_text();
                    if !sel.is_empty() {
                        ctx.copy_text(sel);
                        if let Ok(res) = tab.editor.backspace(&mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            keep_cursor_comfortable = true;
                        }
                    }
                }
                Event::Paste(text) => {
                    if !text.is_empty()
                        && let Ok(res) = tab.editor.insert_text(&text, &mut measurer)
                    {
                        completion.open = false;
                        hover.open = false;
                        apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        keep_cursor_comfortable = true;
                    }
                }
                Event::Text(text) => {
                    // Ignore control characters (handled via Event::Key)
                    if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                        tab.ime_preedit.clear();
                        hover.open = false;
                        if let Ok(res) = tab.editor.insert_text(&text, &mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            keep_cursor_comfortable = true;
                            let pos = tab.editor.cursor_position();
                            let line_u = pos.line.max(0) as usize;
                            let col_u = pos.column.max(0) as usize;
                            if text.chars().count() == 1 {
                                output.typed_char = Some((line_u, col_u, text.clone()));
                            }
                            if text == "(" || text == "," {
                                output.request_signature_help = Some((
                                    line_u,
                                    col_u,
                                    Some(text.clone()),
                                    text == ",",
                                ));
                            } else if text == ")" {
                                output.dismiss_signature_help = true;
                            }
                            if lsp_trigger_chars.iter().any(|tc| tc == &text) {
                                completion.auto_trigger_at = None;
                                output.request_completion = Some((
                                    line_u,
                                    col_u,
                                    Some(text.clone()),
                                    false,
                                ));
                            } else if text
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '_')
                            {
                                let prefix = extract_identifier_prefix(tab);
                                let valid_ident = prefix
                                    .chars()
                                    .next()
                                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
                                if valid_ident {
                                    let needs_query = !completion.open
                                        || completion.tab_path != tab.path
                                        || completion.anchor_line != line_u
                                        || filter_completion_indices(&completion.items, &prefix)
                                            .is_empty();
                                    if needs_query {
                                        completion.auto_trigger_at = Some(Instant::now());
                                    }
                                }
                            } else {
                                completion.open = false;
                                completion.auto_trigger_at = None;
                            }
                        }
                    }
                }
                Event::Ime(ime_ev) => match ime_ev {
                    ImeEvent::Preedit { text, .. } => {
                        tab.ime_preedit = text;
                        keep_cursor_comfortable = true;
                    }
                    ImeEvent::Commit(s) => {
                        tab.ime_preedit.clear();
                        completion.open = false;
                        hover.open = false;
                        if !s.is_empty()
                            && let Ok(res) = tab.editor.insert_text(&s, &mut measurer)
                        {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            keep_cursor_comfortable = true;
                        }
                    }
                    _ => {
                        tab.ime_preedit.clear();
                    }
                },
                Event::Key {
                    key,
                    pressed: true,
                    modifiers: mods,
                    ..
                } => {
                    let ctrl = mods.ctrl || mods.command;

                    // Intercept navigation/accept keys when LSP completion popup is open
                    if completion.open && completion.tab_path == tab.path && !ctrl && !mods.alt {
                        match key {
                            Key::ArrowDown if !filtered_indices.is_empty() => {
                                completion.selected =
                                    (completion.selected + 1) % filtered_indices.len();
                                continue;
                            }
                            Key::ArrowUp if !filtered_indices.is_empty() => {
                                completion.selected = if completion.selected == 0 {
                                    filtered_indices.len() - 1
                                } else {
                                    completion.selected - 1
                                };
                                continue;
                            }
                            Key::Enter | Key::Tab if !filtered_indices.is_empty() => {
                                let idx = filtered_indices
                                    [completion.selected.min(filtered_indices.len() - 1)];
                                output.accept_completion = Some(completion.items[idx].clone());
                                completion.open = false;
                                continue;
                            }
                            Key::Escape => {
                                completion.open = false;
                                continue;
                            }
                            _ => {}
                        }
                    }

                    if hover.open && key == Key::Escape {
                        hover.open = false;
                        output.dismiss_signature_help = true;
                        continue;
                    }
                    if key == Key::Escape {
                        output.dismiss_signature_help = true;
                        if tab.editor.is_in_linked_editing() {
                            if let Ok(res) = tab.editor.cancel_linked_editing(&mut measurer) {
                                apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            }
                            continue;
                        }
                    }

                    // Linked Editing (VS Code snippet tabstops): Tab / Shift+Tab jumps between $1, $2, $0
                    if !ctrl && !mods.alt && key == Key::Tab && tab.editor.is_in_linked_editing() {
                        let nav_res = if mods.shift {
                            tab.editor.linked_editing_prev(&mut measurer)
                        } else {
                            tab.editor.linked_editing_next(&mut measurer)
                        };
                        if let Ok(res) = nav_res {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            keep_cursor_comfortable = true;
                        }
                        continue;
                    }

                    // LSP keyboard shortcuts (VS Code bindings)
                    if ctrl && mods.shift && !mods.alt && key == Key::Space {
                        let pos = tab.editor.cursor_position();
                        output.request_signature_help = Some((
                            pos.line.max(0) as usize,
                            pos.column.max(0) as usize,
                            None,
                            false,
                        ));
                        continue;
                    }
                    if ctrl && !mods.shift && key == Key::Space {
                        completion.auto_trigger_at = None;
                        let pos = tab.editor.cursor_position();
                        output.request_completion = Some((
                            pos.line.max(0) as usize,
                            pos.column.max(0) as usize,
                            None,
                            true,
                        ));
                        continue;
                    }
                    if key == Key::F12 && !ctrl && !mods.alt && !mods.shift {
                        let pos = tab.editor.cursor_position();
                        output.request_definition =
                            Some((pos.line.max(0) as usize, pos.column.max(0) as usize));
                        continue;
                    }
                    if key == Key::F12 && mods.shift && !ctrl && !mods.alt {
                        let pos = tab.editor.cursor_position();
                        output.request_references =
                            Some((pos.line.max(0) as usize, pos.column.max(0) as usize));
                        continue;
                    }
                    if key == Key::F12 && ctrl && !mods.alt && !mods.shift {
                        let pos = tab.editor.cursor_position();
                        output.request_implementation =
                            Some((pos.line.max(0) as usize, pos.column.max(0) as usize));
                        continue;
                    }
                    if key == Key::F12 && mods.alt && !ctrl && !mods.shift {
                        let pos = tab.editor.cursor_position();
                        output.request_type_definition =
                            Some((pos.line.max(0) as usize, pos.column.max(0) as usize));
                        continue;
                    }
                    if key == Key::F2 && !ctrl && !mods.alt && !mods.shift {
                        let pos = tab.editor.cursor_position();
                        output.request_rename =
                            Some((pos.line.max(0) as usize, pos.column.max(0) as usize));
                        continue;
                    }
                    if ctrl && !mods.shift && !mods.alt && key == Key::Period {
                        let pos = tab.editor.cursor_position();
                        output.request_code_action =
                            Some((pos.line.max(0) as usize, pos.column.max(0) as usize));
                        continue;
                    }
                    if ctrl && mods.shift && !mods.alt && key == Key::O {
                        output.request_document_symbols = true;
                        continue;
                    }
                    if ctrl && !mods.shift && !mods.alt && key == Key::T {
                        output.request_workspace_symbols = true;
                        continue;
                    }
                    if ctrl && !mods.shift && key == Key::K {
                        let pos = tab.editor.cursor_position();
                        output.request_hover = Some((
                            pos.line.max(0) as usize,
                            pos.column.max(0) as usize,
                            false,
                        ));
                        continue;
                    }
                    if mods.shift && mods.alt && !ctrl && key == Key::F {
                        output.request_format = true;
                        continue;
                    }
                    if mods.shift && mods.alt && !ctrl && key == Key::ArrowRight {
                        output.expand_selection = true;
                        continue;
                    }
                    if mods.shift && mods.alt && !ctrl && key == Key::ArrowLeft {
                        output.shrink_selection = true;
                        continue;
                    }
                    if mods.shift && mods.alt && !ctrl && key == Key::H {
                        let pos = tab.editor.cursor_position();
                        output.request_call_hierarchy =
                            Some((pos.line.max(0) as usize, pos.column.max(0) as usize));
                        continue;
                    }

                    if ctrl && key == Key::S {
                        output.save_requested = true;
                        continue;
                    }
                    if ctrl && key == Key::F {
                        output.open_find = true;
                        continue;
                    }
                    if ctrl && key == Key::H {
                        output.open_replace = true;
                        continue;
                    }
                    if ctrl && key == Key::Z && !mods.shift {
                        if let Ok(res) = tab.editor.undo(&mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            keep_cursor_comfortable = true;
                        }
                        continue;
                    }
                    if ctrl && (key == Key::Y || (key == Key::Z && mods.shift)) {
                        if let Ok(res) = tab.editor.redo(&mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            keep_cursor_comfortable = true;
                        }
                        continue;
                    }
                    if ctrl && key == Key::A {
                        if let Ok(res) = tab.editor.select_all(&mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                        continue;
                    }
                    // VS Code code folding shortcuts:
                    // Ctrl+Shift+[ / ] -> fold / unfold current region
                    // Ctrl+Alt+[ / ]   -> fold all / unfold all
                    if ctrl && mods.shift && !mods.alt && key == Key::OpenBracket {
                        let line = tab.editor.cursor_position().line.max(0) as usize;
                        if let Ok(res) = tab.editor.fold_at(line) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            needs_rebuild = true;
                            keep_cursor_comfortable = true;
                        }
                        continue;
                    }
                    if ctrl && mods.shift && !mods.alt && key == Key::CloseBracket {
                        let line = tab.editor.cursor_position().line.max(0) as usize;
                        if let Ok(res) = tab.editor.unfold_at(line) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            needs_rebuild = true;
                            keep_cursor_comfortable = true;
                        }
                        continue;
                    }
                    if ctrl && mods.alt && key == Key::OpenBracket {
                        if let Ok(res) = tab.editor.fold_all() {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            needs_rebuild = true;
                        }
                        continue;
                    }
                    if ctrl && mods.alt && key == Key::CloseBracket {
                        if let Ok(res) = tab.editor.unfold_all() {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            needs_rebuild = true;
                        }
                        continue;
                    }

                    if let Some(se_key) = map_special_key(key) {
                        if matches!(
                            se_key,
                            KeyCode::Left
                                | KeyCode::Right
                                | KeyCode::Up
                                | KeyCode::Down
                                | KeyCode::Home
                                | KeyCode::End
                                | KeyCode::PageUp
                                | KeyCode::PageDown
                                | KeyCode::Enter
                        ) {
                            completion.open = false;
                            completion.auto_trigger_at = None;
                            hover.open = false;
                            hover.popup_rect = None;
                        }
                        let se_mods = map_modifiers(mods);
                        if let Ok(res) =
                            tab.editor
                                .handle_key_event(se_key, None, se_mods, &mut measurer)
                        {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                            if res.cursor_changed || !res.text_changes.is_empty() {
                                keep_cursor_comfortable = true;
                            }
                            if se_key == KeyCode::Enter && res.handled {
                                let pos = tab.editor.cursor_position();
                                output.typed_char = Some((
                                    pos.line.max(0) as usize,
                                    pos.column.max(0) as usize,
                                    "\n".to_string(),
                                ));
                            }
                            if se_key == KeyCode::Backspace && completion.open {
                                let prefix = extract_identifier_prefix(tab);
                                if prefix.is_empty() {
                                    completion.open = false;
                                    completion.auto_trigger_at = None;
                                } else if (tab.editor.cursor_position().column.max(0) as usize)
                                    < completion.anchor_col
                                {
                                    completion.auto_trigger_at = Some(Instant::now());
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Debounced auto-completion trigger when typing identifiers (e.g. `ed` -> `editor`)
    if output.request_completion.is_none()
        && let Some(since) = completion.auto_trigger_at
    {
        const AUTO_COMPLETION_DELAY_MS: u64 = 80;
        let elapsed_ms = since.elapsed().as_millis() as u64;
        if elapsed_ms >= AUTO_COMPLETION_DELAY_MS {
            completion.auto_trigger_at = None;
            let prefix = extract_identifier_prefix(tab);
            if prefix
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            {
                let pos = tab.editor.cursor_position();
                output.request_completion = Some((
                    pos.line.max(0) as usize,
                    pos.column.max(0) as usize,
                    None,
                    false,
                ));
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(
                AUTO_COMPLETION_DELAY_MS.saturating_sub(elapsed_ms).max(16),
            ));
        }
    }

    // Advance core animations (fling / scrollbar fade / edge scroll)
    if let Ok(anim_res) = tab.editor.tick_animations(&mut measurer) {
        if anim_res.needs_redraw || anim_res.scroll_changed {
            needs_rebuild = true;
        }
        if anim_res.animation_flags != 0 {
            let delay = anim_res.next_animation_delay_ms.max(16) as u64;
            ctx.request_repaint_after(Duration::from_millis(delay));
        }
    }

    // Keep comfortable surrounding lines around the active caret (and clear of the bottom
    // horizontal scrollbar!) whenever typing, editing, or keyboard-navigating.
    if keep_cursor_comfortable && ensure_cursor_comfort_margin(tab, line_height, &mut measurer) {
        needs_rebuild = true;
    }

    if needs_rebuild
        && let Ok(model) = tab.editor.build_render_model(&mut measurer)
    {
        tab.render_model = Some(model);
    }

    // Paint the EditorRenderModel via egui::Painter
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::bg_editor());
    let hover_pos = ui.input(|i| i.pointer.hover_pos());
    let scroll_metrics = tab.editor.scroll_metrics().ok();

    if let Some(model) = &tab.render_model {
        // Set pointer cursor icon hint
        if response.hovered() {
            let icon = match model.pointer_cursor_type {
                PointerCursorType::Text => CursorIcon::Text,
                PointerCursorType::Hand => CursorIcon::PointingHand,
                PointerCursorType::Default => CursorIcon::Default,
            };
            ctx.set_cursor_icon(icon);
        }

        // Only draw the horizontal scrollbar when content truly overflows the text area or is scrolled
        let show_real_h_scrollbar = scroll_metrics.as_ref().is_none_or(|sm| {
            let text_area_w = (sm.viewport_size.width - model.split_x.max(0.0)).max(0.0);
            sm.scroll_x > 0.5 || sm.content_size.width > text_area_w + 1.0
        });

        paint_render_model(
            &painter,
            &ctx,
            rect,
            model,
            font_size,
            ascent,
            line_height,
            has_focus,
            tab.cursor_blink_epoch,
            &tab.ime_preedit,
            hover_pos,
            show_real_h_scrollbar,
        );

        // Inform OS IME where the caret is so Chinese/CJK candidate boxes track the cursor
        if has_focus {
            let (cx, cy, ch) = tab.editor.cursor_rect();
            let caret_rect = Rect::from_min_size(
                rect.min + egui::vec2(cx, cy),
                egui::vec2(2.0, ch.max(line_height)),
            );
            let to_global = ctx
                .layer_transform_to_global(ui.layer_id())
                .unwrap_or_default();
            ctx.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: to_global * rect,
                    cursor_rect: to_global * caret_rect,
                    should_interrupt_composition: false,
                });
            });
            // Gentle caret blink cadence (only while focused)
            ctx.request_repaint_after(Duration::from_millis(530));
        }

        // VS Code-style LSP Completion Popup anchored cleanly below the caret
        if completion.open && completion.tab_path == tab.path {
            let prefix = extract_identifier_prefix(tab);
            let visible = filter_completion_indices(&completion.items, &prefix);
            if visible.is_empty() {
                completion.open = false;
            } else {
                completion.selected = completion.selected.min(visible.len() - 1);
                let (cx, cy, ch) = tab.editor.cursor_rect();
                let anchor = Pos2::new(
                    (rect.min.x + cx).clamp(rect.min.x + 8.0, (rect.max.x - 320.0).max(rect.min.x)),
                    (rect.min.y + cy + ch.max(line_height) + 2.0)
                        .min((rect.max.y - 180.0).max(rect.min.y + 8.0)),
                );
                if let Some(chosen) = show_completion_popup(&ctx, anchor, completion, &visible) {
                    output.accept_completion = Some(chosen);
                    completion.open = false;
                }
            }
        }

        // Automatic mouse-dwell LSP Hover & Diagnostics (320ms dwell over any symbol/diagnostic)
        if output.request_hover.is_none() {
            let any_down = ui.input(|i| i.pointer.any_down());
            let pointer_in_popup = hover.open
                && hover_pos.is_some_and(|p| {
                    hover.popup_rect.is_some_and(|r| {
                        Rect::from_min_max(Pos2::new(r[0], r[1]), Pos2::new(r[2], r[3]))
                            .expand(12.0)
                            .contains(p)
                    })
                });
            if pointer_in_popup {
                // Keep sticky hover card open while user moves mouse inside it to read/scroll
            } else if !completion.open && !any_down && response.hovered()
                && let Some(pos) = hover_pos
                && pos.x >= rect.min.x + model.split_x
            {
                let moved = hover
                    .pointer_pos
                    .is_none_or(|prev| Pos2::new(prev[0], prev[1]).distance(pos) > 4.0);
                if moved {
                    hover.pointer_pos = Some([pos.x, pos.y]);
                    hover.pointer_still_since = Some(Instant::now());
                    if hover.open && hover.from_mouse {
                        let still_same_symbol = hit_test_render_model(
                            model,
                            rect.min,
                            pos,
                            line_height,
                            ascent,
                            &ctx,
                            font_size,
                        )
                        .is_some_and(|(hl, hc)| {
                            hl == hover.line && (hc as isize - hover.col as isize).abs() <= 6
                        });
                        if !still_same_symbol {
                            hover.open = false;
                            hover.queried_pos = None;
                            hover.popup_rect = None;
                        }
                    }
                    ctx.request_repaint_after(Duration::from_millis(330));
                } else if let Some(since) = hover.pointer_still_since {
                    const HOVER_DWELL_MS: u64 = 320;
                    let elapsed_ms = since.elapsed().as_millis() as u64;
                    if elapsed_ms >= HOVER_DWELL_MS {
                        if let Some((h_line, h_col)) = hit_test_render_model(
                            model,
                            rect.min,
                            pos,
                            line_height,
                            ascent,
                            &ctx,
                            font_size,
                        ) && hover.queried_pos != Some((h_line, h_col))
                            && has_hover_target_at(tab, h_line, h_col)
                        {
                            hover.queried_pos = Some((h_line, h_col));
                            output.request_hover = Some((h_line, h_col, true));
                        }
                    } else {
                        ctx.request_repaint_after(Duration::from_millis(
                            HOVER_DWELL_MS.saturating_sub(elapsed_ms).max(16),
                        ));
                    }
                }
            } else {
                hover.pointer_pos = None;
                hover.pointer_still_since = None;
                if hover.open && hover.from_mouse {
                    hover.open = false;
                    hover.queried_pos = None;
                    hover.popup_rect = None;
                }
            }
        }

        // VS Code-style LSP Hover & Diagnostic Tooltip anchored near the hovered symbol / caret
        if hover.open && hover.tab_path == tab.path {
            let (px, py, ph) = tab.editor.position_rect(hover.line, hover.col);
            let above = rect.min.y + py > rect.min.y + 140.0;
            let anchor_y = if above {
                rect.min.y + py - 4.0
            } else {
                rect.min.y + py + ph.max(line_height) + 4.0
            };
            let anchor = Pos2::new(
                (rect.min.x + px).clamp(rect.min.x + 8.0, (rect.max.x - 420.0).max(rect.min.x)),
                anchor_y,
            );
            show_hover_popup(&ctx, anchor, above, hover);
        } else {
            hover.popup_rect = None;
        }
    }

    output.canvas_rect = rect;
    output
}

#[allow(clippy::too_many_arguments)]
fn paint_render_model(
    painter: &egui::Painter,
    ctx: &egui::Context,
    rect: Rect,
    model: &EditorRenderModel,
    font_size: f32,
    ascent: f32,
    line_height: f32,
    has_focus: bool,
    blink_epoch: Instant,
    ime_preedit: &str,
    hover_pos: Option<Pos2>,
    show_real_h_scrollbar: bool,
) {
    let origin = rect.min;
    let font_id = FontId::monospace(font_size);

    // 1. Current line highlight across full editor width
    match model.current_line_render_mode {
        CurrentLineRenderMode::Background => {
            let y = origin.y + model.current_line.y;
            let row_rect = Rect::from_min_size(
                Pos2::new(origin.x, y),
                Vec2::new(rect.width(), line_height),
            );
            painter.rect_filled(row_rect, 0.0, theme::bg_current_line());
        }
        CurrentLineRenderMode::Border => {
            let y = origin.y + model.current_line.y;
            let row_rect = Rect::from_min_size(
                Pos2::new(origin.x, y),
                Vec2::new(rect.width(), line_height),
            );
            painter.rect_stroke(
                row_rect,
                0.0,
                Stroke::new(1.0, theme::border_strong()),
                StrokeKind::Inside,
            );
        }
        CurrentLineRenderMode::None => {}
    }

    // 2. Range-effect backgrounds (selections, search matches, bracket matches)
    for item in &model.range_effects {
        let r = Rect::from_min_size(
            origin + Vec2::new(item.rect.origin.x, item.rect.origin.y),
            Vec2::new(item.rect.width, item.rect.height),
        );
        if item.style.background_color != 0 {
            painter.rect_filled(r, 2.0, theme::argb_to_color32(item.style.background_color));
        }
        if item.style.border_color != 0 {
            painter.rect_stroke(
                r,
                2.0,
                Stroke::new(1.0, theme::argb_to_color32(item.style.border_color)),
                StrokeKind::Inside,
            );
        }
    }

    // 3. Structural indent guides
    for seg in &model.guide_segments {
        painter.line_segment(
            [
                origin + Vec2::new(seg.start.x, seg.start.y),
                origin + Vec2::new(seg.end.x, seg.end.y),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x3B, 0x44, 0x5C, 0x80)),
        );
    }

    // 4. Text runs clipped to content region (right of gutter split)
    let text_clip = Rect::from_min_max(
        Pos2::new(origin.x + model.split_x.max(0.0), origin.y),
        rect.max,
    );
    let text_painter = painter.with_clip_rect(text_clip);

    for line in &model.lines {
        if line.line_background_color != 0 {
            let y = origin.y + line.line_number_position.y - ascent;
            text_painter.rect_filled(
                Rect::from_min_size(Pos2::new(text_clip.min.x, y), Vec2::new(text_clip.width(), line_height)),
                0.0,
                theme::argb_to_color32(line.line_background_color),
            );
        }

        // Paint per-run text backgrounds before batched text galleys so glyphs always draw on top.
        for run in &line.runs {
            if run.text.is_empty()
                || matches!(
                    run.run_type,
                    VisualRunType::CodeLens
                        | VisualRunType::InlayHint
                        | VisualRunType::FoldPlaceholder
                )
            {
                continue;
            }
            if run.style.background_color != 0 {
                let pos = origin + Vec2::new(run.x, run.y - ascent);
                text_painter.rect_filled(
                    Rect::from_min_size(pos, Vec2::new(run.width.max(1.0), line_height)),
                    0.0,
                    theme::argb_to_color32(run.style.background_color),
                );
            }
        }

        let mut text_batch: Option<TextRunBatch> = None;

        for run in &line.runs {
            if run.text.is_empty() {
                flush_text_batch(&text_painter, ctx, origin, text_batch.take());
                continue;
            }
            let top_y = run.y - ascent;
            let pos = origin + Vec2::new(run.x, top_y);

            if run.run_type == VisualRunType::CodeLens {
                flush_text_batch(&text_painter, ctx, origin, text_batch.take());
                let lens_font = FontId::proportional((font_size * 0.86).max(10.0));
                let lens_color = if run.active {
                    theme::accent_blue()
                } else {
                    theme::text_muted()
                };
                let galley = ctx.fonts_mut(|f| f.layout_no_wrap(run.text.clone(), lens_font, lens_color));
                text_painter.galley(Pos2::new(pos.x, pos.y + 1.0), galley, lens_color);
                continue;
            }

            if run.run_type == VisualRunType::InlayHint {
                flush_text_batch(&text_painter, ctx, origin, text_batch.take());
                if run.color_value != 0 {
                    let swatch_size = (line_height - 5.0).clamp(9.0, 14.0);
                    let sx = pos.x + ((run.width - swatch_size) * 0.5).max(1.0);
                    let sy = pos.y + (line_height - swatch_size) * 0.5;
                    let swatch_rect =
                        Rect::from_min_size(Pos2::new(sx, sy), Vec2::splat(swatch_size));
                    text_painter.rect_filled(
                        swatch_rect,
                        2.0,
                        theme::argb_to_color32(run.color_value),
                    );
                    text_painter.rect_stroke(
                        swatch_rect,
                        2.0,
                        Stroke::new(1.0, theme::border_strong()),
                        StrokeKind::Inside,
                    );
                    continue;
                }
                let margin = run.margin.max(1.5);
                let pill_w = (run.width - margin * 2.0).max(8.0);
                let pill_rect = Rect::from_min_size(
                    Pos2::new(pos.x + margin, pos.y + 1.5),
                    Vec2::new(pill_w, (line_height - 3.0).max(11.0)),
                );
                let pill_bg = theme::bg_elevated().gamma_multiply(0.85);
                text_painter.rect_filled(pill_rect, 3.0, pill_bg);
                let hint_font = FontId::monospace((font_size * 0.88).max(9.5));
                text_painter.text(
                    pill_rect.center(),
                    Align2::CENTER_CENTER,
                    &run.text,
                    hint_font,
                    theme::text_muted(),
                );
                continue;
            }

            if run.run_type == VisualRunType::FoldPlaceholder {
                flush_text_batch(&text_painter, ctx, origin, text_batch.take());
                let trimmed = run.text.trim();
                let label = if trimmed.is_empty() { "…" } else { trimmed };
                let margin = run.margin.max(2.0);
                let pill_w = (run.width - margin * 2.0).max(16.0);
                let pill_rect = Rect::from_min_size(
                    Pos2::new(pos.x + margin, pos.y + 1.5),
                    Vec2::new(pill_w, (line_height - 3.0).max(12.0)),
                );
                text_painter.rect_filled(pill_rect, 3.0, theme::bg_elevated());
                text_painter.rect_stroke(
                    pill_rect,
                    3.0,
                    Stroke::new(1.0, theme::border_strong()),
                    StrokeKind::Inside,
                );
                text_painter.text(
                    pill_rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    font_id.clone(),
                    theme::text_secondary(),
                );
                continue;
            }

            let color = resolve_visual_run_color(run);

            // Tab runs carry SweetEditor's computed tab-stop width, so keep them standalone.
            if run.run_type == VisualRunType::Tab {
                flush_text_batch(&text_painter, ctx, origin, text_batch.take());
                let standalone =
                    TextRunBatch::new(ctx, origin, run.x, top_y, &run.text, &font_id, color, run.width);
                flush_text_batch(&text_painter, ctx, origin, Some(standalone));
                continue;
            }

            let can_append = text_batch.as_ref().is_some_and(|b| {
                (b.top_y - top_y).abs() <= 0.05 && (run.x - b.expected_end_x).abs() <= 0.05
            });
            if !can_append {
                flush_text_batch(&text_painter, ctx, origin, text_batch.take());
            }

            match text_batch.as_mut() {
                Some(batch) => batch.append(&run.text, &font_id, color, run.x + run.width),
                None => {
                    text_batch = Some(TextRunBatch::new(
                        ctx, origin, run.x, top_y, &run.text, &font_id, color, run.width,
                    ));
                }
            }
        }

        flush_text_batch(&text_painter, ctx, origin, text_batch.take());

        // Paint run-level text overlays (link underlines & strikethroughs) above the batched text.
        for run in &line.runs {
            if run.text.is_empty()
                || matches!(
                    run.run_type,
                    VisualRunType::CodeLens
                        | VisualRunType::InlayHint
                        | VisualRunType::FoldPlaceholder
                )
            {
                continue;
            }
            let pos = origin + Vec2::new(run.x, run.y - ascent);
            let color = resolve_visual_run_color(run);

            if run.run_type == VisualRunType::Link {
                let uy = pos.y + ascent + 1.5;
                text_painter.line_segment(
                    [Pos2::new(pos.x, uy), Pos2::new(pos.x + run.width, uy)],
                    Stroke::new(
                        1.0,
                        if run.active {
                            theme::accent_blue()
                        } else {
                            color.gamma_multiply(0.7)
                        },
                    ),
                );
            }

            if (run.style.font_style & sweeteditor::FONT_STYLE_STRIKETHROUGH) != 0 {
                let sy = pos.y + ascent * 0.55;
                text_painter.line_segment(
                    [Pos2::new(pos.x, sy), Pos2::new(pos.x + run.width, sy)],
                    Stroke::new(1.0, color),
                );
            }
        }
    }

    // 5. Range-effect underlines (diagnostics wavy squiggles / IME / links)
    for item in &model.range_effects {
        let ustyle = RangeEffectUnderlineStyle::from_i32(item.style.underline_style);
        if item.style.underline_color != 0 && ustyle != RangeEffectUnderlineStyle::None {
            let color = theme::argb_to_color32(item.style.underline_color);
            let y = origin.y + item.rect.origin.y + item.rect.height - 1.5;
            let x0 = origin.x + item.rect.origin.x;
            let x1 = x0 + item.rect.width.max(6.0);
            match ustyle {
                RangeEffectUnderlineStyle::Wavy => {
                    let step = 3.0f32;
                    let amp = 1.6f32;
                    let mut pts = Vec::new();
                    let mut x = x0;
                    let mut up = true;
                    while x < x1 {
                        pts.push(Pos2::new(x, if up { y - amp } else { y + amp * 0.5 }));
                        up = !up;
                        x += step;
                    }
                    pts.push(Pos2::new(x1, if up { y - amp } else { y + amp * 0.5 }));
                    text_painter.add(egui::Shape::line(pts, Stroke::new(1.2, color)));
                }
                RangeEffectUnderlineStyle::Dashed => {
                    let mut x = x0;
                    while x < x1 {
                        let seg_end = (x + 3.0).min(x1);
                        text_painter.line_segment(
                            [Pos2::new(x, y), Pos2::new(seg_end, y)],
                            Stroke::new(1.2, color),
                        );
                        x += 6.0;
                    }
                }
                _ => {
                    text_painter.line_segment(
                        [Pos2::new(x0, y), Pos2::new(x1, y)],
                        Stroke::new(1.5, color),
                    );
                }
            }
        }
    }

    // 6. Caret + optional IME preedit composition overlay
    if model.cursor.visible && has_focus {
        let elapsed_ms = blink_epoch.elapsed().as_millis();
        let caret_on = (elapsed_ms / 530).is_multiple_of(2) || !ime_preedit.is_empty();
        if caret_on {
            let cx = origin.x + model.cursor.position.x;
            let cy = origin.y + model.cursor.position.y;
            let ch = model.cursor.height.max(line_height);
            text_painter.rect_filled(
                Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(2.0, ch)),
                0.0,
                theme::editor_caret(),
            );
        }

        if !ime_preedit.is_empty() {
            let cx = origin.x + model.cursor.position.x;
            let cy = origin.y + model.cursor.position.y;
            let galley = ctx.fonts_mut(|f| {
                f.layout_no_wrap(ime_preedit.to_string(), font_id.clone(), theme::text_primary())
            });
            let bg_rect = Rect::from_min_size(
                Pos2::new(cx, cy),
                Vec2::new(galley.size().x + 4.0, line_height),
            );
            text_painter.rect_filled(bg_rect, 2.0, theme::bg_elevated());
            text_painter.galley(Pos2::new(cx + 2.0, cy), galley, theme::text_primary());
            text_painter.line_segment(
                [
                    Pos2::new(bg_rect.min.x, bg_rect.max.y - 1.0),
                    Pos2::new(bg_rect.max.x, bg_rect.max.y - 1.0),
                ],
                Stroke::new(1.5, theme::accent_cyan()),
            );
        }
    }

    // 7. Sticky gutter overlay (line numbers + split line + fold arrows)
    if model.gutter_visible && model.split_x > 0.0 {
        let gutter_rect =
            Rect::from_min_size(origin, Vec2::new(model.split_x, rect.height()));
        painter.rect_filled(gutter_rect, 0.0, theme::bg_gutter());

        if model.current_line_render_mode == CurrentLineRenderMode::Background {
            let y = origin.y + model.current_line.y;
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(origin.x, y), Vec2::new(model.split_x, line_height)),
                0.0,
                theme::bg_current_line(),
            );
        }

        let active_line = model.cursor.text_position.line;
        let gutter_painter = painter.with_clip_rect(gutter_rect);
        let mut last_drawn_num = -1;
        for line in &model.lines {
            if line.line_number < 0 || line.line_number == last_drawn_num {
                continue;
            }
            last_drawn_num = line.line_number;
            let color = if line.logical_line == active_line {
                theme::editor_line_number_active()
            } else {
                theme::editor_line_number()
            };
            let pos = origin
                + Vec2::new(
                    line.line_number_position.x,
                    line.line_number_position.y - ascent,
                );
            let galley = ctx.fonts_mut(|f| {
                f.layout_no_wrap(line.line_number.to_string(), font_id.clone(), color)
            });
            gutter_painter.galley(pos, galley, color);
        }

        for marker in &model.fold_markers {
            if marker.fold_state == FoldState::None {
                continue;
            }
            let r = Rect::from_min_size(
                origin + Vec2::new(marker.rect.origin.x, marker.rect.origin.y),
                Vec2::new(marker.rect.width, marker.rect.height),
            );
            let hovered = hover_pos.is_some_and(|p| r.expand(2.0).contains(p));
            let expanded = marker.fold_state == FoldState::Expanded;
            let color = if hovered {
                theme::text_bright()
            } else if !expanded {
                theme::text_primary()
            } else {
                theme::text_secondary()
            };
            theme::paint_chevron(&gutter_painter, r.center(), expanded, 6.8, color);
        }

        if model.split_line_visible {
            let sx = origin.x + model.split_x;
            painter.line_segment(
                [Pos2::new(sx, origin.y), Pos2::new(sx, rect.max.y)],
                Stroke::new(1.0, theme::border_subtle()),
            );
        }
    }

    // 8. Scrollbars
    paint_scrollbar(painter, origin, &model.vertical_scrollbar, true, hover_pos);
    if show_real_h_scrollbar {
        paint_scrollbar(painter, origin, &model.horizontal_scrollbar, false, hover_pos);
    }
}

fn resolve_visual_run_color(run: &sweeteditor::VisualRun) -> Color32 {
    let mut color = if run.style.color != 0 {
        theme::argb_to_color32(run.style.color)
    } else {
        theme::text_primary()
    };
    if run.run_type == VisualRunType::PhantomText {
        color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 128);
    } else if run.run_type == VisualRunType::Whitespace || run.run_type == VisualRunType::Tab {
        color = theme::text_muted();
    }
    color
}

/// Batches contiguous text runs on a `VisualLine` into a single `LayoutJob` anchored to an exact
/// physical pixel boundary while forwarding the subpixel fractional offset via `leading_space`.
///
/// This prevents epaint's `galley_pos.round_to_pixels` and `SubpixelBin` phase resets from shifting
/// glyphs when SweetEditor splits a run across selection, search, or document-highlight boundaries.
struct TextRunBatch {
    base_x: f32,
    top_y: f32,
    expected_end_x: f32,
    job: egui::text::LayoutJob,
}

impl TextRunBatch {
    #[allow(clippy::too_many_arguments)]
    fn new(
        ctx: &egui::Context,
        origin: Pos2,
        run_x: f32,
        top_y: f32,
        text: &str,
        font_id: &FontId,
        color: Color32,
        width: f32,
    ) -> Self {
        let ppp = ctx.pixels_per_point();
        let exact_x = origin.x + run_x;
        let base_x = (exact_x * ppp).floor() / ppp;
        let subpixel_lead = (exact_x - base_x).max(0.0);

        let mut job = egui::text::LayoutJob {
            wrap: egui::text::TextWrapping {
                max_width: f32::INFINITY,
                ..Default::default()
            },
            break_on_newline: false,
            round_output_to_gui: false,
            ..Default::default()
        };
        job.append(
            text,
            subpixel_lead,
            egui::TextFormat::simple(font_id.clone(), color),
        );
        Self {
            base_x,
            top_y,
            expected_end_x: run_x + width,
            job,
        }
    }

    fn append(&mut self, text: &str, font_id: &FontId, color: Color32, end_x: f32) {
        // `LayoutJob::append` with `leading_space == 0.0` automatically merges adjacent runs that
        // share the same `TextFormat` into a single section (keeping shaping/ligatures invariant)
        // while letting differently colored runs share one continuous `cursor_x_px` subpixel stream.
        self.job
            .append(text, 0.0, egui::TextFormat::simple(font_id.clone(), color));
        self.expected_end_x = end_x;
    }
}

fn flush_text_batch(
    painter: &egui::Painter,
    ctx: &egui::Context,
    origin: Pos2,
    batch: Option<TextRunBatch>,
) {
    let Some(batch) = batch else {
        return;
    };
    if batch.job.is_empty() {
        return;
    }
    let galley = ctx.fonts_mut(|f| f.layout_job(batch.job));
    painter.galley(
        Pos2::new(batch.base_x, origin.y + batch.top_y),
        galley,
        theme::text_primary(),
    );
}

/// Ensures the active caret has comfortable vertical & horizontal breathing room when editing
/// or navigating with the keyboard — notably keeping the cursor line well clear of the bottom
/// horizontal scrollbar instead of barely hugging the last pixel of the viewport.
pub fn ensure_cursor_comfort_margin(
    tab: &mut EditorTab,
    fallback_line_height: f32,
    measurer: &mut EguiTextMeasurer<'_>,
) -> bool {
    let Ok(scroll) = tab.editor.scroll_metrics() else {
        return false;
    };
    let vp_h = scroll.viewport_size.height;
    let vp_w = scroll.viewport_size.width;
    if vp_h <= 1.0 || vp_w <= 1.0 {
        return false;
    }

    let (cx, cy, ch) = tab.editor.cursor_rect();
    let eff_line_h = ch.max(fallback_line_height).max(16.0);

    let max_top = ((vp_h - eff_line_h) * 0.25).max(0.0);
    let top_margin = (eff_line_h * 2.0).min(max_top);

    let sb_clearance = if scroll.can_scroll_x { 14.0 } else { 6.0 };
    let max_bottom = ((vp_h - eff_line_h - top_margin) * 0.45).max(0.0);
    let bottom_margin = (eff_line_h * 3.0 + sb_clearance).min(max_bottom);

    let mut target_y = scroll.scroll_y;
    if cy < top_margin && scroll.scroll_y > 0.0 {
        target_y = (scroll.scroll_y - (top_margin - cy)).max(0.0);
    } else if cy + eff_line_h > vp_h - bottom_margin && scroll.scroll_y < scroll.max_scroll_y {
        let overshoot = (cy + eff_line_h) - (vp_h - bottom_margin);
        target_y = (scroll.scroll_y + overshoot).min(scroll.max_scroll_y);
    }

    let mut target_x = scroll.scroll_x;
    let right_margin = if scroll.can_scroll_y { 36.0 } else { 24.0 };
    if scroll.can_scroll_x && cx > vp_w - right_margin && scroll.scroll_x < scroll.max_scroll_x {
        let overshoot = cx - (vp_w - right_margin);
        target_x = (scroll.scroll_x + overshoot + 24.0).min(scroll.max_scroll_x);
    }

    if (target_x - scroll.scroll_x).abs() > 0.5 || (target_y - scroll.scroll_y).abs() > 0.5 {
        let _ = tab.editor.set_scroll(target_x, target_y, measurer);
        true
    } else {
        false
    }
}

fn paint_scrollbar(
    painter: &egui::Painter,
    origin: Pos2,
    sb: &sweeteditor::ScrollbarModel,
    is_vertical: bool,
    hover_pos: Option<Pos2>,
) {
    if !sb.visible || sb.alpha <= 0.01 || sb.track.width <= 0.0 || sb.track.height <= 0.0 {
        return;
    }
    let track = Rect::from_min_size(
        origin + Vec2::new(sb.track.origin.x, sb.track.origin.y),
        Vec2::new(sb.track.width, sb.track.height),
    );
    let raw_thumb = Rect::from_min_size(
        origin + Vec2::new(sb.thumb.origin.x, sb.thumb.origin.y),
        Vec2::new(sb.thumb.width, sb.thumb.height),
    );
    if theme::scrollbar_track() != Color32::TRANSPARENT {
        painter.rect_filled(track, 0.0, theme::scrollbar_track().gamma_multiply(sb.alpha));
    }

    let hovered = hover_pos.is_some_and(|p| track.expand(2.0).contains(p));
    let thumb = if is_vertical {
        raw_thumb.shrink2(Vec2::new(1.5, 0.5))
    } else {
        raw_thumb.shrink2(Vec2::new(0.5, 1.5))
    };
    let base_color = if sb.thumb_active {
        theme::scrollbar_thumb_active()
    } else if hovered {
        theme::scrollbar_thumb_hover()
    } else {
        theme::scrollbar_thumb()
    };
    painter.rect_filled(thumb, 3.5, base_color.gamma_multiply(sb.alpha));
}

enum BreadcrumbFoldAction {
    None,
    FoldAll,
    UnfoldAll,
}

fn show_breadcrumb_bar(
    ui: &mut egui::Ui,
    tab: &EditorTab,
    wrap_lines: bool,
    remote_label: Option<&str>,
    output: &mut EditorViewOutput,
) -> BreadcrumbFoldAction {
    let mut fold_action = BreadcrumbFoldAction::None;
    egui::Frame::new()
        .fill(theme::bg_editor())
        .inner_margin(egui::Margin::symmetric(12, 3))
        .stroke(Stroke::new(0.0, Color32::TRANSPARENT))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (origin_tag, origin_color) = match &tab.source {
                    crate::state::TabSource::Remote(_) => {
                        (remote_label.unwrap_or("Remote"), theme::accent_cyan())
                    }
                    crate::state::TabSource::Local(_) => ("Local", theme::text_secondary()),
                    crate::state::TabSource::Untitled { .. } => ("Scratch", theme::accent_amber()),
                };
                ui.label(RichText::new(origin_tag).size(11.5).color(origin_color));
                ui.label(RichText::new("›").size(11.5).color(theme::text_muted()));

                let segments: Vec<&str> = tab
                    .path
                    .split(['/', '\\'])
                    .filter(|s| !s.is_empty())
                    .collect();
                let start = segments.len().saturating_sub(4);
                if start > 0 {
                    ui.label(RichText::new("…").size(11.5).color(theme::text_muted()));
                    ui.label(RichText::new("›").size(11.5).color(theme::text_muted()));
                }
                for (i, seg) in segments[start..].iter().enumerate() {
                    let is_last = start + i + 1 == segments.len();
                    let color = if is_last {
                        theme::text_primary()
                    } else {
                        theme::text_secondary()
                    };
                    ui.label(RichText::new(*seg).size(11.5).color(color));
                    if !is_last {
                        ui.label(RichText::new("›").size(11.5).color(theme::text_muted()));
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let wrap_text = if wrap_lines { "Wrap: On" } else { "Wrap: Off" };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(wrap_text)
                                    .size(11.0)
                                    .color(if wrap_lines {
                                        theme::text_bright()
                                    } else {
                                        theme::text_secondary()
                                    }),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Toggle Word Wrap (Alt+Z)")
                        .clicked()
                    {
                        output.toggle_wrap = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Unfold")
                                    .size(11.0)
                                    .color(theme::text_secondary()),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Unfold all regions (Ctrl+Alt+], current: Ctrl+Shift+])")
                        .clicked()
                    {
                        fold_action = BreadcrumbFoldAction::UnfoldAll;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Fold All")
                                    .size(11.0)
                                    .color(theme::text_secondary()),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Fold all regions (Ctrl+Alt+[, current: Ctrl+Shift+[)")
                        .clicked()
                    {
                        fold_action = BreadcrumbFoldAction::FoldAll;
                    }
                });
            });
        });
    let line_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [
            Pos2::new(line_rect.min.x, line_rect.min.y),
            Pos2::new(line_rect.max.x, line_rect.min.y),
        ],
        Stroke::new(1.0, theme::border_subtle()),
    );
    fold_action
}

fn show_highlighter_conflict_banner(
    ui: &mut egui::Ui,
    tab: &EditorTab,
    output: &mut EditorViewOutput,
) {
    let t = theme::current();
    egui::Frame::new()
        .fill(t.bg_elevated)
        .inner_margin(egui::Margin::symmetric(12, 5))
        .stroke(Stroke::new(1.0, t.accent_amber))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                ui.label(
                    RichText::new(format!(
                        "⚠ {} highlight plugins match this file — choose one:",
                        tab.grammar_candidates.len()
                    ))
                    .size(11.5)
                    .color(t.accent_amber),
                );
                for cand in &tab.grammar_candidates {
                    let is_sl = cand.engine == yare_syntax::GrammarBackend::SweetLine;
                    let fill = if is_sl { t.accent_remote } else { t.accent_blue };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(cand.display_label())
                                    .size(11.0)
                                    .color(t.text_on_accent),
                            )
                            .fill(fill),
                        )
                        .on_hover_text(format!(
                            "Enable `{}` ({}) for this file type",
                            cand.plugin_name, cand.syntax_key
                        ))
                        .clicked()
                    {
                        output.select_grammar = Some(Some(cand.id.clone()));
                    }
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Plain Text")
                                .size(11.0)
                                .color(t.text_secondary),
                        )
                        .fill(t.bg_chrome),
                    )
                    .on_hover_text("Disable syntax highlighting for this file type")
                    .clicked()
                {
                    output.select_grammar = Some(None);
                }
            });
        });
}

fn show_find_bar(
    ui: &mut egui::Ui,
    tab: &mut EditorTab,
    find_bar: &mut FindBarState,
    measurer: &mut EguiTextMeasurer<'_>,
) -> bool {
    let mut jumped = false;
    egui::Frame::new()
        .fill(theme::bg_elevated())
        .stroke(Stroke::new(1.0, theme::border_strong()))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Find:").size(12.0).color(theme::text_secondary()));
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut find_bar.query)
                        .desired_width(210.0)
                        .hint_text("Search pattern..."),
                );
                if find_bar.request_focus {
                    resp.request_focus();
                    find_bar.request_focus = false;
                }

                let mut trigger_search = resp.changed();
                if ui
                    .selectable_label(find_bar.options.case_sensitive, "Aa")
                    .on_hover_text("Match case")
                    .clicked()
                {
                    find_bar.options.case_sensitive = !find_bar.options.case_sensitive;
                    trigger_search = true;
                }
                if ui
                    .selectable_label(find_bar.options.whole_word, "W")
                    .on_hover_text("Whole word")
                    .clicked()
                {
                    find_bar.options.whole_word = !find_bar.options.whole_word;
                    trigger_search = true;
                }
                if ui
                    .selectable_label(find_bar.options.use_regex, ".*")
                    .on_hover_text("Regular expression")
                    .clicked()
                {
                    find_bar.options.use_regex = !find_bar.options.use_regex;
                    trigger_search = true;
                }

                if trigger_search {
                    if find_bar.query.is_empty() {
                        let _ = tab.editor.clear_search();
                        find_bar.last_state = None;
                    } else {
                        let _ = tab.editor.search(&find_bar.query, &find_bar.options, measurer);
                        find_bar.last_state = tab.editor.search_state().ok();
                    }
                    tab.render_model = None;
                }

                let enter_next =
                    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.small_button("Prev").clicked() {
                    let _ = tab.editor.find_previous_search_match(measurer);
                    find_bar.last_state = tab.editor.search_state().ok();
                    tab.render_model = None;
                    jumped = true;
                }
                if ui.small_button("Next").clicked() || enter_next {
                    let _ = tab.editor.find_next_search_match(measurer);
                    find_bar.last_state = tab.editor.search_state().ok();
                    tab.render_model = None;
                    jumped = true;
                }

                if let Some(st) = &find_bar.last_state {
                    let counter = if st.match_count == 0 {
                        "0 matches".to_string()
                    } else {
                        format!("{}/{}", st.current_index + 1, st.match_count)
                    };
                    ui.label(
                        RichText::new(counter)
                            .size(11.5)
                            .color(theme::text_secondary()),
                    );
                }

                if ui
                    .selectable_label(find_bar.show_replace, "Replace")
                    .clicked()
                {
                    find_bar.show_replace = !find_bar.show_replace;
                }

                if ui.small_button("×").clicked()
                    || ui.input(|i| i.key_pressed(Key::Escape))
                {
                    find_bar.open = false;
                    let _ = tab.editor.clear_search();
                    find_bar.last_state = None;
                    tab.render_model = None;
                }
            });

            if find_bar.show_replace {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("With:")
                            .size(12.0)
                            .color(theme::text_secondary()),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut find_bar.replace_with)
                            .desired_width(210.0)
                            .hint_text("Replacement text..."),
                    );
                    if ui.small_button("Replace").clicked()
                        && let Ok(res) = tab
                            .editor
                            .replace_current_search_match(&find_bar.replace_with, measurer)
                    {
                        if !res.text_changes.is_empty() {
                            tab.dirty = true;
                            tab.needs_highlight = true;
                            tab.last_edit_at = Some(Instant::now());
                            tab.lsp_dirty_sync = true;
                            tab.last_lsp_edit_at = Some(Instant::now());
                            tab.pending_text_changes
                                .extend(res.text_changes.iter().cloned());
                            tab.pending_lsp_changes
                                .extend(res.text_changes.iter().cloned());
                        }
                        find_bar.last_state = tab.editor.search_state().ok();
                        tab.render_model = None;
                        jumped = true;
                    }
                    if ui.small_button("Replace All").clicked()
                        && let Ok(res) = tab
                            .editor
                            .replace_all_search_matches(&find_bar.replace_with, measurer)
                    {
                        if !res.text_changes.is_empty() {
                            tab.dirty = true;
                            tab.needs_highlight = true;
                            tab.last_edit_at = Some(Instant::now());
                            tab.lsp_dirty_sync = true;
                            tab.last_lsp_edit_at = Some(Instant::now());
                            tab.pending_text_changes
                                .extend(res.text_changes.iter().cloned());
                            tab.pending_lsp_changes
                                .extend(res.text_changes.iter().cloned());
                        }
                        find_bar.last_state = tab.editor.search_state().ok();
                        tab.render_model = None;
                    }
                });
            }
        });
    jumped
}

fn show_completion_popup(
    ctx: &egui::Context,
    anchor: Pos2,
    completion: &mut CompletionPopupState,
    visible: &[usize],
) -> Option<LspCompletionItem> {
    let mut accepted = None;
    egui::Area::new(Id::unique("yare_lsp_completion_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::bg_elevated())
                .stroke(Stroke::new(1.0, theme::border_strong()))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.set_width(340.0);
                    egui::ScrollArea::vertical()
                        .id_salt("yare_lsp_completion_list")
                        .max_height(210.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            for (vis_idx, &item_idx) in visible.iter().take(40).enumerate() {
                                let item = &completion.items[item_idx];
                                let is_sel = vis_idx == completion.selected;
                                let (row_rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(330.0, 22.0),
                                    Sense::click(),
                                );
                                if is_sel {
                                    ui.painter().rect_filled(row_rect, 2.0, theme::bg_list_active());
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(row_rect, 2.0, theme::bg_hover());
                                }

                                let badge_color = completion_kind_color(item.kind.unwrap_or(0));
                                let painter = ui.painter_at(row_rect);
                                let cy = row_rect.center().y;
                                painter.text(
                                    Pos2::new(row_rect.min.x + 18.0, cy),
                                    Align2::CENTER_CENTER,
                                    item.kind_badge(),
                                    FontId::monospace(9.5),
                                    badge_color,
                                );
                                painter.text(
                                    Pos2::new(row_rect.min.x + 38.0, cy),
                                    Align2::LEFT_CENTER,
                                    &item.label,
                                    FontId::monospace(12.0),
                                    if is_sel {
                                        theme::text_bright()
                                    } else {
                                        theme::text_primary()
                                    },
                                );
                                if let Some(detail) = &item.detail {
                                    let short: String = detail.chars().take(26).collect();
                                    painter.text(
                                        Pos2::new(row_rect.max.x - 6.0, cy),
                                        Align2::RIGHT_CENTER,
                                        &short,
                                        FontId::proportional(10.5),
                                        theme::text_muted(),
                                    );
                                }

                                if resp.clicked() {
                                    accepted = Some(item.clone());
                                } else if resp.hovered() {
                                    completion.selected = vis_idx;
                                }
                            }
                        });

                    // Documentation footer for the selected completion item
                    if let Some(&sel_idx) = visible.get(completion.selected) {
                        let sel_item = &completion.items[sel_idx];
                        let doc_line = sel_item
                            .detail
                            .as_deref()
                            .or(sel_item.documentation.as_deref());
                        if let Some(doc) = doc_line {
                            ui.separator();
                            let preview: String = doc.chars().take(180).collect();
                            ui.label(
                                RichText::new(preview)
                                    .size(11.0)
                                    .color(theme::text_secondary()),
                            );
                        }
                    }
                });
        });
    accepted
}

fn show_hover_popup(
    ctx: &egui::Context,
    anchor: Pos2,
    above: bool,
    hover: &mut HoverPopupState,
) {
    let mut area = egui::Area::new(Id::unique("yare_lsp_hover_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor);
    if above {
        area = area.pivot(Align2::LEFT_BOTTOM);
    }
    let area_resp = area.show(ctx, |ui| {
        egui::Frame::new()
            .fill(theme::bg_elevated())
            .stroke(Stroke::new(1.0, theme::border_strong()))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_max_width(500.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Symbol / Diagnostics")
                            .size(10.5)
                            .color(theme::text_muted()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×").size(12.0).color(theme::text_secondary()),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            hover.open = false;
                            hover.popup_rect = None;
                        }
                    });
                });

                for (sev, msg) in &hover.diagnostics {
                    let color = match sev {
                        LspSeverity::Error => theme::accent_red(),
                        LspSeverity::Warning => theme::accent_amber(),
                        LspSeverity::Information => theme::accent_blue(),
                        LspSeverity::Hint => theme::text_secondary(),
                    };
                    ui.label(RichText::new(msg).size(12.0).color(color));
                }
                if !hover.diagnostics.is_empty() && !hover.contents.is_empty() {
                    ui.separator();
                }
                if !hover.contents.is_empty() {
                    egui::ScrollArea::vertical()
                        .id_salt("yare_lsp_hover_scroll")
                        .max_height(260.0)
                        .show(ui, |ui| {
                            crate::ui::extension_detail::render_markdown(ui, &hover.contents);
                        });
                }
            });
    });
    if hover.open {
        let r = area_resp.response.rect;
        hover.popup_rect = Some([r.min.x, r.min.y, r.max.x, r.max.y]);
    }
}

/// Maps a screen pointer position to `(logical_line, utf16_col)` using SweetEditor's visible
/// `EditorRenderModel` runs (handles word wrap, folds, tabs, and CJK widths without mutating caret).
pub fn hit_test_render_model(
    model: &EditorRenderModel,
    origin: Pos2,
    pointer: Pos2,
    line_height: f32,
    ascent: f32,
    ctx: &egui::Context,
    font_size: f32,
) -> Option<(usize, usize)> {
    let local_x = pointer.x - origin.x;
    let local_y = pointer.y - origin.y;
    if local_x < model.split_x {
        return None;
    }

    let font_id = egui::FontId::monospace(font_size);
    let mut target_idx = None;
    for (idx, vline) in model.lines.iter().enumerate() {
        if vline.kind != VisualLineKind::Content || vline.logical_line < 0 {
            continue;
        }
        let baseline_y = vline
            .runs
            .first()
            .map(|r| r.y)
            .unwrap_or(vline.line_number_position.y);
        let top = baseline_y - ascent;
        if local_y >= top && local_y < top + line_height {
            target_idx = Some(idx);
            break;
        }
    }
    let idx = target_idx?;
    let vline = &model.lines[idx];
    let logical_line = vline.logical_line as usize;

    // Sum UTF-16 lengths of prior wrapped segments of the same logical line
    let mut col_u16 = 0usize;
    for prev in &model.lines[..idx] {
        if prev.kind == VisualLineKind::Content && prev.logical_line == vline.logical_line {
            for r in &prev.runs {
                if is_document_run(r.run_type) {
                    col_u16 += r.text.encode_utf16().count();
                }
            }
        }
    }

    for run in &vline.runs {
        if !is_document_run(run.run_type) {
            continue;
        }
        let run_u16_len = run.text.encode_utf16().count();
        if local_x >= run.x && local_x <= run.x + run.width.max(1.0) {
            let rel_x = (local_x - run.x).max(0.0);
            if run.text.is_empty() {
                return Some((logical_line, col_u16));
            }
            let mut acc_x = 0.0f32;
            let mut acc_u16 = 0usize;
            for ch in run.text.chars() {
                let cw = if run.run_type == VisualRunType::Tab {
                    run.width
                } else {
                    measure_exact_text_width(ctx, &ch.to_string(), font_id.clone()).max(1.0)
                };
                if rel_x < acc_x + cw {
                    return Some((logical_line, col_u16 + acc_u16));
                }
                acc_x += cw;
                acc_u16 += ch.len_utf16();
            }
            return Some((logical_line, col_u16 + run_u16_len.saturating_sub(1)));
        }
        col_u16 += run_u16_len;
    }

    None
}

fn is_document_run(rt: VisualRunType) -> bool {
    matches!(
        rt,
        VisualRunType::Text
            | VisualRunType::Whitespace
            | VisualRunType::Tab
            | VisualRunType::Link
    )
}

fn has_hover_target_at(tab: &EditorTab, line: usize, col: usize) -> bool {
    if tab.diagnostics.iter().any(|d| {
        d.range.start.line as usize <= line && line <= d.range.end.line as usize
    }) {
        return true;
    }
    let Some(doc) = tab.editor.document() else {
        return false;
    };
    let text = doc.text_utf8();
    let Some(raw_line) = text.split('\n').nth(line) else {
        return false;
    };
    let clean = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    let byte_idx = utf16_col_to_byte_idx(clean, col);
    clean[byte_idx..]
        .chars()
        .next()
        .is_some_and(|ch| !ch.is_whitespace())
}

fn completion_kind_color(kind: u32) -> Color32 {
    match kind {
        2..=4 => Color32::from_rgb(0xDC, 0xDC, 0xAA), // fn/method
        5 | 6 | 10 => Color32::from_rgb(0x9C, 0xDC, 0xFE), // field/var/prop
        7 | 8 | 22 | 25 => Color32::from_rgb(0x4E, 0xC9, 0xB0), // class/struct/type
        14 => Color32::from_rgb(0x56, 0x9C, 0xD6),         // keyword
        15 => Color32::from_rgb(0xC5, 0x86, 0xC0),         // snippet
        _ => theme::text_secondary(),
    }
}

pub use yare_workbench::state::{extract_identifier_prefix, utf16_col_to_byte_idx};

fn filter_completion_indices(items: &[LspCompletionItem], prefix: &str) -> Vec<usize> {
    if prefix.is_empty() {
        return (0..items.len()).collect();
    }
    let lower = prefix.to_ascii_lowercase();
    let mut prefix_matches = Vec::new();
    let mut contains_matches = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let candidate = item.filter_text.to_ascii_lowercase();
        if candidate.starts_with(&lower) {
            prefix_matches.push(idx);
        } else if candidate.contains(&lower) {
            contains_matches.push(idx);
        }
    }
    prefix_matches.extend(contains_matches);
    prefix_matches
}

fn apply_action_result(
    ctx: &egui::Context,
    tab: &mut EditorTab,
    res: &EditorActionResult,
    needs_rebuild: &mut bool,
) {
    if res.needs_redraw
        || res.cursor_changed
        || res.selection_changed
        || res.scroll_changed
        || res.decoration_changed
    {
        *needs_rebuild = true;
    }
    if res.cursor_changed || !res.text_changes.is_empty() {
        tab.cursor_blink_epoch = Instant::now();
    }
    if !res.text_changes.is_empty() {
        tab.dirty = true;
        tab.needs_highlight = true;
        tab.last_edit_at = Some(Instant::now());
        tab.lsp_dirty_sync = true;
        tab.last_lsp_edit_at = Some(Instant::now());
        tab.pending_text_changes.extend(res.text_changes.iter().cloned());
        tab.pending_lsp_changes.extend(res.text_changes.iter().cloned());
    }
    if res.animation_flags != 0 {
        let delay = res.next_animation_delay_ms.max(16) as u64;
        ctx.request_repaint_after(Duration::from_millis(delay));
    }
}

fn map_modifiers(mods: Modifiers) -> u8 {
    let mut out = MODIFIER_NONE;
    if mods.shift {
        out |= MODIFIER_SHIFT;
    }
    if mods.ctrl {
        out |= MODIFIER_CTRL;
    }
    if mods.alt {
        out |= MODIFIER_ALT;
    }
    if mods.mac_cmd {
        out |= MODIFIER_META;
    }
    out
}

fn map_special_key(key: Key) -> Option<KeyCode> {
    match key {
        Key::Backspace => Some(KeyCode::Backspace),
        Key::Tab => Some(KeyCode::Tab),
        Key::Enter => Some(KeyCode::Enter),
        Key::Escape => Some(KeyCode::Escape),
        Key::PageUp => Some(KeyCode::PageUp),
        Key::PageDown => Some(KeyCode::PageDown),
        Key::End => Some(KeyCode::End),
        Key::Home => Some(KeyCode::Home),
        Key::ArrowLeft => Some(KeyCode::Left),
        Key::ArrowUp => Some(KeyCode::Up),
        Key::ArrowRight => Some(KeyCode::Right),
        Key::ArrowDown => Some(KeyCode::Down),
        Key::Delete => Some(KeyCode::Delete),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweeteditor::{Document, Editor, EditorOptions};

    fn make_test_tab(ctx: &egui::Context, initial_text: &str) -> EditorTab {
        let mut measurer = EguiTextMeasurer::new(ctx, 14.0);
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);
        let doc = Document::from_utf8(initial_text);
        editor.set_document(doc, &mut measurer).unwrap();
        EditorTab {
            source: crate::state::TabSource::Local(std::path::PathBuf::from("/srv/test.rs")),
            path: "/srv/test.rs".to_string(),
            title: "test.rs".to_string(),
            language_id: None,
            language_name: "Plain Text".to_string(),
            active_grammar_id: None,
            active_grammar_engine: None,
            active_grammar_label: String::new(),
            grammar_candidates: Vec::new(),
            grammar_conflict_unresolved: false,
            sweetline_session: None,
            sweetline_viewport_dirty: false,
            sweetline_last_viewport: None,
            pending_text_changes: Vec::new(),
            pending_lsp_changes: Vec::new(),
            lsp_force_full_sync: false,
            editor,
            render_model: None,
            dirty: false,
            saving: false,
            needs_highlight: false,
            last_edit_at: None,
            last_viewport: (0, 0),
            ime_preedit: String::new(),
            cursor_blink_epoch: Instant::now(),
            ensure_cursor_comfort: false,
            lsp_uri: None,
            lsp_version: 1,
            lsp_opened: false,
            lsp_dirty_sync: false,
            lsp_folding_active: false,
            lsp_diagnostic_result_id: None,
            last_lsp_edit_at: None,
            last_highlight_cursor: None,
            highlight_pending_since: None,
            diagnostics: Vec::new(),
            code_lenses: Vec::new(),
            lsp_semantic_result_id: None,
            lsp_semantic_raw_data: Vec::new(),
            lsp_inlay_hints: Vec::new(),
            lsp_document_colors: Vec::new(),
            lsp_viewport_enhancements_range: None,
            selection_range_chain: Vec::new(),
            selection_range_idx: 0,
            mouse_primary_down: false,
        }
    }

    #[test]
    fn editor_view_retains_focus_and_accepts_text_and_ime_across_frames() {
        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_real_editor_canvas");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 420.0));
        let mut tab = make_test_tab(&ctx, "");
        let mut find_bar = FindBarState::default();
        let mut completion = CompletionPopupState::default();
        let mut hover = HoverPopupState::default();

        let run_frame = |tab: &mut EditorTab,
                         find_bar: &mut FindBarState,
                         completion: &mut CompletionPopupState,
                         hover: &mut HoverPopupState,
                         raw_input: egui::RawInput,
                         request_focus: bool|
         -> (bool, bool) {
            let mut out = ctx.run_ui(raw_input, |ui| {
                egui::Panel::top("test_tab_strip").show(ui, |ui| {
                    let _ = ui.button("test.rs");
                });
                egui::CentralPanel::default().show(ui, |ui| {
                    show_editor_view(
                        ui,
                        tab,
                        find_bar,
                        completion,
                        hover,
                        &[],
                        14.0,
                        false,
                        None,
                        focus_id,
                        request_focus,
                    );
                });
            });
            let ime_enabled = out.platform_output.ime.is_some();
            out.textures_delta.clear();
            let focused = ctx.memory(|m| m.has_focus(focus_id));
            (focused, ime_enabled)
        };

        // Frame 1: initial layout
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            false,
        );
        assert!(!focused);

        // Frame 2: pointer down inside editor canvas -> immediately gains focus & enables IME
        let (focused, ime_enabled) = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(150.0, 150.0)),
                    Event::PointerButton {
                        pos: Pos2::new(150.0, 150.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "editor should focus on pointer down");
        assert!(ime_enabled, "editor should expose IMEOutput while focused");

        // Frame 3: pointer release -> focus MUST persist (not cleared by dead-man's-switch)
        let (focused, ime_enabled) = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(150.0, 150.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "editor must retain focus on pointer release");
        assert!(ime_enabled);

        // Frame 4: idle repaint frame -> focus MUST persist
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            false,
        );
        assert!(focused, "editor must retain focus across idle repaints");

        // Frame 5: type ASCII + Enter + Tab + Chinese IME commit
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::Text("hello_yare".to_string()),
                    Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::Tab,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Ime(ImeEvent::Commit("你好".to_string())),
                ],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "editor must keep focus during typing and Tab");
        assert!(tab.dirty, "editor tab should be marked dirty after typing");
        let content = tab.editor.document().unwrap().text_utf8();
        assert!(
            content.contains("hello_yare") && content.contains('\n') && content.contains("你好"),
            "unexpected SweetEditor content: {content:?}"
        );

        // Frame 6: Escape and Arrow keys must NOT release focus
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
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
                        key: Key::ArrowLeft,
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
        assert!(focused, "Escape/Arrows must keep editor focused");

        // Frame 7: clicking outside (top strip) without request_focus surrenders focus
        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(20.0, 10.0)),
                    Event::PointerButton {
                        pos: Pos2::new(20.0, 10.0),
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
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(20.0, 10.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            false,
        );
        assert!(!focused, "clicking outside should surrender editor focus");

        // Frame 8: clicking top tab bar with request_focus=true must NOT immediately surrender focus
        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(20.0, 10.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            false,
        );
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(20.0, 10.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            true,
        );
        assert!(
            focused,
            "programmatic focus on tab switch must survive same-frame click outside"
        );
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            false,
        );
        assert!(focused, "programmatic focus must persist into next frame");
    }

    #[test]
    fn editor_view_scrolls_smoothly_on_line_unit_mouse_wheel() {
        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_wheel_editor_canvas");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 300.0));
        let long_doc: String = (0..150)
            .map(|i| format!("line {i:03}: let value_{i} = {i} * 2;\n"))
            .collect();
        let mut tab = make_test_tab(&ctx, &long_doc);
        let mut find_bar = FindBarState::default();
        let mut completion = CompletionPopupState::default();
        let mut hover = HoverPopupState::default();

        let run_frame = |tab: &mut EditorTab,
                         find_bar: &mut FindBarState,
                         completion: &mut CompletionPopupState,
                         hover: &mut HoverPopupState,
                         raw_input: egui::RawInput|
         -> i32 {
            let mut out = ctx.run_ui(raw_input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show_editor_view(
                        ui,
                        tab,
                        find_bar,
                        completion,
                        hover,
                        &[],
                        14.0,
                        false,
                        None,
                        focus_id,
                        false,
                    );
                });
            });
            out.textures_delta.clear();
            tab.render_model
                .as_ref()
                .and_then(|m| m.lines.first())
                .map(|l| l.logical_line)
                .unwrap_or(0)
        };

        // Frame 1: initial layout at top
        let first_line = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerMoved(Pos2::new(200.0, 150.0))],
                ..Default::default()
            },
        );
        assert_eq!(first_line, 0);

        // Frame 2: standard mouse wheel notch down (MouseWheelUnit::Line, delta.y = -3.0)
        let scrolled_line = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(200.0, 150.0)),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, -3.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        assert!(
            scrolled_line >= 3,
            "mouse wheel down (Line -3.0) should scroll down several lines, got first visible line {scrolled_line}"
        );

        // Frame 3: mouse wheel back up returns to line 0
        let back_top = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(200.0, 150.0)),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, 10.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        assert_eq!(back_top, 0, "scrolling back up should reach top of file");
    }

    #[test]
    fn completion_popup_intercepts_arrows_and_enter_and_diagnostics_render() {
        use sweeteditor::{DiagnosticSeverity, DiagnosticSpan};

        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_lsp_completion_canvas");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 360.0));
        let mut tab = make_test_tab(&ctx, "fn main() {\n    pr\n}\n");
        let _ = tab
            .editor
            .set_range_effect_styles(&theme::editor_range_effect_styles());
        let _ = tab.editor.set_batch_line_diagnostics(&[(
            1,
            vec![DiagnosticSpan {
                column: 4,
                length: 2,
                severity: DiagnosticSeverity::Error,
            }],
        )]);
        let mut find_bar = FindBarState::default();
        let mut hover = HoverPopupState::default();
        let mut completion = CompletionPopupState {
            open: true,
            tab_path: tab.path.clone(),
            anchor_line: 1,
            anchor_col: 6,
            items: vec![
                LspCompletionItem {
                    label: "print!".to_string(),
                    kind: Some(3),
                    detail: Some("macro print!".to_string()),
                    documentation: None,
                    insert_text: "print!()".to_string(),
                    filter_text: "print!".to_string(),
                    sort_text: "0".to_string(),
                    text_edit: None,
                    additional_text_edits: Vec::new(),
                    is_snippet: false,
                    raw_snippet: None,
                    raw_item: None,
                },
                LspCompletionItem {
                    label: "println!".to_string(),
                    kind: Some(3),
                    detail: Some("macro println!".to_string()),
                    documentation: None,
                    insert_text: "println!()".to_string(),
                    filter_text: "println!".to_string(),
                    sort_text: "1".to_string(),
                    text_edit: None,
                    additional_text_edits: Vec::new(),
                    is_snippet: false,
                    raw_snippet: None,
                    raw_item: None,
                },
            ],
            selected: 0,
            request_seq: 1,
            auto_trigger_at: None,
        };

        // Frame 1: focus editor & place caret at line 1 col 6
        let mut measurer = EguiTextMeasurer::new(&ctx, 14.0);
        let _ = tab.editor.goto_position(1, 6, &mut measurer);
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show_editor_view(
                        ui,
                        &mut tab,
                        &mut find_bar,
                        &mut completion,
                        &mut hover,
                        &[".".to_string()],
                        14.0,
                        false,
                        None,
                        focus_id,
                        true,
                    );
                });
            },
        );
        out1.textures_delta.clear();
        assert!(
            !tab.render_model.as_ref().unwrap().range_effects.is_empty(),
            "SweetEditor should emit diagnostic range_effect underline"
        );

        // Frame 2: ArrowDown moves selection to `println!`, Enter accepts it without newline
        let mut accepted = None;
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::Key {
                        key: Key::ArrowDown,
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
                ],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let ev = show_editor_view(
                        ui,
                        &mut tab,
                        &mut find_bar,
                        &mut completion,
                        &mut hover,
                        &[".".to_string()],
                        14.0,
                        false,
                        None,
                        focus_id,
                        false,
                    );
                    accepted = ev.accept_completion;
                });
            },
        );
        out2.textures_delta.clear();
        assert_eq!(
            accepted.as_ref().map(|i| i.label.as_str()),
            Some("println!"),
            "ArrowDown + Enter should accept the second completion item"
        );
        assert!(!completion.open, "popup should close after acceptance");
    }

    #[test]
    fn editor_view_keeps_bottom_cursor_clear_of_horizontal_scrollbar_when_typing() {
        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_cursor_comfort_canvas");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 340.0));
        let mut long_doc = String::new();
        for i in 0..160 {
            if i == 10 {
                // Force genuine horizontal overflow so horizontal scrollbar is visible
                long_doc.push_str(
                    "    run: cargo build --release --workspace --all-targets --locked --verbose --extra-long-ci-line-flag-for-horizontal-scroll\n",
                );
            } else {
                long_doc.push_str(&format!("line_{i:03}: needs: [linux-check, windows-pkg]\n"));
            }
        }
        let mut tab = make_test_tab(&ctx, &long_doc);
        let mut find_bar = FindBarState::default();
        let mut completion = CompletionPopupState::default();
        let mut hover = HoverPopupState::default();

        let run_frame = |tab: &mut EditorTab,
                         find_bar: &mut FindBarState,
                         completion: &mut CompletionPopupState,
                         hover: &mut HoverPopupState,
                         events: Vec<Event>,
                         request_focus: bool| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        show_editor_view(
                            ui,
                            tab,
                            find_bar,
                            completion,
                            hover,
                            &[],
                            14.0,
                            false,
                            None,
                            focus_id,
                            request_focus,
                        );
                    });
                },
            );
            out.textures_delta.clear();
        };

        // Frame 1: initialize viewport & focus
        run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![],
            true,
        );

        // Jump to near the end of the file (line 158) and press Enter + type text
        {
            let mut measurer = EguiTextMeasurer::new(&ctx, 14.0);
            let _ = tab.editor.goto_position(158, 10, &mut measurer);
        }
        run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![
                Event::Key {
                    key: Key::ArrowDown,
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
                Event::Text("needs: [linux, windows]".to_string()),
            ],
            false,
        );

        let scroll = tab.editor.scroll_metrics().unwrap();
        let (_cx, cy, ch) = tab.editor.cursor_rect();
        assert!(scroll.can_scroll_x, "expected horizontal scrollbar active");
        let bottom_gap = scroll.viewport_size.height - (cy + ch);
        assert!(
            bottom_gap >= ch * 2.5,
            "typing at bottom of file must keep cursor well above horizontal scrollbar; bottom_gap={bottom_gap:.1}px, line_h={ch:.1}px, vp_h={:.1}px",
            scroll.viewport_size.height
        );
    }

    #[test]
    fn editor_view_supports_code_folding_regions_and_keyboard_shortcuts() {
        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_code_folding_canvas");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 340.0));
        let src = "fn outer() {\n    if cond {\n        work();\n    }\n}\n";
        let mut tab = make_test_tab(&ctx, src);
        let structure = yare_syntax::analyze_structure(src, 4);
        tab.editor
            .set_fold_regions(&structure.fold_regions)
            .unwrap();
        tab.editor
            .set_indent_guides(&structure.indent_guides)
            .unwrap();
        let mut find_bar = FindBarState::default();
        let mut completion = CompletionPopupState::default();
        let mut hover = HoverPopupState::default();

        let run_frame = |tab: &mut EditorTab,
                         find_bar: &mut FindBarState,
                         completion: &mut CompletionPopupState,
                         hover: &mut HoverPopupState,
                         events: Vec<Event>,
                         request_focus: bool| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        show_editor_view(
                            ui,
                            tab,
                            find_bar,
                            completion,
                            hover,
                            &[],
                            14.0,
                            false,
                            None,
                            focus_id,
                            request_focus,
                        );
                    });
                },
            );
            out.textures_delta.clear();
        };

        // Focus editor at line 0 -> fold markers & indent guides should be emitted
        run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![],
            true,
        );
        let model = tab.render_model.as_ref().unwrap();
        assert!(
            !model.fold_markers.is_empty(),
            "expected fold markers for brace blocks"
        );
        assert!(
            !model.guide_segments.is_empty(),
            "expected indent guide segments for nested blocks"
        );
        assert!(tab.editor.is_line_visible(2));

        // Ctrl+Shift+[ folds region at cursor (line 0) -> inner line 2 hidden!
        run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![Event::Key {
                key: Key::OpenBracket,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers {
                    ctrl: true,
                    shift: true,
                    ..Modifiers::NONE
                },
            }],
            false,
        );
        assert!(
            !tab.editor.is_line_visible(2),
            "Ctrl+Shift+[ should collapse region at line 0 and hide inner lines"
        );

        // Ctrl+Shift+] unfolds region -> inner line 2 visible again!
        run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![Event::Key {
                key: Key::CloseBracket,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers {
                    ctrl: true,
                    shift: true,
                    ..Modifiers::NONE
                },
            }],
            false,
        );
        assert!(
            tab.editor.is_line_visible(2),
            "Ctrl+Shift+] should unfold region and restore inner lines"
        );
    }

    #[test]
    fn folded_json_block_hides_inner_line_without_projecting_it_after_ellipsis() {
        let ctx = egui::Context::default();
        let src = "{\n  \"category\": \"rust-analyzer\"\n}\n";
        let mut tab = make_test_tab(&ctx, src);
        let structure = yare_syntax::analyze_structure(src, 2);
        assert_eq!(structure.fold_regions.len(), 1);
        assert_eq!(structure.fold_regions[0].start_line, 0);
        assert_eq!(structure.fold_regions[0].end_line, 1);

        let mut measurer = EguiTextMeasurer::new(&ctx, 14.0);
        tab.editor.set_viewport(640, 340, &mut measurer).unwrap();
        tab.editor
            .set_fold_regions(&structure.fold_regions)
            .unwrap();
        tab.editor.fold_at(0).unwrap();

        assert!(tab.editor.is_line_visible(0));
        assert!(!tab.editor.is_line_visible(1));
        assert!(tab.editor.is_line_visible(2));

        let model = tab.editor.build_render_model(&mut measurer).unwrap();
        let line0 = model
            .lines
            .iter()
            .find(|l| l.logical_line == 0)
            .expect("folded header line 0 should render");
        let line2 = model
            .lines
            .iter()
            .find(|l| l.logical_line == 2)
            .expect("closing brace line 2 should render");

        // Line 0 should contain `{` and the `…` placeholder, and NEVER project line 1's body text
        assert!(line0.runs.iter().any(|r| r.text.contains('{')));
        assert!(
            line0
                .runs
                .iter()
                .any(|r| r.run_type == VisualRunType::FoldPlaceholder)
        );
        let line0_text: String = line0
            .runs
            .iter()
            .filter(|r| r.run_type != VisualRunType::FoldPlaceholder)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(
            line0_text.trim(),
            "{",
            "collapsed line 0 must NOT leak folded body text after `...`; got runs={:?}",
            line0.runs
        );

        // Line 2 remains visible below as `}`
        let line2_text: String = line2.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(line2_text.trim(), "}");
    }

    #[test]
    fn typing_identifier_auto_triggers_completion_and_mouse_dwell_triggers_hover() {
        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_auto_comp_and_hover");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut tab = make_test_tab(&ctx, "fn main() {\n    let editor = 1;\n    \n}\n");
        let mut find_bar = FindBarState::default();
        let mut completion = CompletionPopupState::default();
        let mut hover = HoverPopupState::default();

        // Place caret on line 2 col 4 (`    `) and focus editor
        let mut measurer = EguiTextMeasurer::new(&ctx, 14.0);
        let _ = tab.editor.goto_position(2, 4, &mut measurer);
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show_editor_view(
                        ui,
                        &mut tab,
                        &mut find_bar,
                        &mut completion,
                        &mut hover,
                        &[".".to_string(), ":".to_string()],
                        14.0,
                        false,
                        None,
                        focus_id,
                        true,
                    );
                });
            },
        );
        out1.textures_delta.clear();

        // 1. Type `e` then `d` -> must arm `auto_trigger_at` (NOT require `.`!)
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    egui::Event::Text("e".to_string()),
                    egui::Event::Text("d".to_string()),
                ],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show_editor_view(
                        ui,
                        &mut tab,
                        &mut find_bar,
                        &mut completion,
                        &mut hover,
                        &[".".to_string(), ":".to_string()],
                        14.0,
                        false,
                        None,
                        focus_id,
                        false,
                    );
                });
            },
        );
        out2.textures_delta.clear();
        assert!(
            completion.auto_trigger_at.is_some(),
            "typing identifier `ed` must schedule auto-completion"
        );

        // Simulate 100ms debounce elapsed -> next frame emits silent completion request at (2, 6)
        completion.auto_trigger_at = Some(Instant::now() - Duration::from_millis(120));
        let mut emitted_comp = None;
        let mut out3 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let ev = show_editor_view(
                        ui,
                        &mut tab,
                        &mut find_bar,
                        &mut completion,
                        &mut hover,
                        &[".".to_string(), ":".to_string()],
                        14.0,
                        false,
                        None,
                        focus_id,
                        false,
                    );
                    emitted_comp = ev.request_completion;
                });
            },
        );
        out3.textures_delta.clear();
        assert_eq!(emitted_comp, Some((2, 6, None, false)));

        // 2. Hit-test `editor` on line 1 (`    let editor = 1;`) and verify mouse-dwell hover!
        let (ex, ey, eh) = tab.editor.position_rect(1, 10);
        // Editor canvas starts below breadcrumb bar (~26px); find exact hit pos on line 1 run
        let model = tab.render_model.as_ref().expect("render model built");
        let line1 = model
            .lines
            .iter()
            .find(|l| l.logical_line == 1)
            .expect("line 1 visible");
        let metrics = EguiTextMeasurer::new(&ctx, 14.0).font_metrics();
        let hit = hit_test_render_model(
            model,
            Pos2::ZERO,
            Pos2::new(ex + 2.0, ey + eh * 0.5),
            metrics.line_height(),
            metrics.ascent,
            &ctx,
            14.0,
        );
        assert_eq!(
            hit.map(|(l, _)| l),
            Some(1),
            "hit_test_render_model must locate line 1 (`editor`), runs={:?}",
            line1.runs
        );
        let (_, hit_col) = hit.unwrap();
        assert!(
            (8..=14).contains(&hit_col),
            "expected column inside `editor` (8..=14), got {hit_col}"
        );
        // Gutter x=2.0 must return None
        assert!(
            hit_test_render_model(
                model,
                Pos2::ZERO,
                Pos2::new(2.0, ey + eh * 0.5),
                metrics.line_height(),
                metrics.ascent,
                &ctx,
                14.0,
            )
            .is_none()
        );
    }

    #[test]
    fn editor_view_mouse_selection_near_previous_selection_and_outside_release() {
        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_mouse_selection_desktop_ux");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 360.0));
        let mut tab = make_test_tab(
            &ctx,
            "... FirstArea ...\n............ SecondArea ...\n",
        );
        let mut find_bar = FindBarState::default();
        let mut completion = CompletionPopupState::default();
        let mut hover = HoverPopupState::default();

        let run_frame = |tab: &mut EditorTab,
                         find_bar: &mut FindBarState,
                         completion: &mut CompletionPopupState,
                         hover: &mut HoverPopupState,
                         events: Vec<Event>|
         -> Rect {
            let mut canvas_rect = Rect::NOTHING;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::top("test_top_strip").show(ui, |ui| {
                        let _ = ui.label("header");
                    });
                    egui::CentralPanel::default().show(ui, |ui| {
                        let res = show_editor_view(
                            ui,
                            tab,
                            find_bar,
                            completion,
                            hover,
                            &[],
                            14.0,
                            false,
                            None,
                            focus_id,
                            false,
                        );
                        canvas_rect = res.canvas_rect;
                    });
                },
            );
            out.textures_delta.clear();
            canvas_rect
        };

        // Initial layout frame
        let canvas = run_frame(&mut tab, &mut find_bar, &mut completion, &mut hover, vec![]);
        assert!(canvas.width() > 100.0 && canvas.height() > 100.0);

        let pos_for = |tab: &EditorTab, line: usize, col: usize| -> Pos2 {
            let (x, y, h) = tab.editor.position_rect(line, col);
            canvas.min + Vec2::new(x + 1.0, y + h * 0.5)
        };

        // 1. Select `FirstArea` on line 0
        let f_start = pos_for(&tab, 0, 4);
        let f_end = pos_for(&tab, 0, 13);
        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![
                Event::PointerMoved(f_start),
                Event::PointerButton {
                    pos: f_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerMoved(f_end),
                Event::PointerButton {
                    pos: f_end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert_eq!(tab.editor.selected_text(), "FirstArea");

        // 2. Immediately drag-select `SecondArea` right below `FirstArea` (inside old mobile handle hitbox)
        let s_start = pos_for(&tab, 1, 13);
        let s_end = pos_for(&tab, 1, 23);
        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![
                Event::PointerMoved(s_start),
                Event::PointerButton {
                    pos: s_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerMoved(s_end),
                Event::PointerButton {
                    pos: s_end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert_eq!(tab.editor.selected_text(), "SecondArea");

        // 3. Drag-select starting inside canvas, move outside canvas, release outside canvas,
        //    then hover back inside canvas WITHOUT holding button -> selection must NOT keep mutating.
        let outside = Pos2::new(canvas.min.x + 20.0, 2.0);
        assert!(!canvas.contains(outside));
        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![
                Event::PointerMoved(f_start),
                Event::PointerButton {
                    pos: f_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerMoved(f_end),
            ],
        );
        assert_eq!(tab.editor.selected_text(), "FirstArea");

        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![
                Event::PointerMoved(outside),
                Event::PointerButton {
                    pos: outside,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let sel_after_release = tab.editor.selection_range();

        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            &mut completion,
            &mut hover,
            vec![Event::PointerMoved(s_end)],
        );
        assert_eq!(
            tab.editor.selection_range(),
            sel_after_release,
            "moving mouse back after releasing outside editor canvas must not continue drag-selecting"
        );
    }

    #[test]
    fn selection_run_splitting_produces_zero_glyph_vertex_shift_across_dpi_and_fg_override() {
        let sample = "#if defined(TARGET_AMD64) || defined(TARGET_ARM64)\n\
                      #include \"vxsort/do_vxsort.h\"\n\
                      #define USE_VXSORT\n\
                      #else\n";

        for &ppp in &[1.0_f32, 1.25_f32, 1.5_f32] {
            for &override_fg in &[0_i32, 0xFFFF_FFFF_u32 as i32] {
                let ctx = egui::Context::default();
                ctx.set_zoom_factor(ppp);
                let focus_id = Id::unique(format!("test_zero_shift_{ppp}_{override_fg}"));
                let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(680.0, 320.0));
                // Warm up context so `pixels_per_point()` reflects `ppp` before `make_test_tab`.
                let mut init_out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen_rect),
                        ..Default::default()
                    },
                    |_| {},
                );
                init_out.textures_delta.clear();
                assert!(
                    (ctx.pixels_per_point() - ppp).abs() < 1e-4,
                    "expected pixels_per_point={ppp}, got {}",
                    ctx.pixels_per_point()
                );
                let mut tab = make_test_tab(&ctx, sample);

                // Register realistic syntax styles matching `#include` + `"vxsort/do_vxsort.h"`
                tab.editor
                    .register_batch_text_styles(&[
                        (
                            1,
                            sweeteditor::TextStyle {
                                color: 0xFF56_9CD6_u32 as i32,
                                background_color: 0,
                                font_style: sweeteditor::FONT_STYLE_NORMAL,
                            },
                        ),
                        (
                            2,
                            sweeteditor::TextStyle {
                                color: 0xFFB5_CEA8_u32 as i32,
                                background_color: 0,
                                font_style: sweeteditor::FONT_STYLE_NORMAL,
                            },
                        ),
                    ])
                    .unwrap();
                tab.editor
                    .set_batch_line_spans(
                        sweeteditor::SpanLayer::Syntax,
                        &[(
                            1,
                            vec![
                                sweeteditor::StyleSpan {
                                    column: 0,
                                    length: 8,
                                    style_id: 1,
                                },
                                sweeteditor::StyleSpan {
                                    column: 9,
                                    length: 20,
                                    style_id: 2,
                                },
                            ],
                        )],
                    )
                    .unwrap();

                let mut styles = theme::editor_range_effect_styles();
                styles.selection.foreground_color = override_fg;
                tab.editor.set_range_effect_styles(&styles).unwrap();
                tab.render_model = None;

                let mut find_bar = FindBarState::default();
                let mut completion = CompletionPopupState::default();
                let mut hover = HoverPopupState::default();

                // Extract tessellated glyph vertices for every visible line from an editor frame.
                    let capture_line_glyph_vertices =
                    |tab: &mut EditorTab,
                     find_bar: &mut FindBarState,
                     completion: &mut CompletionPopupState,
                     hover: &mut HoverPopupState,
                     target_line: i32|
                     -> Vec<([f32; 2], [f32; 2])> {
                        let mut canvas_rect = Rect::NOTHING;
                        let mut out = ctx.run_ui(
                            egui::RawInput {
                                screen_rect: Some(screen_rect),
                                ..Default::default()
                            },
                            |ui| {
                                egui::CentralPanel::default().show(ui, |ui| {
                                    let res = show_editor_view(
                                        ui,
                                        tab,
                                        find_bar,
                                        completion,
                                        hover,
                                        &[],
                                        14.0,
                                        false,
                                        None,
                                        focus_id,
                                        false,
                                    );
                                    canvas_rect = res.canvas_rect;
                                });
                            },
                        );
                        out.textures_delta.clear();

                        let model = tab.render_model.as_ref().expect("render model");
                        let metrics = EguiTextMeasurer::new(&ctx, 14.0).font_metrics();
                        let line = model
                            .lines
                            .iter()
                            .find(|l| l.logical_line == target_line)
                            .expect("target line visible");
                        let line_top =
                            canvas_rect.min.y + line.line_number_position.y - metrics.ascent;
                        let line_bottom = line_top + metrics.line_height();
                        let text_left = canvas_rect.min.x + model.split_x;

                        let primitives = ctx.tessellate(out.shapes, ppp);
                        let mut verts = Vec::new();
                        for prim in primitives {
                            if let egui::epaint::Primitive::Mesh(mesh) = prim.primitive {
                                for v in &mesh.vertices {
                                    // Glyph quads carry non-zero font atlas UVs and lie inside the
                                    // target line's text band to the right of the gutter split.
                                    if (v.uv.x > 0.0 || v.uv.y > 0.0)
                                        && v.pos.x >= text_left
                                        && v.pos.y >= line_top - 2.0
                                        && v.pos.y <= line_bottom + 2.0
                                    {
                                        verts.push(([v.pos.x, v.pos.y], [v.uv.x, v.uv.y]));
                                    }
                                }
                            }
                        }
                        verts
                    };

                // Warm up viewport layout, then capture unselected glyph vertices on line 1.
                let _ = capture_line_glyph_vertices(
                    &mut tab,
                    &mut find_bar,
                    &mut completion,
                    &mut hover,
                    1,
                );
                let before = capture_line_glyph_vertices(
                    &mut tab,
                    &mut find_bar,
                    &mut completion,
                    &mut hover,
                    1,
                );
                assert!(
                    !before.is_empty(),
                    "expected rendered glyph vertices on line 1 (ppp={ppp})"
                );
                let before_runs = tab
                    .render_model
                    .as_ref()
                    .unwrap()
                    .lines
                    .iter()
                    .find(|l| l.logical_line == 1)
                    .unwrap()
                    .runs
                    .len();

                // Select `vxsort` inside `"vxsort/do_vxsort.h"` (cols 10..16), forcing SweetEditor
                // to split the string literal VisualRun into 3 adjacent sub-runs.
                let mut measurer = EguiTextMeasurer::new(&ctx, 14.0);
                tab.editor.set_selection(1, 10, 1, 16, &mut measurer).unwrap();
                assert_eq!(tab.editor.selected_text(), "vxsort");
                tab.render_model = None;

                let after = capture_line_glyph_vertices(
                    &mut tab,
                    &mut find_bar,
                    &mut completion,
                    &mut hover,
                    1,
                );
                let after_runs = tab
                    .render_model
                    .as_ref()
                    .unwrap()
                    .lines
                    .iter()
                    .find(|l| l.logical_line == 1)
                    .unwrap()
                    .runs
                    .len();
                assert!(
                    after_runs > before_runs,
                    "selection must split VisualRun to exercise the regression path: before={before_runs}, after={after_runs}"
                );
                assert_eq!(
                    before.len(),
                    after.len(),
                    "glyph vertex count must match before/after selection (ppp={ppp}, fg={override_fg:#x})"
                );

                for (idx, ((b_pos, b_uv), (a_pos, a_uv))) in
                    before.iter().zip(after.iter()).enumerate()
                {
                    assert!(
                        (b_pos[0] - a_pos[0]).abs() < 1e-4 && (b_pos[1] - a_pos[1]).abs() < 1e-4,
                        "glyph vertex {idx} shifted on selection (ppp={ppp}, fg={override_fg:#x}): before={b_pos:?}, after={a_pos:?}"
                    );
                    assert!(
                        (b_uv[0] - a_uv[0]).abs() < 1e-5 && (b_uv[1] - a_uv[1]).abs() < 1e-5,
                        "glyph vertex {idx} subpixel atlas UV changed on selection (ppp={ppp}, fg={override_fg:#x}): before={b_uv:?}, after={a_uv:?}"
                    );
                }
            }
        }
    }
}
