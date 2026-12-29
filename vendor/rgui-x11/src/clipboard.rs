//! X11 CLIPBOARD/PRIMARY selection support (plain text and `text/uri-list`).
use super::*;
use rgui_core::clipboard::{MAX_TEXT_BYTES, decode_text};

impl App {
    fn selection_owner(&self, selection: u32) -> u32 {
        let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
        let cookie = unsafe { xcb_get_selection_owner(self.conn, selection) };
        let reply = unsafe { xcb_get_selection_owner_reply(self.conn, cookie, &mut err) };
        let owner = if reply.is_null() {
            0
        } else {
            let owner = unsafe { (*reply).owner };
            unsafe { libc::free(reply as *mut c_void) };
            owner
        };
        if !err.is_null() {
            unsafe { libc::free(err as *mut c_void) };
        }
        owner
    }

    pub(super) fn read_property_bytes(
        &self,
        window: u32,
        property: u32,
        delete: bool,
    ) -> Option<Vec<u8>> {
        let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
        let cookie = unsafe {
            xcb_get_property(
                self.conn,
                u8::from(delete),
                window,
                property,
                0,
                0,
                (MAX_TEXT_BYTES / 4).max(1) as u32,
            )
        };
        let reply = unsafe { xcb_get_property_reply(self.conn, cookie, &mut err) };
        if reply.is_null() {
            if !err.is_null() {
                unsafe { libc::free(err as *mut c_void) };
            }
            return None;
        }
        let len = unsafe { xcb_get_property_value_length(reply) };
        let bytes = if len > 0 {
            let ptr = unsafe { xcb_get_property_value(reply) as *const u8 };
            if ptr.is_null() {
                None
            } else {
                Some(unsafe { std::slice::from_raw_parts(ptr, len as usize) }.to_vec())
            }
        } else {
            None
        };
        unsafe { libc::free(reply as *mut c_void) };
        if !err.is_null() {
            unsafe { libc::free(err as *mut c_void) };
        }
        bytes
    }

    pub(super) fn write_property(
        &self,
        window: u32,
        property: u32,
        type_: u32,
        format: u8,
        data: &[u8],
    ) {
        let units = match format {
            8 => data.len() as u32,
            16 => (data.len() / 2) as u32,
            32 => (data.len() / 4) as u32,
            _ => return,
        };
        unsafe {
            xcb_change_property(
                self.conn,
                XCB_PROP_MODE_REPLACE,
                window,
                property,
                type_,
                format,
                units,
                data.as_ptr().cast(),
            );
        }
    }

    fn claim_selection(&self, selection: u32) {
        unsafe {
            xcb_set_selection_owner(self.conn, self.window, selection, 0);
            xcb_flush(self.conn);
        }
    }

    /// Offer a `text/uri-list` (or other UTF-8 text) payload on CLIPBOARD.
    /// `data` must already use the requested URI/text format.
    pub fn set_clipboard_uri_list(&mut self, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        self.clipboard_text = None;
        self.clipboard_data = Some(data.to_vec());
        self.claim_selection(self.atoms.clipboard);
        true
    }

