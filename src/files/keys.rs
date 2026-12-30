use super::*;

impl Files {
    pub(crate) fn handle_key_event(
        &mut self,
        app: &mut App,
        code: u32,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
        caps: bool,
    ) {
        self.caps_lock = caps;
        if code == 57 && self.handle_space_key_event(app, pressed, ctrl, shift, alt) {
            return;
        }
        if pressed {
            self.handle_key(app, code, ctrl, shift, alt);
            if self.key_repeatable(code, ctrl) {
                let next_due = Instant::now()
                    + Duration::from_millis(crate::key_repeat::REPEAT_DELAY_MS);
                self.held_key = Some(HeldKey {
                    code,
                    ctrl,
                    shift,
                    alt,
                    next_due,
                });
                self.arm_key_wake(app);
            } else if self.held_key.is_some_and(|held| held.code == code) {
                self.held_key = None;
                self.arm_key_wake(app);
            }
        } else if self.held_key.is_some_and(|held| held.code == code) {
            self.held_key = None;
            self.arm_key_wake(app);
        }
    }
    pub(super) fn key_repeatable(&self, code: u32, ctrl: bool) -> bool {
        // Creating a window or folder is a one-shot action, even if the key
        // remains held (or its release is lost when the new window takes focus).
        // Delete is one-shot too: its confirmation window takes keyboard focus.
        !(ctrl && code == 49)
            && !matches!(code, 1 | 29 | 42 | 54 | 56 | 97 | 100 | 111 | 125 | 126)
    }
    pub(crate) fn arm_key_wake(&self, app: &mut App) {
        let mut deadline = self.held_key.map(|held| held.next_due);
        if let Some(due) = self.notice_deadline {
            deadline = Some(deadline.map_or(due, |current| current.min(due)));
        }
        if let Some(due) = self.error_deadline {
            deadline = Some(deadline.map_or(due, |current| current.min(due)));
        }
        if let Some(due) = self.space_release_due {
            deadline = Some(deadline.map_or(due, |current| current.min(due)));
        }
        if let Some(due) = self.scrollbar_visible_until {
            deadline = Some(deadline.map_or(due, |current| current.min(due)));
        }
        if let Some(gesture) = &self.touch {
            if !gesture.long_pressed
                && !gesture.scrolling
                && !gesture.activated
                && self.menu.is_none()
                && self.dialog.is_none()
                && self.settings.is_none()
            {
                let touch_deadline = gesture.started + Duration::from_millis(600);
                deadline = Some(deadline.map_or(touch_deadline, |due| due.min(touch_deadline)));
            }
        }
        app.set_wake_deadline(deadline);
    }
    pub(super) fn show_scrollbar(&mut self, app: &mut App) {
        let now = Instant::now();
        let was_visible = self
            .scrollbar_visible_until
            .is_some_and(|deadline| deadline > now);
        self.scrollbar_visible_until = Some(now + Duration::from_millis(1200));
        if !was_visible {
            app.request_repaint(self.layout.list);
        }
        self.arm_key_wake(app);
    }

    pub(crate) fn handle_scrollbar_timeout(&mut self, app: &mut App) {
        let Some(deadline) = self.scrollbar_visible_until else {
            return;
        };
        let now = Instant::now();
        if self.scrollbar_drag.is_some() {
            self.scrollbar_visible_until = Some(now + Duration::from_millis(1200));
            self.arm_key_wake(app);
            return;
        }
        if now >= deadline {
            self.scrollbar_visible_until = None;
            self.arm_key_wake(app);
            app.request_repaint(self.layout.list);
        } else {
            self.arm_key_wake(app);
        }
    }

    pub(crate) fn handle_key_repeat_timeout(&mut self, app: &mut App) {
        if self.pending_confirm.is_some() {
            return;
        }
        let Some(held) = self.held_key else {
            return;
        };
        let now = Instant::now();
        if held.next_due > now {
            self.arm_key_wake(app);
            return;
        }
        self.handle_key(app, held.code, held.ctrl, held.shift, held.alt);
        if let Some(current) = self.held_key.as_mut() {
            if current.code == held.code {
                let rate = self.key_repeat_rate.max(1) as u64;
                current.next_due = Instant::now() + Duration::from_millis((1000 / rate).max(1));
            }
        }
        self.arm_key_wake(app);
    }
}
