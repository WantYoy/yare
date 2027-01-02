use std::cell::Cell;
use std::ptr::NonNull;

use sweeteditor_sys::{U16Char, text_measurer_t};

use crate::types::FontMetrics;

/// Platform text measurement callback interface required by SweetEditor core.
pub trait TextMeasurer {
    fn measure_text_width(&mut self, text: &str, font_style: i32) -> f32;
    fn measure_inlay_hint_width(&mut self, text: &str) -> f32 {
        self.measure_text_width(text, crate::types::FONT_STYLE_ITALIC) * 0.9
    }
    fn measure_icon_width(&mut self, _icon_id: i32) -> f32 {
        self.font_metrics().line_height()
    }
    fn font_metrics(&mut self) -> FontMetrics;
}

impl TextMeasurer for Box<dyn TextMeasurer> {
    fn measure_text_width(&mut self, text: &str, font_style: i32) -> f32 {
        (**self).measure_text_width(text, font_style)
    }

    fn measure_inlay_hint_width(&mut self, text: &str) -> f32 {
        (**self).measure_inlay_hint_width(text)
    }

    fn measure_icon_width(&mut self, icon_id: i32) -> f32 {
        (**self).measure_icon_width(icon_id)
    }

    fn font_metrics(&mut self) -> FontMetrics {
        (**self).font_metrics()
    }
}

/// Simple deterministic monospace measurer for tests and fallback use.
#[derive(Debug, Clone, Copy)]
pub struct FixedMonospaceMeasurer {
    pub char_width: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl Default for FixedMonospaceMeasurer {
    fn default() -> Self {
        Self {
            char_width: 8.4,
            ascent: 14.0,
            descent: 4.0,
        }
    }
}

impl TextMeasurer for FixedMonospaceMeasurer {
    fn measure_text_width(&mut self, text: &str, _font_style: i32) -> f32 {
        let mut units = 0.0f32;
        for ch in text.chars() {
            // Rough CJK wide-char estimate for fallback measurement
            if ch as u32 >= 0x2E80 {
                units += 2.0;
            } else {
                units += 1.0;
            }
        }
        units * self.char_width
    }

    fn font_metrics(&mut self) -> FontMetrics {
        FontMetrics {
            ascent: self.ascent,
            descent: self.descent,
        }
    }
}

// Type-erased raw fat-pointer stored in thread-local storage for the duration of a single
// SweetEditor C API call. SweetEditor's `text_measurer_t` callbacks do not carry a `user_data`
// pointer, so scoping a thread-local guard around C API invocations gives safe per-call dispatch
// for multiple editor tabs and dynamic font scales on the UI thread.
thread_local! {
    static ACTIVE_MEASURER: Cell<Option<NonNull<dyn TextMeasurer>>> = const { Cell::new(None) };
}

struct MeasurerGuard {
    prev: Option<NonNull<dyn TextMeasurer>>,
}

impl Drop for MeasurerGuard {
    fn drop(&mut self) {
        ACTIVE_MEASURER.with(|cell| cell.set(self.prev));
    }
}

pub(crate) fn with_measurer<R>(measurer: &mut dyn TextMeasurer, f: impl FnOnce() -> R) -> R {
    // Extend lifetime solely for the dynamic scope protected by `MeasurerGuard`.
    let raw: *mut (dyn TextMeasurer + '_) = measurer;
    let raw_static: *mut (dyn TextMeasurer + 'static) = unsafe { std::mem::transmute(raw) };
    let ptr = NonNull::new(raw_static).expect("non-null trait reference");
    let prev = ACTIVE_MEASURER.with(|cell| cell.replace(Some(ptr)));
    let _guard = MeasurerGuard { prev };
    f()
}

unsafe fn utf16_ptr_to_string(ptr: *const U16Char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        String::from_utf16_lossy(slice)
    }
}

unsafe extern "system" fn trampoline_measure_text_width(
    text: *const U16Char,
    font_style: i32,
) -> f32 {
    let s = unsafe { utf16_ptr_to_string(text) };
    if s.is_empty() {
        return 0.0;
    }
    ACTIVE_MEASURER.with(|cell| {
        if let Some(mut ptr) = cell.get() {
            unsafe { ptr.as_mut().measure_text_width(&s, font_style) }
        } else {
            let mut fallback = FixedMonospaceMeasurer::default();
            fallback.measure_text_width(&s, font_style)
        }
    })
}

unsafe extern "system" fn trampoline_measure_inlay_hint_width(text: *const U16Char) -> f32 {
    let s = unsafe { utf16_ptr_to_string(text) };
    if s.is_empty() {
        return 0.0;
    }
    ACTIVE_MEASURER.with(|cell| {
        if let Some(mut ptr) = cell.get() {
            unsafe { ptr.as_mut().measure_inlay_hint_width(&s) }
        } else {
            let mut fallback = FixedMonospaceMeasurer::default();
            fallback.measure_inlay_hint_width(&s)
        }
    })
}

unsafe extern "system" fn trampoline_measure_icon_width(icon_id: i32) -> f32 {
    ACTIVE_MEASURER.with(|cell| {
        if let Some(mut ptr) = cell.get() {
            unsafe { ptr.as_mut().measure_icon_width(icon_id) }
        } else {
            let mut fallback = FixedMonospaceMeasurer::default();
            fallback.measure_icon_width(icon_id)
        }
    })
}

unsafe extern "system" fn trampoline_get_font_metrics(arr: *mut f32, length: usize) {
    if arr.is_null() || length < 2 {
        return;
    }
    let metrics = ACTIVE_MEASURER.with(|cell| {
        if let Some(mut ptr) = cell.get() {
            unsafe { ptr.as_mut().font_metrics() }
        } else {
            FixedMonospaceMeasurer::default().font_metrics()
        }
    });
    // SweetEditor core expects negative ascent (`font_height = descent - ascent`).
    unsafe {
        *arr = -metrics.ascent.abs();
        *arr.add(1) = metrics.descent.abs();
    }
}

pub(crate) fn raw_measurer_vtable() -> text_measurer_t {
    text_measurer_t {
        measure_text_width: Some(trampoline_measure_text_width),
        measure_inlay_hint_width: Some(trampoline_measure_inlay_hint_width),
        measure_icon_width: Some(trampoline_measure_icon_width),
        get_font_metrics: Some(trampoline_get_font_metrics),
    }
}
