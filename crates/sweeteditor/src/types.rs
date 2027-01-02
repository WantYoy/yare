#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextPosition {
    pub line: i32,
    pub column: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextRange {
    pub start: TextPosition,
    pub end: TextPosition,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SizeF {
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    pub origin: PointF,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FontMetrics {
    /// Positive distance from baseline to top of font box.
    /// Converted to negative when handed to SweetEditor core (`ascent = -ascent_px`).
    pub ascent: f32,
    /// Positive distance from baseline to bottom of font box.
    pub descent: f32,
}

impl FontMetrics {
    pub fn line_height(self) -> f32 {
        self.ascent + self.descent
    }
}

pub const FONT_STYLE_NORMAL: i32 = 0;
pub const FONT_STYLE_BOLD: i32 = 1 << 0;
pub const FONT_STYLE_ITALIC: i32 = 1 << 1;
pub const FONT_STYLE_STRIKETHROUGH: i32 = 1 << 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStyle {
    /// 32-bit ARGB color (0xAARRGGBB). 0 = default text color.
    pub color: i32,
    /// 32-bit ARGB background color. 0 = transparent.
    pub background_color: i32,
    /// Bitmask of `FONT_STYLE_*`.
    pub font_style: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SpanLayer {
    Syntax = 0,
    Semantic = 1,
    Overlay = 2,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StyleSpan {
    /// 0-based UTF-16 code unit column offset within the line.
    pub column: u32,
    /// Length in UTF-16 code units.
    pub length: u32,
    pub style_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum WrapMode {
    None = 0,
    CharBreak = 1,
    WordBreak = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum CurrentLineRenderMode {
    Background = 0,
    Border = 1,
    None = 2,
}

impl CurrentLineRenderMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Background,
            1 => Self::Border,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum AutoIndentMode {
    None = 0,
    KeepIndent = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum FoldArrowMode {
    Auto = 0,
    Always = 1,
    Hidden = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum FoldState {
    None = 0,
    Expanded = 1,
    Collapsed = 2,
}

impl FoldState {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Expanded,
            2 => Self::Collapsed,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VisualLineKind {
    Content = 0,
    Phantom = 1,
    CodeLens = 2,
    Removed = 3,
}

impl VisualLineKind {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Phantom,
            2 => Self::CodeLens,
            3 => Self::Removed,
            _ => Self::Content,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VisualRunType {
    Text = 0,
    Whitespace = 1,
    Tab = 2,
    Newline = 3,
    InlayHint = 4,
    PhantomText = 5,
    FoldPlaceholder = 6,
    CodeLens = 7,
    Link = 8,
}

impl VisualRunType {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Whitespace,
            2 => Self::Tab,
            3 => Self::Newline,
            4 => Self::InlayHint,
            5 => Self::PhantomText,
            6 => Self::FoldPlaceholder,
            7 => Self::CodeLens,
            8 => Self::Link,
            _ => Self::Text,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum PointerCursorType {
    Default = 0,
    #[default]
    Text = 1,
    Hand = 2,
}

impl PointerCursorType {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Default,
            2 => Self::Hand,
            _ => Self::Text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum RangeEffectKind {
    Selection = 0,
    SearchMatch = 1,
    SearchCurrent = 2,
    DocumentHighlightText = 3,
    DocumentHighlightRead = 4,
    DocumentHighlightWrite = 5,
    LinkedEditingActive = 6,
    LinkedEditingInactive = 7,
    ImeComposition = 8,
    BracketMatch = 9,
    DiagnosticError = 10,
    DiagnosticWarning = 11,
    DiagnosticInfo = 12,
    DiagnosticHint = 13,
}

impl RangeEffectKind {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::SearchMatch,
            2 => Self::SearchCurrent,
            3 => Self::DocumentHighlightText,
            4 => Self::DocumentHighlightRead,
            5 => Self::DocumentHighlightWrite,
            6 => Self::LinkedEditingActive,
            7 => Self::LinkedEditingInactive,
            8 => Self::ImeComposition,
            9 => Self::BracketMatch,
            10 => Self::DiagnosticError,
            11 => Self::DiagnosticWarning,
            12 => Self::DiagnosticInfo,
            13 => Self::DiagnosticHint,
            _ => Self::Selection,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum RangeEffectUnderlineStyle {
    None = 0,
    Solid = 1,
    Dashed = 2,
    Wavy = 3,
}

impl RangeEffectUnderlineStyle {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Solid,
            2 => Self::Dashed,
            3 => Self::Wavy,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RangeEffectStyle {
    pub foreground_color: i32,
    pub background_color: i32,
    pub border_color: i32,
    pub underline_color: i32,
    pub underline_style: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditorRenderColors {
    pub text_foreground: i32,
    pub link_foreground: i32,
    pub active_link_foreground: i32,
    pub codelens_foreground: i32,
    pub active_codelens_foreground: i32,
    pub diff_added_line_background: i32,
    pub diff_removed_line_background: i32,
    pub diff_added_gutter_background: i32,
    pub diff_removed_gutter_background: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditorRangeEffectStyles {
    pub selection: RangeEffectStyle,
    pub search_match: RangeEffectStyle,
    pub search_current: RangeEffectStyle,
    pub document_highlight_text: RangeEffectStyle,
    pub document_highlight_read: RangeEffectStyle,
    pub document_highlight_write: RangeEffectStyle,
    pub linked_editing_active: RangeEffectStyle,
    pub linked_editing_inactive: RangeEffectStyle,
    pub ime_composition: RangeEffectStyle,
    pub bracket_match: RangeEffectStyle,
    pub diagnostic_error: RangeEffectStyle,
    pub diagnostic_warning: RangeEffectStyle,
    pub diagnostic_info: RangeEffectStyle,
    pub diagnostic_hint: RangeEffectStyle,
}

/// Selection handle hit-test bounds relative to the selection endpoint's line bottom anchor
/// `(x, y + line_height)`. Evaluated for touch input only; empty or inverted bounds
/// (`right <= left || bottom <= top`) disable hit-testing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HandleHitArea {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl HandleHitArea {
    /// Empty hit area that never matches any pointer coordinates.
    pub const DISABLED: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };
}

/// Touch selection handle hit-test configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandleConfig {
    pub start_hit_area: HandleHitArea,
    pub end_hit_area: HandleHitArea,
}

impl HandleConfig {
    /// Disables touch selection handle hit-testing (recommended for desktop hosts).
    pub const fn disabled() -> Self {
        Self {
            start_hit_area: HandleHitArea::DISABLED,
            end_hit_area: HandleHitArea::DISABLED,
        }
    }
}

impl Default for HandleConfig {
    fn default() -> Self {
        Self {
            start_hit_area: HandleHitArea {
                left: -32.1,
                top: -8.0,
                right: 8.0,
                bottom: 32.1,
            },
            end_hit_area: HandleHitArea {
                left: -8.0,
                top: -8.0,
                right: 32.1,
                bottom: 32.1,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ScrollbarMode {
    Always = 0,
    Transient = 1,
    Never = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ScrollbarTrackTapMode {
    Jump = 0,
    Disabled = 1,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarConfig {
    pub thickness: f32,
    pub min_thumb: f32,
    pub thumb_hit_padding: f32,
    pub mode: ScrollbarMode,
    pub thumb_draggable: bool,
    pub track_tap_mode: ScrollbarTrackTapMode,
    pub fade_delay_ms: u16,
    pub fade_duration_ms: u16,
}

impl Default for ScrollbarConfig {
    fn default() -> Self {
        Self {
            thickness: 10.0,
            min_thumb: 28.0,
            thumb_hit_padding: 2.0,
            mode: ScrollbarMode::Always,
            thumb_draggable: true,
            track_tap_mode: ScrollbarTrackTapMode::Jump,
            fade_delay_ms: 700,
            fade_duration_ms: 300,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorOptions {
    pub touch_slop: f32,
    pub double_tap_timeout: i64,
    pub long_press_ms: i64,
    pub fling_friction: f32,
    pub fling_min_velocity: f32,
    pub fling_max_velocity: f32,
    pub max_undo_stack_size: u64,
    pub key_chord_timeout_ms: i64,
    pub reveal_selection_end_on_select_all: bool,
}

impl Default for EditorOptions {
    fn default() -> Self {
        Self {
            touch_slop: 6.0,
            double_tap_timeout: 350,
            long_press_ms: 500,
            fling_friction: 3.5,
            fling_min_velocity: 50.0,
            fling_max_velocity: 8000.0,
            max_undo_stack_size: 512,
            key_chord_timeout_ms: 2000,
            reveal_selection_end_on_select_all: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum GestureEventType {
    Undefined = 0,
    TouchDown = 1,
    TouchPointerDown = 2,
    TouchMove = 3,
    TouchPointerUp = 4,
    TouchUp = 5,
    TouchCancel = 6,
    MouseDown = 7,
    MouseMove = 8,
    MouseUp = 9,
    MouseWheel = 10,
    MouseRightDown = 11,
    DirectScale = 12,
    DirectScroll = 13,
    DirectGestureBegin = 14,
    DirectGestureEnd = 15,
}

pub const MODIFIER_NONE: u8 = 0;
pub const MODIFIER_SHIFT: u8 = 1 << 0;
pub const MODIFIER_CTRL: u8 = 1 << 1;
pub const MODIFIER_ALT: u8 = 1 << 2;
pub const MODIFIER_META: u8 = 1 << 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum KeyCode {
    None = 0,
    Backspace = 8,
    Tab = 9,
    Enter = 13,
    Escape = 27,
    Space = 32,
    PageUp = 33,
    PageDown = 34,
    End = 35,
    Home = 36,
    Left = 37,
    Up = 38,
    Right = 39,
    Down = 40,
    Delete = 46,
    A = 65,
    C = 67,
    D = 68,
    K = 75,
    V = 86,
    X = 88,
    Y = 89,
    Z = 90,
}

#[derive(Debug, Clone)]
pub struct GestureEvent {
    pub event_type: GestureEventType,
    pub points: Vec<PointF>,
    pub modifiers: u8,
    pub wheel_delta_x: f32,
    pub wheel_delta_y: f32,
    pub direct_scale: f32,
}

impl GestureEvent {
    pub fn mouse(event_type: GestureEventType, x: f32, y: f32, modifiers: u8) -> Self {
        Self {
            event_type,
            points: vec![PointF { x, y }],
            modifiers,
            wheel_delta_x: 0.0,
            wheel_delta_y: 0.0,
            direct_scale: 1.0,
        }
    }

    pub fn touch(event_type: GestureEventType, x: f32, y: f32) -> Self {
        Self {
            event_type,
            points: vec![PointF { x, y }],
            modifiers: MODIFIER_NONE,
            wheel_delta_x: 0.0,
            wheel_delta_y: 0.0,
            direct_scale: 1.0,
        }
    }

    pub fn wheel(x: f32, y: f32, dx: f32, dy: f32, modifiers: u8) -> Self {
        Self {
            event_type: GestureEventType::MouseWheel,
            points: vec![PointF { x, y }],
            modifiers,
            wheel_delta_x: dx,
            wheel_delta_y: dy,
            direct_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum DiagnosticSeverity {
    Error = 0,
    Warning = 1,
    Info = 2,
    Hint = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagnosticSpan {
    pub column: u32,
    pub length: u32,
    pub severity: DiagnosticSeverity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub wrap_around: bool,
    pub max_matches: u32,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
            wrap_around: true,
            max_matches: 10_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SearchStatus {
    Inactive = 0,
    Searching = 1,
    Ready = 2,
    Stale = 3,
    Failed = 4,
}

impl SearchStatus {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Searching,
            2 => Self::Ready,
            3 => Self::Stale,
            4 => Self::Failed,
            _ => Self::Inactive,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SearchState {
    pub status: SearchStatus,
    pub pattern: String,
    pub options: SearchOptions,
    pub generation: u64,
    pub match_count: u32,
    pub current_index: i32,
    pub has_current_match: bool,
    pub current_range: TextRange,
    pub error_message: String,
}

#[derive(Debug, Clone)]
pub struct TextChange {
    pub range: TextRange,
    pub new_text: String,
}

pub const HIT_TARGET_CODELENS: i32 = 4;
pub const HIT_TARGET_LINK: i32 = 5;

#[derive(Debug, Clone, Copy, Default)]
pub struct HitTarget {
    pub target_type: i32,
    pub line: i32,
    pub column: i32,
    pub icon_id: i32,
    pub color_value: i32,
}

#[derive(Debug, Clone, Default)]
pub struct EditorActionResult {
    pub handled: bool,
    pub needs_redraw: bool,
    pub source: i32,
    pub text_change_kind: i32,
    pub cursor_changed: bool,
    pub selection_changed: bool,
    pub scroll_changed: bool,
    pub scale_changed: bool,
    pub pointer_cursor_changed: bool,
    pub composition_changed: bool,
    pub decoration_changed: bool,
    pub animation_flags: u32,
    pub next_animation_delay_ms: u32,
    pub interaction_flags: u32,
    pub text_changes: Vec<TextChange>,
    pub cursor_before: TextPosition,
    pub cursor_after: TextPosition,
    pub has_selection_before: bool,
    pub has_selection_after: bool,
    pub selection_before: TextRange,
    pub selection_after: TextRange,
    pub scroll_x_before: f32,
    pub scroll_y_before: f32,
    pub scroll_x_after: f32,
    pub scroll_y_after: f32,
    pub scale_before: f32,
    pub scale_after: f32,
    pub pointer_cursor_before: PointerCursorType,
    pub pointer_cursor_after: PointerCursorType,
    pub ime_host_action: i32,
    pub gesture_type: i32,
    pub gesture_event_type: i32,
    pub tap_point: PointF,
    pub hit_target: HitTarget,
    pub modifiers: i32,
    pub command: i32,
}

#[derive(Debug, Clone)]
pub struct VisualRun {
    pub run_type: VisualRunType,
    pub x: f32,
    /// Baseline Y coordinate.
    pub y: f32,
    pub text: String,
    pub style: TextStyle,
    pub icon_id: i32,
    pub color_value: i32,
    pub width: f32,
    pub padding: f32,
    pub margin: f32,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct VisualLine {
    pub logical_line: i32,
    pub wrap_index: i32,
    /// Baseline Y coordinate for line number text.
    pub line_number_position: PointF,
    pub runs: Vec<VisualRun>,
    pub kind: VisualLineKind,
    pub owns_gutter_semantics: bool,
    pub fold_state: FoldState,
    pub line_number: i32,
    pub line_background_color: i32,
    pub gutter_background_color: i32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CursorModel {
    pub text_position: TextPosition,
    /// Top-left screen position of the caret.
    pub position: PointF,
    pub height: f32,
    pub visible: bool,
    pub show_dragger: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SelectionHandleModel {
    pub position: PointF,
    pub height: f32,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct RangeEffectRenderItem {
    pub rect: RectF,
    pub kind: RangeEffectKind,
    pub style: RangeEffectStyle,
}

#[derive(Debug, Clone, Copy)]
pub struct GuideSegment {
    pub direction: i32,
    pub guide_type: i32,
    pub style: i32,
    pub start: PointF,
    pub end: PointF,
    pub arrow_end: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct GutterIconRenderItem {
    pub logical_line: i32,
    pub icon_id: i32,
    pub rect: RectF,
}

#[derive(Debug, Clone, Copy)]
pub struct FoldMarkerRenderItem {
    pub logical_line: i32,
    pub fold_state: FoldState,
    pub rect: RectF,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ScrollbarModel {
    pub visible: bool,
    pub alpha: f32,
    pub thumb_active: bool,
    pub track: RectF,
    pub thumb: RectF,
}

#[derive(Debug, Clone)]
pub struct EditorRenderModel {
    pub split_x: f32,
    pub split_line_visible: bool,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub viewport_size: SizeF,
    pub current_line: PointF,
    pub current_line_render_mode: CurrentLineRenderMode,
    pub lines: Vec<VisualLine>,
    pub cursor: CursorModel,
    pub range_effects: Vec<RangeEffectRenderItem>,
    pub selection_start_handle: SelectionHandleModel,
    pub selection_end_handle: SelectionHandleModel,
    pub guide_segments: Vec<GuideSegment>,
    pub max_gutter_icons: u32,
    pub gutter_icons: Vec<GutterIconRenderItem>,
    pub fold_markers: Vec<FoldMarkerRenderItem>,
    pub vertical_scrollbar: ScrollbarModel,
    pub horizontal_scrollbar: ScrollbarModel,
    pub gutter_sticky: bool,
    pub gutter_visible: bool,
    pub pointer_cursor_type: PointerCursorType,
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutMetrics {
    pub font_height: f32,
    pub font_ascent: f32,
    pub line_spacing_add: f32,
    pub line_spacing_mult: f32,
    pub line_number_margin: f32,
    pub line_number_width: f32,
    pub content_start_padding: f32,
    pub max_gutter_icons: u32,
    pub inlay_hint_padding: f32,
    pub inlay_hint_margin: f32,
    pub fold_arrow_mode: i32,
    pub has_fold_regions: bool,
    pub gutter_sticky: bool,
    pub gutter_visible: bool,
}

/// Sentinel column value encoded on the wire meaning "unset / use default folding display":
/// - On `start_column`: keep the entire `start_line` visible before the placeholder.
/// - On `end_column`: preserve the default tail projection (project trimmed `end_line` from column 0).
pub const FOLD_COLUMN_UNSET: i32 = -1;

/// Sentinel `end_column` value that explicitly suppresses `end_line` tail projection.
pub const FOLD_TAIL_HIDDEN: i32 = i32::MAX;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoldRegion {
    pub start_line: u32,
    pub end_line: u32,
    pub collapsed: bool,
    /// Optional 0-based UTF-16 column on `start_line` where collapsed hiding begins.
    /// Characters in `[0, start_column)` stay visible with full syntax highlighting;
    /// `None` keeps the entire `start_line` visible before the placeholder.
    pub start_column: Option<u32>,
    /// Optional 0-based UTF-16 column on `end_line` where collapsed hiding ends.
    /// - `None` (wire `-1`): preserves SweetEditor's default tail projection (trimmed `end_line` from col 0).
    /// - `Some(col)` with `col < end_line` length: projects non-whitespace content from `col` onward.
    /// - `Some(col)` with `col >= end_line` length (e.g. [`FOLD_TAIL_HIDDEN`] via [`Self::with_tail_hidden`]):
    ///   suppresses tail projection completely.
    pub end_column: Option<u32>,
    /// Optional custom placeholder text displayed inside `VisualRunType::FoldPlaceholder` when
    /// collapsed (e.g. `"import ..."`, `"{ ... }"`). `None` or empty falls back to default `"…"`.
    pub collapsed_text: Option<String>,
}

impl FoldRegion {
    pub fn new(start_line: u32, end_line: u32) -> Self {
        Self {
            start_line,
            end_line,
            collapsed: false,
            start_column: None,
            end_column: None,
            collapsed_text: None,
        }
    }

    pub fn with_collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    pub fn with_start_column(mut self, col: u32) -> Self {
        self.start_column = Some(col);
        self
    }

    pub fn with_end_column(mut self, col: u32) -> Self {
        self.end_column = Some(col);
        self
    }

    pub fn with_tail_hidden(mut self) -> Self {
        self.end_column = Some(FOLD_TAIL_HIDDEN as u32);
        self
    }

    pub fn with_collapsed_text(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        self.collapsed_text = if text.is_empty() { None } else { Some(text) };
        self
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndentGuide {
    pub start: TextPosition,
    pub end: TextPosition,
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InlayType {
    #[default]
    Text = 0,
    Icon = 1,
    Color = 2,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InlayHint {
    pub inlay_type: InlayType,
    pub column: u32,
    pub int_value: i32,
    pub text: String,
}

impl InlayHint {
    pub fn text(column: u32, text: impl Into<String>) -> Self {
        Self {
            inlay_type: InlayType::Text,
            column,
            int_value: 0,
            text: text.into(),
        }
    }

    pub fn color(column: u32, argb: i32) -> Self {
        Self {
            inlay_type: InlayType::Color,
            column,
            int_value: argb,
            text: String::new(),
        }
    }
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DocumentHighlightKind {
    #[default]
    Text = 0,
    Read = 1,
    Write = 2,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DocumentHighlight {
    pub column: u32,
    pub length: u32,
    pub kind: DocumentHighlightKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkSpan {
    pub column: u32,
    pub length: u32,
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeLensItem {
    pub column: i32,
    pub command_id: i32,
    pub text: String,
}

#[derive(Debug, Clone, Copy)]
pub struct ScrollMetrics {
    pub scale: f32,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub max_scroll_x: f32,
    pub max_scroll_y: f32,
    pub content_size: SizeF,
    pub viewport_size: SizeF,
    pub text_area_x: f32,
    pub text_area_width: f32,
    pub can_scroll_x: bool,
    pub can_scroll_y: bool,
}
