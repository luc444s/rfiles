use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1;

impl Dispatch<WpCursorShapeManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpCursorShapeManagerV1,
        _: <WpCursorShapeManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpCursorShapeDeviceV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpCursorShapeDeviceV1,
        _: <WpCursorShapeDeviceV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

use super::*;

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = event
        {
            if c.contains(wl_seat::Capability::Pointer) {
                if state.pointer_proxy.is_none() {
                    let pointer = seat.get_pointer(q, ());
                    if let Some(manager) = state.globals.cursor_shape_manager.as_ref() {
                        state.cursor_shape_device = Some(manager.get_pointer(&pointer, q, ()));
                    }
                    state.pointer_proxy = Some(pointer);
                }
            } else if let Some(pointer) = state.pointer_proxy.take() {
                if let Some(device) = state.cursor_shape_device.take() {
                    device.destroy();
                }
                pointer.release();
            }
            if c.contains(wl_seat::Capability::Keyboard) {
                if state.keyboard_proxy.is_none() {
                    state.keyboard_proxy = Some(seat.get_keyboard(q, ()));
                }
            } else if let Some(keyboard) = state.keyboard_proxy.take() {
                keyboard.release();
            }
            if c.contains(wl_seat::Capability::Touch) {
                if state.touch_proxy.is_none() {
                    state.touch_proxy = Some(seat.get_touch(q, ()));
                }
            } else if let Some(touch) = state.touch_proxy.take() {
                if state.touch_contact.take().is_some() {
                    state.touch_events.push(TouchEvent::Cancel);
                }
                touch.release();
            }
        }
    }
}
impl Dispatch<wl_touch::WlTouch, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_touch::Event::Down {
                serial,
                surface,
                id,
                x,
                y,
                ..
            } => {
                state.last_serial = Some(serial);
                if state.touch_contact.is_none() {
                    state.touch_contact = Some((id, surface.clone()));
                    state.touch_events.push(TouchEvent::Down {
                        serial,
                        surface,
                        x,
                        y,
                    });
                }
            }
            wl_touch::Event::Motion { id, x, y, .. } => {
                if let Some((active, surface)) = &state.touch_contact {
                    if *active == id {
                        state.touch_events.push(TouchEvent::Motion {
                            surface: surface.clone(),
                            x,
                            y,
                        });
                    }
                }
            }
            wl_touch::Event::Up { id, .. } => {
                if state
                    .touch_contact
                    .as_ref()
                    .is_some_and(|(active, _)| *active == id)
                {
                    state.touch_contact = None;
                    state.touch_events.push(TouchEvent::Up);
                }
            }
            wl_touch::Event::Cancel => {
                let had_contact = state.touch_contact.take().is_some();
                if had_contact {
                    state.touch_events.push(TouchEvent::Cancel);
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(key_state),
                ..
            } => {
                state.last_serial = Some(serial);
                let mods = state.modifiers;
                let locked = state.locked_modifiers;
                state.keys.push(KeyEvent {
                    code: key,
                    pressed: key_state == wl_keyboard::KeyState::Pressed,
                    ctrl: mods & 4 != 0,
                    shift: mods & 1 != 0,
                    alt: mods & 8 != 0,
                    caps: locked & 2 != 0,
                });
            }
            wl_keyboard::Event::Enter { serial, .. } => {
                state.last_serial = Some(serial);
            }
            wl_keyboard::Event::Modifiers { mods_depressed, mods_locked, .. } => {
                state.modifiers = mods_depressed;
                state.locked_modifiers = mods_locked;
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                state.pointer_enter_serial = Some(serial);
                state.last_serial = Some(serial);
                if let Some(device) = state.cursor_shape_device.as_ref() {
                    device.set_shape(
                        serial,
                        if state.text_cursor {
                            wp_cursor_shape_device_v1::Shape::Text
                        } else {
                            wp_cursor_shape_device_v1::Shape::Default
                        },
                    );
                }
                state.pointer_offset = state
                    .independent_surface
                    .as_ref()
                    .filter(|(child, _)| *child == surface)
                    .map(|(_, r)| (f64::from(r.x), f64::from(r.y)))
                    .unwrap_or((0.0, 0.0));
                state.pointer = (
                    surface_x + state.pointer_offset.0,
                    surface_y + state.pointer_offset.1,
                );
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.pointer = (
                    surface_x + state.pointer_offset.0,
                    surface_y + state.pointer_offset.1,
                );
                state.motions.push(state.pointer);
            }
            wl_pointer::Event::Leave { .. } => {
                state.pointer_enter_serial = None;
                state.pointer_offset = (0.0, 0.0);
                state.pointer_left = true;
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => state.scrolls.push(value),
            wl_pointer::Event::Button {
                serial,
                button: 0x110,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => {
                state.last_serial = Some(serial);
                state
                    .presses
                    .push((serial, state.pointer.0, state.pointer.1));
            }
            wl_pointer::Event::Button {
                button: 0x110,
                state: WEnum::Value(wl_pointer::ButtonState::Released),
                ..
            } => state.releases.push(state.pointer),
            wl_pointer::Event::Button {
                serial,
                button: 0x111,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => {
                state.last_serial = Some(serial);
                state.right_presses.push((state.pointer.0, state.pointer.1));
            }
            _ => {}
        }
    }
}

impl App {
    /// Request the compositor's I-beam text cursor when the pointer hovers a
    /// text field, or the default arrow otherwise.
    pub fn set_text_cursor(&mut self, text: bool) {
        if self.state.text_cursor == text {
            return;
        }
        self.state.text_cursor = text;
        if let (Some(serial), Some(device)) = (
            self.state.pointer_enter_serial,
            self.state.cursor_shape_device.as_ref(),
        ) {
            device.set_shape(
                serial,
                if text {
                    wp_cursor_shape_device_v1::Shape::Text
                } else {
                    wp_cursor_shape_device_v1::Shape::Default
                },
            );
        }
    }

    pub(super) fn touch_position(
        &self,
        surface: &wl_surface::WlSurface,
        x: f64,
        y: f64,
    ) -> Option<(f64, f64)> {
        let origin = if surface == &self.surface {
            (0, 0)
        } else if let Some((_, rect)) = self
            .state
            .independent_surface
            .as_ref()
            .filter(|(s, _)| s == surface)
        {
            (rect.x, rect.y)
        } else if let Some(card) = self
            .solid_cards
            .iter()
            .find(|card| &card.surface == surface)
        {
            (card.rect.x, card.rect.y)
        } else if let Some(rect) = self.solid_cards.iter().find_map(|card| {
            card.corners.iter().enumerate().find_map(|(index, plane)| {
                plane
                    .as_ref()
                    .filter(|plane| &plane.surface == surface)
                    .map(|_| card.corner_bounds(index))
            })
        }) {
            (rect.x, rect.y)
        } else if let Some(hybrid) = &self.hybrid {
            let planes = [
                hybrid.title.as_ref(),
                hybrid.text.as_ref(),
                hybrid.overlay.as_ref(),
                hybrid.ghost.as_ref(),
            ];
            if let Some(plane) = planes
                .into_iter()
                .flatten()
                .find(|plane| &plane.surface == surface)
            {
                (plane.bounds.x, plane.bounds.y)
            } else {
                let plane = hybrid
                    .panels
                    .iter()
                    .flatten()
                    .find(|plane| &plane.surface == surface)?;
                (plane.bounds.x, plane.bounds.y)
            }
        } else {
            return None;
        };
        Some((x + f64::from(origin.0), y + f64::from(origin.1)))
    }

    /// Wake `run_state` once at this instant, invoking its wake callback.
    /// `None` cancels the pending deadline. No timer runs when unset.
    pub fn set_wake_deadline(&mut self, deadline: Option<Instant>) {
        self.wake_deadline = deadline;
    }
    pub(super) fn wait_for_events(
        &mut self,
        wake_fd: Option<RawFd>,
        wake: &mut impl FnMut(&mut Self),
    ) -> Result<()> {
        self.queue.flush()?;
        if self.queue.dispatch_pending(&mut self.state)? > 0 {
            return Ok(());
        }
        let drop_fd = self.drop_reader.as_ref().map(|stream| stream.as_raw_fd());
        if let Some(guard) = self.queue.prepare_read() {
            if wake_fd.is_none()
                && drop_fd.is_none()
                && self.wake_deadline.is_none()
                && self.idle_release_deadline.is_none()
                && self.resize.deadline().is_none()
            {
                guard.read()?;
            } else {
                let wl_fd = guard.connection_fd().as_raw_fd();
                loop {
                    let mut fds = [
                        libc::pollfd {
                            fd: wl_fd,
                            events: libc::POLLIN,
                            revents: 0,
                        },
                        libc::pollfd {
                            fd: wake_fd.unwrap_or(-1),
                            events: libc::POLLIN,
                            revents: 0,
                        },
                        libc::pollfd {
                            fd: drop_fd.unwrap_or(-1),
                            events: libc::POLLIN,
                            revents: 0,
                        },
                    ];
                    let count = if drop_fd.is_some() { 3 } else { 2 };
                    // SAFETY: fds is a valid poll array; entries with fd -1 are ignored by poll.
                    let next_deadline = [self.wake_deadline, self.idle_release_deadline, self.resize.deadline()]
                        .into_iter()
                        .flatten()
                        .min();
                    let timeout = next_deadline.map_or(-1, |deadline| {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            0
                        } else {
                            remaining
                                .as_millis()
                                .saturating_add(1)
                                .min(i32::MAX as u128) as i32
                        }
                    });
                    let ready = unsafe { libc::poll(fds.as_mut_ptr(), count, timeout) };
                    if ready < 0 {
                        let error = std::io::Error::last_os_error();
                        if error.kind() == std::io::ErrorKind::Interrupted {
                            continue;
                        }
                        return Err(error.into());
                    }
                    if ready == 0 {
                        let now = Instant::now();
                        let wake_due = self.wake_deadline.is_some_and(|deadline| now >= deadline);
                        if wake_due {
                            self.wake_deadline = None;
                        }
                        let release_due = self
                            .idle_release_deadline
                            .is_some_and(|deadline| now >= deadline);
                        if release_due {
                            self.idle_release_deadline = None;
                            self.release_idle_buffers();
                        }
                        drop(guard);
                        if wake_due || release_due {
                            wake(self);
                        }
                        return Ok(());
                    }
                    if let Some(fd) = drop_fd {
                        let index = if wake_fd.is_some() { 2 } else { 1 };
                        if fds[index].revents & libc::POLLIN != 0 {
                            drain_fd(fd);
                            drop(guard);
                            return Ok(());
                        }
                    }
                    if let Some(_fd) = wake_fd {
                        if fds[1].revents & libc::POLLIN != 0 {
                            drop(guard);
                            wake(self);
                            return Ok(());
                        }
                    }
                    if fds[0].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
                        guard.read()?;
                        break;
                    }
                }
            }
        } else {
            self.queue.dispatch_pending(&mut self.state)?;
            self.queue.blocking_dispatch(&mut self.state)?;
            return Ok(());
        }
        self.queue.dispatch_pending(&mut self.state)?;
        Ok(())
    }
    /// Event-driven custom painter loop. The Wayland queue remains blocked in
    /// `poll` while idle; `wake_fd` can wake it for a completed on-demand worker.
    /// The callback receives every input event, wake readiness and paint region.
    pub fn run_state<S, E, W, P>(
        mut self,
        state: &mut S,
        wake_fd: Option<RawFd>,
        mut on_event: E,
        mut on_wake: W,
        mut paint: P,
    ) -> Result<()>
    where
        E: FnMut(&mut S, InputEvent, &mut Self),
        W: FnMut(&mut S, &mut Self),
        P: FnMut(&mut S, &mut Canvas<'_>, Rect, u32),
    {
        let mut diagnostics_printed = false;
        while !self.state.close {
            self.decoration_updated();
            let drops = take_pending_drops(&mut self.state);
            for drop in drops {
                let text = String::from_utf8_lossy(&drop.data).into_owned();
                on_event(
                    state,
                    InputEvent::DropData {
                        x: drop.x,
                        y: drop.y,
                        text,
                        moved: drop.moved,
                    },
                    &mut self,
                );
            }
            if let Some((x, y, accepts)) = self.state.drag_enter_event.take() {
                on_event(state, InputEvent::DragEnter { x, y, accepts }, &mut self);
            }
            if let Some((x, y)) = self.state.drag_move_event.take() {
                on_event(state, InputEvent::DragMove { x, y }, &mut self);
            }
            if std::mem::take(&mut self.state.drag_leave_event) {
                on_event(state, InputEvent::DragLeave, &mut self);
            }
            if let Some(moved) = self.state.source_finished_event.take() {
                on_event(state, InputEvent::DragFinished { moved }, &mut self);
            }
            if let Some((w, h)) = self.state.size.take() {
                if (w, h) != (self.width, self.height) {
                    self.width = w;
                    self.height = h;
                    self.dirty.layout(self.bounds());
                    if let Some(hybrid) = &mut self.hybrid {
                        hybrid.title_dirty = true;
                        hybrid.text_dirty = true;
                    }
                    self.resize.observe((w, h), Instant::now());
                }
            }
            if let Some((width, height)) = self.resize.take_ready(Instant::now()) {
                on_event(state, InputEvent::Resize { width, height }, &mut self);
            }
            let released = std::mem::take(&mut self.state.released);
            for &id in &released {
                self.release_slot(id);
            }
            self.state.released = released;
            self.state.released.clear();
            std::mem::swap(&mut self.state.presses, &mut self.press_scratch);
            for i in 0..self.press_scratch.len() {
                let (serial, x, y) = self.press_scratch[i];
                if !self.handle_press(serial, x, y) {
                    let mods = self.state.modifiers;
                    on_event(
                        state,
                        InputEvent::PointerDown {
                            serial,
                            x,
                            y,
                            ctrl: mods & 4 != 0,
                            shift: mods & 1 != 0,
                            alt: mods & 8 != 0,
                        },
                        &mut self,
                    );
                }
            }
            self.press_scratch.clear();
            std::mem::swap(&mut self.state.presses, &mut self.press_scratch);
            std::mem::swap(&mut self.state.right_presses, &mut self.right_scratch);
            for i in 0..self.right_scratch.len() {
                let (x, y) = self.right_scratch[i];
                on_event(state, InputEvent::PointerRight { x, y }, &mut self);
            }
            self.right_scratch.clear();
            std::mem::swap(&mut self.state.right_presses, &mut self.right_scratch);
            std::mem::swap(&mut self.state.motions, &mut self.motion_scratch);
            for i in 0..self.motion_scratch.len() {
                let (x, y) = self.motion_scratch[i];
                let mods = self.state.modifiers;
                on_event(
                    state,
                    InputEvent::PointerMove {
                        x,
                        y,
                        ctrl: mods & 4 != 0,
                        shift: mods & 1 != 0,
                        alt: mods & 8 != 0,
                    },
                    &mut self,
                );
            }
            self.motion_scratch.clear();
            std::mem::swap(&mut self.state.motions, &mut self.motion_scratch);
            std::mem::swap(&mut self.state.scrolls, &mut self.scroll_scratch);
            let scroll_ctrl = self.state.modifiers & 4 != 0;
            for i in 0..self.scroll_scratch.len() {
                let dy = self.scroll_scratch[i];
                let x = self.state.pointer.0;
                let y = self.state.pointer.1;
                on_event(
                    state,
                    InputEvent::Scroll {
                        x,
                        y,
                        dy,
                        ctrl: scroll_ctrl,
                    },
                    &mut self,
                );
            }
            self.scroll_scratch.clear();
            std::mem::swap(&mut self.state.right_presses, &mut self.right_scratch);
            for i in 0..self.right_scratch.len() {
                let (x, y) = self.right_scratch[i];
                on_event(state, InputEvent::PointerRight { x, y }, &mut self);
            }
            self.right_scratch.clear();
            std::mem::swap(&mut self.state.right_presses, &mut self.right_scratch);
            std::mem::swap(&mut self.state.motions, &mut self.motion_scratch);
            for i in 0..self.motion_scratch.len() {
                let (x, y) = self.motion_scratch[i];
                let mods = self.state.modifiers;
                on_event(
                    state,
                    InputEvent::PointerMove {
                        x,
                        y,
                        ctrl: mods & 4 != 0,
                        shift: mods & 1 != 0,
                        alt: mods & 8 != 0,
                    },
                    &mut self,
                );
            }
            self.motion_scratch.clear();
            std::mem::swap(&mut self.state.motions, &mut self.motion_scratch);
            std::mem::swap(&mut self.state.scrolls, &mut self.scroll_scratch);
            let releases = std::mem::take(&mut self.state.releases);
            for (x, y) in releases {
                let mods = self.state.modifiers;
                on_event(
                    state,
                    InputEvent::PointerUp {
                        x,
                        y,
                        ctrl: mods & 4 != 0,
                        shift: mods & 1 != 0,
                        alt: mods & 8 != 0,
                    },
                    &mut self,
                );
            }
            self.state.releases.clear();
            if std::mem::take(&mut self.state.pointer_left) {
                on_event(state, InputEvent::PointerLeave, &mut self);
            }
            std::mem::swap(&mut self.state.touch_events, &mut self.touch_scratch);
            for i in 0..self.touch_scratch.len() {
                match self.touch_scratch[i].clone() {
                    TouchEvent::Down {
                        serial,
                        surface,
                        x,
                        y,
                    } => {
                        if let Some((x, y)) = self.touch_position(&surface, x, y) {
                            if !self.handle_press(serial, x, y) {
                                on_event(state, InputEvent::TouchDown { serial, x, y }, &mut self);
                            }
                        }
                    }
                    TouchEvent::Motion { surface, x, y } => {
                        if let Some((x, y)) = self.touch_position(&surface, x, y) {
                            on_event(state, InputEvent::TouchMove { x, y }, &mut self);
                        }
                    }
                    TouchEvent::Up => on_event(state, InputEvent::TouchUp, &mut self),
                    TouchEvent::Cancel => on_event(state, InputEvent::TouchCancel, &mut self),
                }
            }
            self.touch_scratch.clear();
            std::mem::swap(&mut self.state.touch_events, &mut self.touch_scratch);
            std::mem::swap(&mut self.state.keys, &mut self.key_scratch);
            for i in 0..self.key_scratch.len() {
                let key = self.key_scratch[i];
                on_event(
                    state,
                    InputEvent::Key {
                        code: key.code,
                        pressed: key.pressed,
                        ctrl: key.ctrl,
                        shift: key.shift,
                        alt: key.alt,
                        caps: key.caps,
                    },
                    &mut self,
                );
            }
            self.key_scratch.clear();
            std::mem::swap(&mut self.state.keys, &mut self.key_scratch);
            if self.state.close {
                break;
            }
            let mut painted = |canvas: &mut Canvas<'_>, region: Rect, scale: u32| {
                paint(state, canvas, region, scale);
            };
            if !self.resize.blocks_render() && self.render_custom(&mut painted)? {
                self.note_frame();
            }
            if !diagnostics_printed && std::env::var_os("RGUI_DIAGNOSTICS").is_some() {
                self.print_render_diagnostics();
                diagnostics_printed = true;
            }
            self.wait_for_events(wake_fd, &mut |app| on_wake(state, app))?;
        }
        Ok(())
    }
    pub fn run(mut self, mut on_click: impl FnMut(&mut Self, f64, f64)) -> Result<()> {
        while !self.state.close {
            self.decoration_updated();
            if let Some((w, h)) = self.state.size.take() {
                if (w, h) != (self.width, self.height) {
                    self.width = w;
                    self.height = h;
                    self.dirty.layout(self.bounds());
                    if let Some(hybrid) = &mut self.hybrid {
                        hybrid.title_dirty = true;
                        hybrid.text_dirty = true;
                    }
                }
            }
            let released = std::mem::take(&mut self.state.released);
            for &id in &released {
                self.release_slot(id);
            }
            self.state.released = released;
            self.state.released.clear();
            std::mem::swap(&mut self.state.presses, &mut self.press_scratch);
            for i in 0..self.press_scratch.len() {
                let (serial, x, y) = self.press_scratch[i];
                if !self.handle_press(serial, x, y) {
                    on_click(&mut self, x, y);
                }
            }
            self.press_scratch.clear();
            std::mem::swap(&mut self.state.presses, &mut self.press_scratch);
            std::mem::swap(&mut self.state.touch_events, &mut self.touch_scratch);
            for i in 0..self.touch_scratch.len() {
                if let TouchEvent::Down {
                    serial,
                    surface,
                    x,
                    y,
                } = self.touch_scratch[i].clone()
                {
                    if let Some((x, y)) = self.touch_position(&surface, x, y) {
                        if !self.handle_press(serial, x, y) {
                            on_click(&mut self, x, y);
                        }
                    }
                }
            }
            self.touch_scratch.clear();
            std::mem::swap(&mut self.state.touch_events, &mut self.touch_scratch);
            if self.state.close {
                break;
            }
            self.render()?;
            self.queue.blocking_dispatch(&mut self.state)?;
        }
        Ok(())
    }
}
