//! Inbound XDND target handling: accepts text/uri-list drops.
use super::xdnd::unpack_coords;
use super::*;

pub(super) struct XdndTarget {
    pub(super) source: u32,
    pos: (f64, f64),
    entered: bool,
    accepted: bool,
    has_uri: bool,
}

pub(super) struct PendingXdndDrop {
    pub(super) source: u32,
    pos: (f64, f64),
    moved: bool,
}

impl App {
    pub(super) fn xdnd_uri_types_include_uri(&self, e: &xcb_client_message_event_t) -> bool {
        if e.data[2..5].contains(&self.atoms.text_uri_list) {
            return true;
        }
        if e.data[1] & 1 == 0 {
            return false;
        }
        let Some(bytes) = self.read_property_bytes(e.data[0], self.atoms.xdnd_type_list, false)
        else {
            return false;
        };
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .any(|chunk| u32::from_ne_bytes(*chunk) == self.atoms.text_uri_list)
    }

    pub(super) fn xdnd_handle_enter(&mut self, e: &xcb_client_message_event_t) {
        let source = e.data[0];
        let has_uri = self.xdnd_uri_types_include_uri(e);
        self.xdnd.target = Some(XdndTarget {
            source,
            pos: (0.0, 0.0),
            entered: false,
            accepted: false,
            has_uri,
        });
    }

    pub(super) fn xdnd_translate_root(&self, rx: i16, ry: i16) -> Option<(i16, i16)> {
        let root_window = unsafe { (*self.screen).root };
        let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
        let cookie =
            unsafe { xcb_translate_coordinates(self.conn, root_window, self.window, rx, ry) };
        let reply = unsafe { xcb_translate_coordinates_reply(self.conn, cookie, &mut err) };
        if reply.is_null() {
            if !err.is_null() {
                unsafe { libc::free(err as *mut c_void) };
            }
            return None;
        }
        let result = (unsafe { (*reply).dst_x }, unsafe { (*reply).dst_y });
        unsafe { libc::free(reply as *mut c_void) };
        if !err.is_null() {
            unsafe { libc::free(err as *mut c_void) };
        }
        Some(result)
    }

    pub(super) fn xdnd_handle_position(&mut self, e: &xcb_client_message_event_t) {
        let source = e.data[0];
        if !self
            .xdnd
            .target
            .as_ref()
            .is_some_and(|target| target.source == source)
        {
            return;
        }
        let (rx, ry) = unpack_coords(e.data[2]);
        let Some((lx, ly)) = self.xdnd_translate_root(rx, ry) else {
            return;
        };
        let Some(target) = self.xdnd.target.as_mut() else {
            return;
        };
        let x = f64::from(lx);
        let y = f64::from(ly);
        let inside = lx >= 0 && ly >= 0 && (lx as u32) < self.width && (ly as u32) < self.height;
        let accepted = target.has_uri && inside;
        let first = !target.entered;
        let accepted_changed = target.accepted != accepted;
        let pos_changed = target.pos != (x, y);
        target.pos = (x, y);
        target.entered = true;
        target.accepted = accepted;
        if first || accepted_changed {
            self.xdnd.events.push(InputEvent::DragEnter {
                x,
                y,
                accepts: accepted,
            });
        } else if pos_changed {
            self.xdnd.events.push(InputEvent::DragMove { x, y });
        }
        let flags = 2 | u32::from(accepted);
        let action = if accepted {
            self.atoms.xdnd_action_copy
        } else {
            0
        };
        self.send_client_message(
            source,
            self.atoms.xdnd_status,
            [self.window, flags, 0, 0, action],
        );
    }

    pub(super) fn xdnd_handle_leave(&mut self, e: &xcb_client_message_event_t) {
        let source = e.data[0];
        if let Some(target) = self.xdnd.target.take() {
            if target.source != source {
                self.xdnd.target = Some(target);
                return;
            }
            if target.entered {
                self.xdnd.events.push(InputEvent::DragLeave);
            }
        }
    }

    pub(super) fn xdnd_handle_drop(&mut self, e: &xcb_client_message_event_t) {
        let source = e.data[0];
        let time = e.data[2];
        let Some(target) = self.xdnd.target.take() else {
            return;
        };
        if target.source != source || !target.has_uri || !target.accepted {
            self.xdnd_send_finished(source, false, 0);
            return;
        }
        self.xdnd.pending_drop = Some(PendingXdndDrop {
            source,
            pos: target.pos,
            moved: false,
        });
        unsafe {
            xcb_delete_property(self.conn, self.window, self.atoms.xdnd_drop_property);
            xcb_convert_selection(
                self.conn,
                self.window,
                self.atoms.xdnd_selection,
                self.atoms.text_uri_list,
                self.atoms.xdnd_drop_property,
                time,
            );
            xcb_flush(self.conn);
        }
    }

