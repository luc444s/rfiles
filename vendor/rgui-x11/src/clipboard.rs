//! X11 CLIPBOARD selection (text/uri-list) support.
use super::*;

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
                (8 * 1024 * 1024 / 4).max(1),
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

    /// Offer a `text/uri-list` (or other UTF-8 text) payload on CLIPBOARD.
    /// `data` must already use the requested URI/text format.
    pub fn set_clipboard_uri_list(&mut self, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        self.clipboard_data = Some(data.to_vec());
        unsafe {
            xcb_set_selection_owner(self.conn, self.window, self.atoms.clipboard, 0);
            xcb_flush(self.conn);
        }
        true
    }

    pub fn clear_clipboard(&mut self) {
        let was_owned = self.clipboard_data.is_some();
        self.clipboard_data = None;
        if was_owned {
            unsafe {
                xcb_set_selection_owner(self.conn, 0, self.atoms.clipboard, 0);
                xcb_flush(self.conn);
            }
        }
    }

    /// Read URI list data from the X11 CLIPBOARD selection. If this process
    /// owns the selection, its local bytes are returned directly.
    pub fn clipboard_uri_list(&mut self) -> Option<Vec<u8>> {
        let owner = self.selection_owner(self.atoms.clipboard);
        if owner == 0 {
            return None;
        }
        if owner == self.window {
            return self.clipboard_data.clone();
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

    pub(super) fn handle_selection_request(&mut self, e: &xcb_selection_request_event_t) {
        let property = if e.property != 0 {
            e.property
        } else {
            e.target
        };
        if e.selection == self.atoms.clipboard {
            let mut served = true;
            let mut reply_property = property;
            if e.target == self.atoms.targets {
                let targets = [
                    self.atoms.targets,
                    self.atoms.text_uri_list,
                    self.atoms.utf8_string,
                    self.atoms.text_plain_utf8,
                    XCB_ATOM_STRING,
                ];
                let mut bytes = Vec::with_capacity(targets.len() * 4);
                for atom in targets {
                    bytes.extend_from_slice(&atom.to_ne_bytes());
                }
                self.write_property(e.requestor, property, XCB_ATOM_ATOM, 32, &bytes);
            } else if matches!(
                e.target,
                target if target == self.atoms.text_uri_list
                    || target == self.atoms.utf8_string
                    || target == self.atoms.text_plain_utf8
                    || target == XCB_ATOM_STRING
            ) {
                if let Some(data) = self.clipboard_data.as_deref() {
                    let type_ = if e.target == XCB_ATOM_STRING {
                        self.atoms.utf8_string
                    } else {
                        e.target
                    };
                    self.write_property(e.requestor, property, type_, 8, data);
                } else {
                    served = false;
                }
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
            return;
        }
        if e.selection == self.atoms.xdnd_selection {
            self.serve_xdnd_selection(e);
        }
    }

    pub(super) fn handle_selection_clear(&mut self, e: &xcb_selection_clear_event_t) {
        if e.selection == self.atoms.clipboard && e.owner == self.window {
            self.clipboard_data = None;
        }
    }

    pub(super) fn handle_selection_notify(&mut self, e: &xcb_selection_notify_event_t) {
        if e.selection == self.atoms.xdnd_selection && e.requestor == self.window {
            self.xdnd_selection_ready(e);
        }
    }
}
