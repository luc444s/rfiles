use super::*;

impl App {
    pub(super) fn sync(&mut self) {
        unsafe {
            xcb_flush(self.conn);
            let cookie = xcb_get_input_focus(self.conn);
            let mut err: *mut xcb_generic_error_t = std::ptr::null_mut();
            let reply = xcb_get_input_focus_reply(self.conn, cookie, &mut err);
            if !reply.is_null() {
                libc::free(reply as *mut c_void);
            }
            if !err.is_null() {
                libc::free(err as *mut c_void);
            }
        }
    }

    fn handle_event(&mut self, ty: u8, ev: *mut xcb_generic_event_t) {
        match ty {
            XCB_EXPOSE => {
                let e = unsafe { &*(ev as *const xcb_expose_event_t) };
                if e.window == self.window {
                    let rect = Rect::new(
                        i32::from(e.x),
                        i32::from(e.y),
                        u32::from(e.width),
                        u32::from(e.height),
                    )
                    .intersect(self.bounds());
                    if rect.w > 0 && rect.h > 0 {
                        self.dirty.content(rect);
                    }
                }
            }
            XCB_CONFIGURE_NOTIFY => {
                let e = unsafe { &*(ev as *const xcb_configure_notify_event_t) };
                if e.window == self.window {
                    let width = u32::from(e.width);
                    let height = u32::from(e.height);
                    if width > 0 && height > 0 && (width != self.width || height != self.height) {
                        self.width = width;
                        self.height = height;
                        self.dirty.layout(self.bounds());
                        self.resize_event = Some((width, height));
                    }
                }
            }
            XCB_BUTTON_PRESS => {
                let e = unsafe { &*(ev as *const xcb_button_press_event_t) };
                let x = f64::from(e.event_x);
                let y = f64::from(e.event_y);
                self.pointer = (x, y);
                self.pointer_root = (i32::from(e.root_x), i32::from(e.root_y));
                self.last_time = e.time;
                self.modifiers = u32::from(e.state);
                match e.detail {
                    1 => {
                        if !self.handle_borderless_press(x, y, e.root_x, e.root_y, e.detail) {
                            self.presses.push((u32::from(e.sequence), x, y));
                        }
                    }
                    3 => self.right_presses.push((x, y)),
                    4 => self.scrolls.push(-1.0),
                    5 => self.scrolls.push(1.0),
                    _ => {}
                }
            }
            XCB_BUTTON_RELEASE => {
                let e = unsafe { &*(ev as *const xcb_button_press_event_t) };
                let x = f64::from(e.event_x);
                let y = f64::from(e.event_y);
                self.pointer = (x, y);
                self.pointer_root = (i32::from(e.root_x), i32::from(e.root_y));
                self.last_time = e.time;
                self.modifiers = u32::from(e.state);
                if self.xdnd.source.is_some() {
                    self.xdnd_source_release();
                    return;
                }
                if e.detail == 1 {
                    self.releases.push((x, y));
                }
            }
            XCB_MOTION_NOTIFY => {
                let e = unsafe { &*(ev as *const xcb_motion_notify_event_t) };
                let x = f64::from(e.event_x);
                let y = f64::from(e.event_y);
                self.pointer = (x, y);
                self.pointer_root = (i32::from(e.root_x), i32::from(e.root_y));
                self.last_time = e.time;
                self.modifiers = u32::from(e.state);
                if self.xdnd.source.is_some() {
                    self.xdnd_source_motion();
                    return;
                }
                self.motions.push((x, y));
            }
            XCB_ENTER_NOTIFY => {
                let e = unsafe { &*(ev as *const xcb_enter_notify_event_t) };
                self.pointer = (f64::from(e.event_x), f64::from(e.event_y));
                self.pointer_root = (i32::from(e.root_x), i32::from(e.root_y));
                self.last_time = e.time;
                self.modifiers = u32::from(e.state);
            }
            XCB_LEAVE_NOTIFY => {
                let e = unsafe { &*(ev as *const xcb_enter_notify_event_t) };
                self.pointer_root = (i32::from(e.root_x), i32::from(e.root_y));
                self.last_time = e.time;
                self.modifiers = u32::from(e.state);
                self.pointer_left = true;
            }
            XCB_KEY_PRESS | XCB_KEY_RELEASE => {
                let e = unsafe { &*(ev as *const xcb_key_press_event_t) };
                let state = u32::from(e.state);
                self.last_time = e.time;
                self.modifiers = state;
                self.keys.push(KeyEvent {
                    code: u32::from(e.detail.saturating_sub(self.min_keycode)),
                    pressed: ty == XCB_KEY_PRESS,
                    ctrl: state & 4 != 0,
                    shift: state & 1 != 0,
                    alt: state & 8 != 0,
                    caps: state & 2 != 0,
                });
            }
            XCB_CLIENT_MESSAGE => {
                let e = unsafe { &*(ev as *const xcb_client_message_event_t) };
                if self.handle_xdnd_message(e) {
                    return;
                }
                if e.window == self.window
                    && e.type_ == self.atoms.wm_protocols
                    && e.data[0] == self.atoms.wm_delete
                {
                    self.close = true;
                }
            }
            XCB_SELECTION_REQUEST => {
                let e = unsafe { &*(ev as *const xcb_selection_request_event_t) };
                self.handle_selection_request(e);
            }
            XCB_SELECTION_CLEAR => {
                let e = unsafe { &*(ev as *const xcb_selection_clear_event_t) };
                self.handle_selection_clear(e);
            }
            XCB_SELECTION_NOTIFY => {
                let e = unsafe { &*(ev as *const xcb_selection_notify_event_t) };
                self.handle_selection_notify(e);
            }
            XCB_DESTROY_NOTIFY => {
                let e = unsafe { &*(ev as *const xcb_destroy_notify_event_t) };
                if e.window == self.window {
                    self.close = true;
                }
            }
            _ => {
                if let Some(shm) = self.shm {
                    if ty == shm.first_event.wrapping_add(XCB_SHM_COMPLETION) {
                        let e = unsafe { &*(ev as *const xcb_shm_completion_event_t) };
                        let seg = e.shmseg;
                        for slot in &mut self.slots {
                            if let Backing::Shm { seg: slot_seg, .. } = &slot.backing {
                                if *slot_seg == seg {
                                    slot.busy = false;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn pump_events(&mut self) -> Result<bool> {
        let mut handled = false;
        loop {
            let mut ev = self.pending_events.pop().unwrap_or(std::ptr::null_mut());
            if ev.is_null() {
                ev = unsafe { xcb_poll_for_queued_event(self.conn) };
            }
            if ev.is_null() {
                ev = unsafe { xcb_poll_for_event(self.conn) };
            }
            if ev.is_null() {
                if unsafe { xcb_connection_has_error(self.conn) } != 0 {
                    self.close = true;
                    return Err("X11 connection lost".into());
                }
                break;
            }
            handled = true;
            let ty = unsafe { (*ev).response_type & 0x7f };
            self.handle_event(ty, ev);
            unsafe {
                libc::free(ev as *mut c_void);
            }
            if self.close {
                break;
            }
        }
        Ok(handled)
    }

    /// Request the I-beam text cursor over text fields, or the default arrow.
    /// X11 cursor shapes are left to the window manager/theme; accepted for
    /// API compatibility.
    pub fn set_text_cursor(&mut self, _text: bool) {}

    pub fn set_wake_deadline(&mut self, deadline: Option<Instant>) {
        self.wake_deadline = deadline;
    }

    pub(super) fn wait_for_events(
        &mut self,
        wake_fd: Option<RawFd>,
        wake: &mut impl FnMut(&mut Self),
    ) -> Result<()> {
        unsafe {
            xcb_flush(self.conn);
        }
        // Synchronous setup/CPU-fallback calls can already have read events
        // into libxcb's internal queue. Process them before sleeping on the fd.
        if self.pump_events()? {
            return Ok(());
        }
        let xfd = unsafe { xcb_get_file_descriptor(self.conn) };
        loop {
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
            let mut fds = [
                libc::pollfd {
                    fd: xfd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake_fd.unwrap_or(-1),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            let count = if wake_fd.is_some() { 2 } else { 1 };
            // SAFETY: fds is a valid poll array; entries with fd -1 are ignored.
            let ready = unsafe { libc::poll(fds.as_mut_ptr(), count, timeout) };
            if ready < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err.into());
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
                if wake_due || release_due {
                    wake(self);
                }
                return Ok(());
            }
            if wake_fd.is_some() && fds[1].revents & (libc::POLLIN | libc::POLLHUP) != 0 {
                wake(self);
                return Ok(());
            }
            if fds[0].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
                return Ok(());
            }
        }
    }
}
