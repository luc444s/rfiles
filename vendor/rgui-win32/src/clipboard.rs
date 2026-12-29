//! Windows clipboard text exchange for URI lists.

use super::*;

fn to_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

impl App {
    /// Offer plain UTF-8 text on the Windows clipboard.
    pub fn set_clipboard_text(&mut self, text: &str) -> bool {
        !text.is_empty() && self.set_clipboard_uri_list(text.as_bytes())
    }

    /// Read plain UTF-8 text from the Windows clipboard.
    pub fn clipboard_text(&mut self) -> Option<String> {
        self.clipboard_uri_list()
            .map(|bytes| rgui_core::clipboard::decode_text(&bytes))
    }

    /// Windows has no PRIMARY selection separate from the clipboard.
    pub fn set_primary_text(&mut self, _text: &str) -> bool {
        false
    }

    /// Windows has no PRIMARY selection separate from the clipboard.
    pub fn primary_text(&mut self) -> Option<String> {
        None
    }

    /// Offer a `text/uri-list` (or other UTF-8 text) payload on the Windows
    /// clipboard. `data` must already use the requested URI/text format.
    pub fn set_clipboard_uri_list(&mut self, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        let text = String::from_utf8_lossy(data);
        let wide = to_wide(&text);
        let bytes = wide.len() * std::mem::size_of::<u16>();
        // SAFETY: clipboard APIs are called on the owning UI thread; hMem is
        // allocated as GMEM_MOVEABLE and ownership transfers to the clipboard.
        unsafe {
            if OpenClipboard(self.hwnd) == 0 {
                return false;
            }
            EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes);
            if hmem.is_null() {
                CloseClipboard();
                return false;
            }
            let ptr = GlobalLock(hmem) as *mut u8;
            if ptr.is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr, bytes);
            GlobalUnlock(hmem);
            if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return false;
            }
            CloseClipboard();
        }
        self.clipboard_data = Some(data.to_vec());
        true
    }

    pub fn clear_clipboard(&mut self) {
        let was_owned = self.clipboard_data.is_some();
        self.clipboard_data = None;
        if was_owned {
            // SAFETY: clears only when this app previously owned the data.
            unsafe {
                if OpenClipboard(self.hwnd) != 0 {
                    EmptyClipboard();
                    CloseClipboard();
                }
            }
        }
    }

    /// Read URI list data from the Windows clipboard. If this process owns
    /// the clipboard, its exact local bytes are returned directly.
    pub fn clipboard_uri_list(&mut self) -> Option<Vec<u8>> {
        if let Some(local) = &self.clipboard_data {
            return Some(local.clone());
        }
        // SAFETY: clipboard handles are locked only while copying the UTF-16
        // payload into an owned Rust allocation.
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 || OpenClipboard(self.hwnd) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                CloseClipboard();
                return None;
            }
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                CloseClipboard();
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            GlobalUnlock(handle);
            CloseClipboard();
            Some(text.into_bytes())
        }
    }
}
