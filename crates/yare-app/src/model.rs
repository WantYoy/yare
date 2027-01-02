use gpui::{App, Bounds, Pixels, Point, SharedString};
use yare_remote::RemoteEntry;
use yare_workbench::Workbench;

use crate::measurer::GpuiTextMeasurer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopMenuKind {
    File,
    Edit,
    View,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMenuKind {
    Theme,
    Highlighter,
}

#[derive(Debug, Clone)]
pub struct FileTreeContextMenu {
    pub entry: RemoteEntry,
    pub position: Point<Pixels>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragSplitter {
    Sidebar { start_x: i32, start_width: i32 },
    BottomPanel { start_y: i32, start_height: i32 },
}

pub type ModelCallback = Box<dyn Fn(&mut WorkbenchModel, &mut App) + 'static>;

/// Shared root GPUI state model wrapping the GUI-agnostic [`Workbench`] core alongside
/// lightweight GPUI-only layout/popover/canvas state.
pub struct WorkbenchModel {
    pub wb: Workbench,
    pub font_family: SharedString,
    pub ui_font_family: SharedString,
    pub applied_theme_revision: u64,
    // Resizable pane dimensions (preserved cleanly across hide/show toggles)
    pub sidebar_width: f32,
    pub bottom_height: f32,
    pub active_splitter: Option<DragSplitter>,
    // Transient popovers / context menus
    pub open_top_menu: Option<TopMenuKind>,
    pub open_status_menu: Option<StatusMenuKind>,
    pub file_tree_context: Option<FileTreeContextMenu>,
    pub terminal_context: Option<Point<Pixels>>,
    pub system_installers_expanded: bool,
    // Last painted canvas bounds (window logical coordinates) for anchoring LSP overlays & hit-testing
    pub last_editor_bounds: Option<Bounds<Pixels>>,
    pub last_editor_pointer: Option<Point<Pixels>>,
    pub last_terminal_bounds: Option<Bounds<Pixels>>,
    /// Client-side decoration outer shadow padding `(left, top)` of the visible window frame.
    pub frame_inset: Point<Pixels>,
    // Track whether the SSH port input has been manually edited (keeps raw string while typing)
    pub ssh_port_text: String,
    pub last_ssh_port_synced: u16,
}

impl WorkbenchModel {
    pub fn new(wb: Workbench, font_family: SharedString, ui_font_family: SharedString) -> Self {
        let initial_rev = wb.theme_revision;
        let port = wb.connect_modal.form.port;
        Self {
            wb,
            font_family,
            ui_font_family,
            applied_theme_revision: initial_rev,
            sidebar_width: 256.0,
            bottom_height: 220.0,
            active_splitter: None,
            open_top_menu: None,
            open_status_menu: None,
            file_tree_context: None,
            terminal_context: None,
            system_installers_expanded: false,
            last_editor_bounds: None,
            last_editor_pointer: None,
            last_terminal_bounds: None,
            frame_inset: Point::default(),
            ssh_port_text: port.to_string(),
            last_ssh_port_synced: port,
        }
    }

    pub fn measurer(&self, cx: &App) -> GpuiTextMeasurer {
        GpuiTextMeasurer::new(
            cx.text_system().clone(),
            self.font_family.clone(),
            self.wb.config.editor.font_size,
        )
    }

    pub fn close_transient_menus(&mut self) {
        self.open_top_menu = None;
        self.open_status_menu = None;
        self.file_tree_context = None;
        self.terminal_context = None;
    }
}