    /// Offer plain UTF-8 text on CLIPBOARD. Empty text is rejected; use
    /// [`App::clear_clipboard`] to release ownership instead.
    pub fn set_clipboard_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.clipboard_data = None;
        self.clipboard_text = Some(text.to_owned());
        self.claim_selection(self.atoms.clipboard);
        true
    }

    /// Offer plain UTF-8 text on the X11 PRIMARY selection.
    pub fn set_primary_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.primary_text = Some(text.to_owned());
        self.claim_selection(self.atoms.primary);
        true
    }

    pub fn clear_clipboard(&mut self) {
        let was_owned = self.clipboard_data.is_some() || self.clipboard_text.is_some();
        self.clipboard_data = None;
        self.clipboard_text = None;
        if was_owned {
            unsafe {
                xcb_set_selection_owner(self.conn, 0, self.atoms.clipboard, 0);
                xcb_flush(self.conn);
            }
        }
    }

    fn read_text_selection(&mut self, selection: u32) -> Option<String> {
        for target in [
            self.atoms.utf8_string,
            self.atoms.text_plain_utf8,
            self.atoms.text_plain,
            XCB_ATOM_STRING,
        ] {
            if let Some(bytes) = self.read_selection_sync(
                selection,
                target,
                self.atoms.selection_property,
            ) {
                return Some(decode_text(&bytes));
            }
        }
        None
    }

    /// Read plain UTF-8 text from the X11 CLIPBOARD selection. If this
    /// process owns the selection, its local text is returned directly.
    pub fn clipboard_text(&mut self) -> Option<String> {
        let owner = self.selection_owner(self.atoms.clipboard);
        if owner == 0 {
            return None;
        }
        if owner == self.window {
            return self.clipboard_text.clone().or_else(|| {
                self.clipboard_data
                    .as_deref()
                    .map(decode_text)
            });
        }
        self.read_text_selection(self.atoms.clipboard)
    }

    /// Read plain UTF-8 text from the X11 PRIMARY selection.
    pub fn primary_text(&mut self) -> Option<String> {
        let owner = self.selection_owner(self.atoms.primary);
        if owner == 0 {
            return None;
        }
        if owner == self.window {
            return self.primary_text.clone();
        }
        self.read_text_selection(self.atoms.primary)
    }

    /// Read URI list data from the X11 CLIPBOARD selection. If this process
    /// owns the selection, its local bytes are returned directly.
    pub fn clipboard_uri_list(&mut self) -> Option<Vec<u8>> {
        let owner = self.selection_owner(self.atoms.clipboard);
        if owner == 0 {
            return None;
        }
        if owner == self.window {
            return self.clipboard_data.clone().or_else(|| {
                self.clipboard_text
                    .as_ref()
                    .map(|text| text.as_bytes().to_vec())
            });
        }
        for target in [self.atoms.text_uri_list, self.atoms.utf8_string] {
            if let Some(bytes) = self.read_selection_sync(
                self.atoms.clipboard,
                target,
                self.atoms.selection_property,
            ) {
                return Some(bytes);
            }
        }
        None
    }

    fn read_selection_sync(
        &mut self,
        selection: u32,
        target: u32,
        property: u32,
    ) -> Option<Vec<u8>> {
        unsafe {
            xcb_delete_property(self.conn, self.window, property);
            xcb_convert_selection(self.conn, self.window, selection, target, property, 0);
            xcb_flush(self.conn);
        }
        let fd = unsafe { xcb_get_file_descriptor(self.conn) };
        let deadline = Instant::now() + Duration::from_millis(700);
        loop {
            loop {
                let mut ev = unsafe { xcb_poll_for_queued_event(self.conn) };
                if ev.is_null() {
                    ev = unsafe { xcb_poll_for_event(self.conn) };
                }
                if ev.is_null() {
                    break;
                }
                let ty = unsafe { (*ev).response_type & 0x7f };
                if ty == XCB_SELECTION_NOTIFY {
                    let e = unsafe { &*(ev as *const xcb_selection_notify_event_t) };
                    let matched = e.selection == selection
                        && e.target == target
                        && e.requestor == self.window;
                    let prop = e.property;
                    let reply_ok = matched && prop != 0;
                    unsafe { libc::free(ev as *mut c_void) };
                    if matched {
                        if !reply_ok {
                            return None;
                        }
                        return self.read_property_bytes(self.window, prop, true);
                    }
                } else {
                    self.pending_events.push(ev);
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let remaining = deadline.saturating_duration_since(now);
            let timeout = remaining
                .as_millis()
                .saturating_add(1)
                .min(i32::MAX as u128) as i32;
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ready = unsafe { libc::poll(&mut pfd, 1, timeout) };
            if ready < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return None;
            }
            if ready == 0 {
                return None;
            }
        }
    }

    fn serve_selection(
        &self,
        e: &xcb_selection_request_event_t,
        property: u32,
        data: &[u8],
        uri_list: bool,
    ) {
        let mut served = true;
        let mut reply_property = property;
        if e.target == self.atoms.targets {
            let mut targets = vec![self.atoms.targets];
            if uri_list {
                targets.push(self.atoms.text_uri_list);
            }
            targets.extend([
                self.atoms.utf8_string,
                self.atoms.text_plain_utf8,
                self.atoms.text_plain,
                XCB_ATOM_STRING,
            ]);
            let mut bytes = Vec::with_capacity(targets.len() * 4);
            for atom in targets {
                bytes.extend_from_slice(&atom.to_ne_bytes());
            }
            self.write_property(e.requestor, property, XCB_ATOM_ATOM, 32, &bytes);
        } else if matches!(
            e.target,
            target if (uri_list && target == self.atoms.text_uri_list)
                || target == self.atoms.utf8_string
                || target == self.atoms.text_plain_utf8
                || target == self.atoms.text_plain
                || target == XCB_ATOM_STRING
        ) {
            let type_ = if e.target == XCB_ATOM_STRING {
                self.atoms.utf8_string
            } else {
                e.target
            };
            self.write_property(e.requestor, property, type_, 8, data);
        } else {
            served = false;
        }
        if !served {
            reply_property = 0;
        }
        let notify = xcb_selection_notify_event_t {
            response_type: XCB_SELECTION_NOTIFY,
            pad0: 0,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: reply_property,
        };
        unsafe {
            xcb_send_event(
                self.conn,
                0,
                e.requestor,
                0,
                &notify as *const xcb_selection_notify_event_t as *const libc::c_char,
            );
            xcb_flush(self.conn);
        }
    }

    pub(super) fn handle_selection_request(&mut self, e: &xcb_selection_request_event_t) {
        let property = if e.property != 0 {
            e.property
        } else {
            e.target
        };
        if e.selection == self.atoms.clipboard || e.selection == self.atoms.primary {
            let primary = e.selection == self.atoms.primary;
            let text = if primary {
                self.primary_text.as_deref()
            } else {
                self.clipboard_text.as_deref()
            };
            let payload = match (text, primary) {
                (Some(text), _) => Some((text.as_bytes(), false)),
                (None, false) => self.clipboard_data.as_deref().map(|data| (data, true)),
                (None, true) => None,
            };
            let Some((data, uri_list)) = payload else {
                // Still send a refusal SelectionNotify so the requester does
                // not wait for its timeout.
                let notify = xcb_selection_notify_event_t {
                    response_type: XCB_SELECTION_NOTIFY,
                    pad0: 0,
                    sequence: 0,
                    time: e.time,
                    requestor: e.requestor,
                    selection: e.selection,
                    target: e.target,
                    property: 0,
                };
                unsafe {
                    xcb_send_event(
                        self.conn,
                        0,
                        e.requestor,
                        0,
                        &notify as *const xcb_selection_notify_event_t as *const libc::c_char,
                    );
                    xcb_flush(self.conn);
                }
                return;
            };
            self.serve_selection(e, property, data, uri_list);
            return;
        }
        if e.selection == self.atoms.xdnd_selection {
            self.serve_xdnd_selection(e);
        }
    }

    pub(super) fn handle_selection_clear(&mut self, e: &xcb_selection_clear_event_t) {
        if e.owner == self.window && e.selection == self.atoms.clipboard {
            self.clipboard_data = None;
            self.clipboard_text = None;
        } else if e.owner == self.window && e.selection == self.atoms.primary {
            self.primary_text = None;
        }
    }

    pub(super) fn handle_selection_notify(&mut self, e: &xcb_selection_notify_event_t) {
        if e.selection == self.atoms.xdnd_selection && e.requestor == self.window {
            self.xdnd_selection_ready(e);
        }
    }
}
