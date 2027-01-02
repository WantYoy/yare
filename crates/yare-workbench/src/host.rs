use std::time::Duration;

use sweeteditor::{FixedMonospaceMeasurer, TextMeasurer};

/// GUI-agnostic wakeup handle allowing background async tasks (SSH/Relay, LSP, plugins)
/// to notify the active frontend (GPUI, egui, or headless tests) that state changed.
pub trait RepaintNotifier: Send + Sync + 'static {
    fn request_repaint(&self);
    fn request_repaint_after(&self, delay: Duration);
    fn copy_text(&self, _text: String) {}
}

/// GUI-agnostic text measurement factory for `SweetEditor` layout operations invoked
/// from `Workbench` methods (e.g., tab creation, zoom, wrap toggle, LSP inlay hints).
pub trait TextMeasurerFactory: Send + Sync + 'static {
    fn create(&self, font_size: f32) -> Box<dyn TextMeasurer>;
}

/// No-op repaint notifier for headless unit tests and CLI/background harnesses.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopNotifier;

impl RepaintNotifier for NoopNotifier {
    fn request_repaint(&self) {}
    fn request_repaint_after(&self, _delay: Duration) {}
}

/// Deterministic monospace text measurer factory for headless unit tests.
#[derive(Debug, Default, Clone, Copy)]
pub struct FixedMeasurerFactory;

impl TextMeasurerFactory for FixedMeasurerFactory {
    fn create(&self, font_size: f32) -> Box<dyn TextMeasurer> {
        let scale = (font_size / 14.0).max(0.5);
        Box::new(FixedMonospaceMeasurer {
            char_width: 8.4 * scale,
            ascent: 14.0 * scale,
            descent: 4.0 * scale,
        })
    }
}
