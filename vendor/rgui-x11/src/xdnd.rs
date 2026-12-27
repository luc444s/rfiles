//! XDND source and target support for `text/uri-list` file drags.
use super::xdnd_target::{PendingXdndDrop, XdndTarget};
use super::*;

#[derive(Default)]
pub(super) struct XdndState {
    pub(super) source: Option<XdndSource>,
    pub(super) target: Option<XdndTarget>,
    pub(super) pending_drop: Option<PendingXdndDrop>,
    pub(super) events: Vec<InputEvent>,
}

pub(super) struct XdndSource {
    target: Option<u32>,
    accepted: bool,
    action: u32,
    dropped: bool,
    types: Vec<u32>,
    data: Vec<(u32, Vec<u8>)>,
    allow_move: bool,
}

pub(super) fn unpack_coords(word: u32) -> (i16, i16) {
    ((word >> 16) as u16 as i16, word as u16 as i16)
}

fn pack_coords(x: i16, y: i16) -> u32 {
    (u32::from(x as u16) << 16) | u32::from(y as u16)
}

fn atom_bytes(atoms: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(atoms.len() * 4);
    for atom in atoms {
        bytes.extend_from_slice(&atom.to_ne_bytes());
    }
    bytes
}

impl App {
    pub(super) fn send_client_message(&self, dest: u32, kind: u32, data: [u32; 5]) {
        let event = xcb_client_message_event_t {
            response_type: XCB_CLIENT_MESSAGE,
            format: 32,
            sequence: 0,
            window: dest,
            type_: kind,
            data,
        };
        unsafe {
            xcb_send_event(
                self.conn,
                0,
                dest,
                0,
                &event as *const xcb_client_message_event_t as *const libc::c_char,
            );
            xcb_flush(self.conn);
        }
    }

    pub(super) fn xdnd_advertise(&self) {
        let version = 5u32.to_ne_bytes();
        unsafe {
            xcb_change_property(
                self.conn,
                XCB_PROP_MODE_REPLACE,
                self.window,
                self.atoms.xdnd_aware,
                XCB_ATOM_ATOM,
                32,
                1,
                version.as_ptr().cast(),
            );
        }
    }

    fn xdnd_send_enter(&self, target: u32, types: &[u32]) {
        let mut data = [self.window, 5u32 << 24, 0, 0, 0];
        if types.len() > 3 {
            data[1] |= 1;
        }
        for (i, atom) in types.iter().take(3).enumerate() {
            data[2 + i] = *atom;
        }
        self.send_client_message(target, self.atoms.xdnd_enter, data);
    }

    fn xdnd_send_position(&self, target: u32, action: u32) {
        let (rx, ry) = (self.pointer_root.0 as i16, self.pointer_root.1 as i16);
        self.send_client_message(
            target,
            self.atoms.xdnd_position,
            [self.window, 0, pack_coords(rx, ry), self.last_time, action],
        );
    }

    fn xdnd_send_leave(&self, target: u32) {
        self.send_client_message(target, self.atoms.xdnd_leave, [self.window, 0, 0, 0, 0]);
    }

    pub(super) fn xdnd_send_finished(&self, source: u32, accepted: bool, action: u32) {
        let data = [
            self.window,
            u32::from(accepted),
            if accepted { action } else { 0 },
            0,
            0,
        ];
        self.send_client_message(source, self.atoms.xdnd_finished, data);
    }

    pub(super) fn xdnd_start(
        &mut self,
        _serial: u32,
        data: Vec<(String, Vec<u8>)>,
        _icon_label: &str,
        _allow_move: bool,
    ) -> bool {
        // XDND exports always use Copy: dropping into a browser or another
        // file manager must never delete the original selection.
        let allow_move = false;
        if data.is_empty() || self.xdnd.source.is_some() {
            return false;
        }
        let mut payload = Vec::with_capacity(data.len());
        for (mime, bytes) in data {
            if mime.is_empty() {
                continue;
            }
            if let Ok(atom) = super::create::intern(self.conn, &mime) {
                payload.push((atom, bytes));
            }
        }
        if payload.is_empty() {
            return false;
        }
        let types: Vec<u32> = payload.iter().map(|(atom, _)| *atom).collect();
        let mut actions = vec![self.atoms.xdnd_action_copy];
        if allow_move {
            actions.push(self.atoms.xdnd_action_move);
        }
        self.write_property(
            self.window,
            self.atoms.xdnd_action_list,
            XCB_ATOM_ATOM,
            32,
            &atom_bytes(&actions),
        );
        if types.len() > 3 {
            self.write_property(
                self.window,
                self.atoms.xdnd_type_list,
                XCB_ATOM_ATOM,
                32,
                &atom_bytes(&types),
            );
        }
        unsafe {
            xcb_set_selection_owner(
                self.conn,
                self.window,
                self.atoms.xdnd_selection,
                self.last_time,
            );
            xcb_flush(self.conn);
        }
        self.xdnd.source = Some(XdndSource {
            target: None,
            accepted: false,
            action: self.atoms.xdnd_action_copy,
            dropped: false,
            types,
            data: payload,
            allow_move,
        });
        self.xdnd_update_source_target();
        true
    }