    pub(super) fn xdnd_selection_ready(&mut self, e: &xcb_selection_notify_event_t) {
        let Some(pending) = self.xdnd.pending_drop.take() else {
            return;
        };
        if e.property == 0 {
            self.xdnd_send_finished(pending.source, false, 0);
            return;
        }
        let data = self.read_property_bytes(self.window, e.property, true);
        if let Some(data) = data {
            let text = String::from_utf8_lossy(&data).into_owned();
            self.xdnd.events.push(InputEvent::DropData {
                x: pending.pos.0,
                y: pending.pos.1,
                text,
                moved: pending.moved,
            });
            let action = if pending.moved {
                self.atoms.xdnd_action_move
            } else {
                self.atoms.xdnd_action_copy
            };
            self.xdnd_send_finished(pending.source, true, action);
        } else {
            self.xdnd_send_finished(pending.source, false, 0);
        }
    }
    fn xdnd_child_geometry(&self, window: u32) -> Option<(u16, u16)> {
        let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
        let cookie = unsafe { xcb_get_geometry(self.conn, window) };
        let reply = unsafe { xcb_get_geometry_reply(self.conn, cookie, &mut err) };
        if reply.is_null() {
            if !err.is_null() {
                unsafe { libc::free(err as *mut c_void) };
            }
            return None;
        }
        let size = unsafe { ((*reply).width, (*reply).height) };
        unsafe { libc::free(reply as *mut c_void) };
        if !err.is_null() {
            unsafe { libc::free(err as *mut c_void) };
        }
        Some(size)
    }

    fn xdnd_children(&self, window: u32) -> Vec<u32> {
        let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
        let cookie = unsafe { xcb_query_tree(self.conn, window) };
        let reply = unsafe { xcb_query_tree_reply(self.conn, cookie, &mut err) };
        if reply.is_null() {
            if !err.is_null() {
                unsafe { libc::free(err as *mut c_void) };
            }
            return Vec::new();
        }
        let len = unsafe { xcb_query_tree_children_length(reply) }.max(0) as usize;
        let ptr = unsafe { xcb_query_tree_children(reply) };
        let children = if ptr.is_null() || len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
        };
        unsafe { libc::free(reply as *mut c_void) };
        if !err.is_null() {
            unsafe { libc::free(err as *mut c_void) };
        }
        children
    }

    fn xdnd_aware_version(&self, window: u32) -> Option<u32> {
        let bytes = self.read_property_bytes(window, self.atoms.xdnd_aware, false)?;
        if bytes.len() < 4 {
            return None;
        }
        Some(u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub(super) fn xdnd_target_at_pointer(&self) -> Option<u32> {
        let root_window = unsafe { (*self.screen).root };
        let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
        let cookie = unsafe { xcb_query_pointer(self.conn, root_window) };
        let reply = unsafe { xcb_query_pointer_reply(self.conn, cookie, &mut err) };
        if reply.is_null() {
            if !err.is_null() {
                unsafe { libc::free(err as *mut c_void) };
            }
            return None;
        }
        let root_x = unsafe { (*reply).root_x };
        let root_y = unsafe { (*reply).root_y };
        let mut child = unsafe { (*reply).child };
        unsafe { libc::free(reply as *mut c_void) };
        if !err.is_null() {
            unsafe { libc::free(err as *mut c_void) };
        }
        if child == 0 {
            return None;
        }
        let mut candidate = None;
        loop {
            if child != self.window
                && self
                    .xdnd_aware_version(child)
                    .is_some_and(|version| version >= 3)
            {
                candidate = Some(child);
            }
            let children = self.xdnd_children(child);
            if children.is_empty() {
                break;
            }
            let mut next = None;
            for next_child in children.into_iter().rev() {
                if next_child == self.window {
                    continue;
                }
                let Some((width, height)) = self.xdnd_child_geometry(next_child) else {
                    continue;
                };
                let mut terr: *mut xcb_generic_error_t = std::ptr::null_mut();
                let ccookie = unsafe {
                    xcb_translate_coordinates(self.conn, root_window, next_child, root_x, root_y)
                };
                let creply =
                    unsafe { xcb_translate_coordinates_reply(self.conn, ccookie, &mut terr) };
                if creply.is_null() {
                    if !terr.is_null() {
                        unsafe { libc::free(terr as *mut c_void) };
                    }
                    continue;
                }
                let inside = unsafe {
                    let (x, y) = ((*creply).dst_x, (*creply).dst_y);
                    x >= 0
                        && y >= 0
                        && (x as u32) < u32::from(width)
                        && (y as u32) < u32::from(height)
                };
                unsafe { libc::free(creply as *mut c_void) };
                if !terr.is_null() {
                    unsafe { libc::free(terr as *mut c_void) };
                }
                if inside {
                    next = Some(next_child);
                    break;
                }
            }
            match next {
                Some(next) => child = next,
                None => break,
            }
        }
        candidate
    }
}
