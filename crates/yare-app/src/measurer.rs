use std::sync::Arc;

use gpui::{Font, Hsla, SharedString, TextRun, TextSystem, WindowTextSystem, font, px};
use sweeteditor::{FONT_STYLE_BOLD, FONT_STYLE_ITALIC, FontMetrics, TextMeasurer};
use yare_workbench::TextMeasurerFactory;

/// Builds a GPUI [`Font`] matching SweetEditor's `FONT_STYLE_BOLD` / `FONT_STYLE_ITALIC` flags.
pub fn font_for_sweeteditor_style(family: &SharedString, font_style: i32) -> Font {
    let mut f = font(family.clone());
    if (font_style & FONT_STYLE_BOLD) != 0 {
        f = f.bold();
    }
    if (font_style & FONT_STYLE_ITALIC) != 0 {
        f = f.italic();
    }
    f
}

/// Implements SweetEditor's [`TextMeasurer`] directly against GPUI's native platform
/// [`TextSystem`] (DirectWrite on Windows, fontconfig/cosmic-text on Linux, CoreText on macOS).
pub struct GpuiTextMeasurer {
    text_system: Arc<TextSystem>,
    window_text: WindowTextSystem,
    font_family: SharedString,
    font_size: f32,
    cached_metrics: Option<FontMetrics>,
}

impl GpuiTextMeasurer {
    pub fn new(text_system: Arc<TextSystem>, font_family: SharedString, font_size: f32) -> Self {
        let window_text = WindowTextSystem::new(Arc::clone(&text_system));
        Self {
            text_system,
            window_text,
            font_family,
            font_size,
            cached_metrics: None,
        }
    }

    pub fn measure_with_font(&self, text: &str, font: Font, font_size: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let run = TextRun {
            len: text.len(),
            font,
            color: Hsla::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let layout = self
            .window_text
            .layout_line(text, px(font_size), &[run], None);
        f32::from(layout.width)
    }

    pub fn measure_cell_metrics(&self, font_size: f32) -> (f32, f32) {
        let f = font(self.font_family.clone());
        let w = self.measure_with_font("M", f.clone(), font_size).max(7.5);
        let font_id = self.text_system.resolve_font(&f);
        let size_px = px(font_size);
        let raw_h = f32::from(self.text_system.ascent(font_id, size_px)).abs()
            + f32::from(self.text_system.descent(font_id, size_px)).abs();
        let h = raw_h.max(font_size * 1.25).max(16.0);
        (w, h)
    }
}

impl TextMeasurer for GpuiTextMeasurer {
    fn measure_text_width(&mut self, text: &str, font_style: i32) -> f32 {
        let f = font_for_sweeteditor_style(&self.font_family, font_style);
        self.measure_with_font(text, f, self.font_size)
    }

    fn measure_inlay_hint_width(&mut self, text: &str) -> f32 {
        let f = font(self.font_family.clone());
        let hint_size = (self.font_size * 0.88).max(9.5);
        self.measure_with_font(text, f, hint_size)
    }

    fn font_metrics(&mut self) -> FontMetrics {
        if let Some(m) = self.cached_metrics {
            return m;
        }
        let base_font = font(self.font_family.clone());
        let font_id = self.text_system.resolve_font(&base_font);
        let size_px = px(self.font_size);
        let raw_ascent = f32::from(self.text_system.ascent(font_id, size_px)).abs();
        let raw_descent = f32::from(self.text_system.descent(font_id, size_px)).abs();
        let min_line = (self.font_size * 1.25).max(12.0);
        let (ascent, descent) = if raw_ascent + raw_descent >= min_line * 0.8 {
            let extra = (min_line - (raw_ascent + raw_descent)).max(0.0);
            (raw_ascent + extra * 0.5, (raw_descent + extra * 0.5).max(1.0))
        } else {
            let a = (min_line * 0.78).max(1.0);
            (a, (min_line - a).max(1.0))
        };
        let metrics = FontMetrics { ascent, descent };
        self.cached_metrics = Some(metrics);
        metrics
    }
}

/// [`TextMeasurerFactory`] wired into [`yare_workbench::Workbench`] for GPUI frontends.
pub struct GpuiMeasurerFactory {
    text_system: Arc<TextSystem>,
    font_family: SharedString,
}

impl GpuiMeasurerFactory {
    pub fn new(text_system: Arc<TextSystem>, font_family: SharedString) -> Self {
        Self {
            text_system,
            font_family,
        }
    }
}

impl TextMeasurerFactory for GpuiMeasurerFactory {
    fn create(&self, font_size: f32) -> Box<dyn TextMeasurer> {
        Box::new(GpuiTextMeasurer::new(
            Arc::clone(&self.text_system),
            self.font_family.clone(),
            font_size,
        ))
    }
}