    pub(super) fn xdnd_source_motion(&mut self) {
        if self
            .xdnd
            .source
            .as_ref()
            .is_some_and(|source| !source.dropped)
        {
            self.xdnd_update_source_target();
        }
    }

    fn xdnd_update_source_target(&mut self) {
        let new_target = self.xdnd_target_at_pointer();
        let old_target = self.xdnd.source.as_ref().and_then(|s| s.target);
        if old_target != new_target {
            if let Some(old) = old_target {
                self.xdnd_send_leave(old);
            }
            if let Some(source) = self.xdnd.source.as_mut() {
                source.target = new_target;
                source.accepted = false;
                source.action = self.atoms.xdnd_action_copy;
            }
            if let Some(new) = new_target {
                let types = self
                    .xdnd
                    .source
                    .as_ref()
                    .map(|s| s.types.clone())
                    .unwrap_or_default();
                self.xdnd_send_enter(new, &types);
            }
        }
        if let Some(target) = new_target {
            self.xdnd_send_position(target, self.atoms.xdnd_action_copy);
        }
    }

    pub(super) fn xdnd_source_release(&mut self) {
        let Some(source) = self.xdnd.source.as_ref() else {
            return;
        };
        if source.dropped {
            return;
        }
        let target = source.target;
        let accepted = source.accepted;
        if let (Some(target), true) = (target, accepted) {
            if let Some(source) = self.xdnd.source.as_mut() {
                source.dropped = true;
            }
            self.send_client_message(
                target,
                self.atoms.xdnd_drop,
                [self.window, 0, self.last_time, 0, 0],
            );
        } else {
            if let Some(target) = target {
                self.xdnd_send_leave(target);
            }
            self.xdnd.source = None;
            unsafe {
                xcb_set_selection_owner(self.conn, 0, self.atoms.xdnd_selection, 0);
                xcb_flush(self.conn);
            }
            self.xdnd
                .events
                .push(InputEvent::DragFinished { moved: false });
        }
    }

    fn xdnd_handle_status(&mut self, e: &xcb_client_message_event_t) {
        let target = e.data[0];
        let Some(source) = self.xdnd.source.as_mut() else {
            return;
        };
        if source.target != Some(target) {
            return;
        }
        let accepted = e.data[1] & 1 != 0;
        source.accepted = accepted;
        if accepted {
            let action = e.data[4];
            if action == self.atoms.xdnd_action_copy || action == self.atoms.xdnd_action_move {
                source.action = action;
            } else {
                source.action = self.atoms.xdnd_action_copy;
            }
        }
    }

    fn xdnd_handle_finished(&mut self, e: &xcb_client_message_event_t) {
        let target = e.data[0];
        let Some(source) = self.xdnd.source.as_ref() else {
            return;
        };
        if source.target.is_some() && source.target != Some(target) {
            return;
        }
        let accepted = e.data[1] & 1 != 0;
        let action = if accepted { e.data[2] } else { 0 };
        let moved = accepted && action == self.atoms.xdnd_action_move && source.allow_move;
        self.xdnd.source = None;
        unsafe {
            xcb_set_selection_owner(self.conn, 0, self.atoms.xdnd_selection, 0);
            xcb_flush(self.conn);
        }
        self.xdnd.events.push(InputEvent::DragFinished { moved });
    }

    pub(super) fn serve_xdnd_selection(&mut self, e: &xcb_selection_request_event_t) {
        let property = if e.property != 0 {
            e.property
        } else {
            e.target
        };
        let source = self.xdnd.source.as_ref();
        let served = if let Some(source) = source {
            if e.target == self.atoms.targets {
                let types: Vec<u32> = source.data.iter().map(|(atom, _)| *atom).collect();
                self.write_property(
                    e.requestor,
                    property,
                    XCB_ATOM_ATOM,
                    32,
                    &atom_bytes(&types),
                );
                true
            } else if let Some(data) = source
                .data
                .iter()
                .find(|(atom, _)| *atom == e.target)
                .map(|(_, data)| data.clone())
            {
                self.write_property(e.requestor, property, e.target, 8, &data);
                true
            } else {
                false
            }
        } else {
            false
        };
        let notify = xcb_selection_notify_event_t {
            response_type: XCB_SELECTION_NOTIFY,
            pad0: 0,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: if served { property } else { 0 },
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

    pub(super) fn handle_xdnd_message(&mut self, e: &xcb_client_message_event_t) -> bool {
        if e.type_ == self.atoms.xdnd_enter {
            self.xdnd_handle_enter(e);
        } else if e.type_ == self.atoms.xdnd_position {
            self.xdnd_handle_position(e);
        } else if e.type_ == self.atoms.xdnd_status {
            self.xdnd_handle_status(e);
        } else if e.type_ == self.atoms.xdnd_drop {
            self.xdnd_handle_drop(e);
        } else if e.type_ == self.atoms.xdnd_finished {
            self.xdnd_handle_finished(e);
        } else if e.type_ == self.atoms.xdnd_leave {
            self.xdnd_handle_leave(e);
        } else {
            return false;
        }
        true
    }
}
