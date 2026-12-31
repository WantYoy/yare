use std::ffi::{CStr, CString};

use sweeteditor_sys as sys;

/// Owned in-memory SweetEditor document handle.
/// Always backed by in-memory UTF-8 text (never creates local temporary files).
pub struct Document {
    handle: isize,
}

impl Document {
    /// Creates an in-memory document from UTF-8 text.
    /// Interior NUL bytes (if any) are sanitized to replacement characters so C string passing never panics.
    pub fn from_utf8(text: &str) -> Self {
        let cstr = match CString::new(text) {
            Ok(s) => s,
            Err(_) => {
                let sanitized = text.replace('\0', "\u{FFFD}");
                CString::new(sanitized).expect("sanitized string has no NUL")
            }
        };
        let handle = unsafe { sys::create_document_from_utf8(cstr.as_ptr()) };
        assert!(handle != 0, "create_document_from_utf8 returned null handle");
        Self { handle }
    }

    pub(crate) fn handle(&self) -> isize {
        self.handle
    }

    pub fn line_count(&self) -> usize {
        unsafe { sys::get_document_line_count(self.handle) }
    }

    pub fn text_utf8(&self) -> String {
        unsafe {
            let ptr = sys::get_document_utf8(self.handle);
            if ptr.is_null() {
                return String::new();
            }
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            sys::free_u8_string(ptr as isize);
            s
        }
    }

    pub fn line_utf8(&self, line: usize) -> String {
        unsafe {
            let ptr = sys::get_document_line_utf8(self.handle, line);
            if ptr.is_null() {
                return String::new();
            }
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            sys::free_u8_string(ptr as isize);
            s
        }
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe { sys::free_document(self.handle) };
            self.handle = 0;
        }
    }
}
