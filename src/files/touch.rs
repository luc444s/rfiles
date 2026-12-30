use super::*;

impl Files {
    pub(crate) fn handle_touch_down(&mut self, app: &mut App, serial: u32, x: f64, y: f64) {
        let started = Instant::now();
        self.touch = Some(TouchGesture {
            start: (x, y),
            last: (x, y),
            serial,
            started,
            scrolling: false,
            activated: false,
            long_pressed: false,
        });
        if self.begin_scrollbar_drag(app, x, y) {
            return;
        }
        self.arm_key_wake(app);
    }

    pub(crate) fn handle_touch_move(&mut self, app: &mut App, x: f64, y: f64) {
        if self.scrollbar_drag.is_some() {
            self.update_scrollbar_drag(app, y);
            return;
        }
        let in_settings = self.settings.is_some();
        let rows = if in_settings {
            crate::settings::modal_rect(&self.layout)
        } else {
            view::viewport(&self.layout, self.active_view_mode())
        };
        let Some(gesture) = self.touch.as_mut() else { return };
        if gesture.long_pressed {
            return;
        }
        let motion = gesture.advance(x, y, rows);
        let on_rows = rows.contains(gesture.start.0, gesture.start.1);
        let serial = gesture.serial;
        let start = gesture.start;
        let activated = gesture.activated;
        match motion {
            TouchMotion::Scroll(delta) => {
                self.drag = None;
                self.last_click = None;
                self.clear_ghost(app);
                if in_settings {
                    self.scroll_settings_by(app, delta);
                } else {
                    self.scroll_by(delta, app);
                }
            }
            TouchMotion::Move => {
                if in_settings {
                    return;
                }
                if !activated {
                    self.touch.as_mut().unwrap().activated = true;
                    if on_rows {
                        self.handle_click(app, serial, start.0, start.1, false, false);
                    }
                }
                if on_rows {
                    self.handle_pointer_move(app, x, y, false);
                }
            }
            TouchMotion::Wait => {}
        }
    }

    pub(crate) fn handle_touch_up(&mut self, app: &mut App) {
        if self.scrollbar_drag.take().is_some() {
            self.touch = None;
            self.show_scrollbar(app);
            return;
        }
        // An Up can arrive in the same Wayland batch as the timer expiry.
        if self.touch.as_ref().is_some_and(TouchGesture::should_long_press) {
            self.handle_touch_timeout(app);
        }
        if let Some(gesture) = self.touch.take() {
            if gesture.long_pressed || gesture.scrolling {
                return;
            }
            if !gesture.activated {
                self.handle_click(app, gesture.serial, gesture.last.0, gesture.last.1, false, false);
            }
            if !gesture.activated || view::viewport(&self.layout, self.active_view_mode()).contains(gesture.start.0, gesture.start.1) {
                self.handle_pointer_up(app, gesture.last.0, gesture.last.1, false);
            }
        }
    }

    pub(crate) fn handle_touch_cancel(&mut self, app: &mut App) {
        self.touch = None;
        self.scrollbar_drag = None;
        self.arm_key_wake(app);
        self.drag = None;
        self.clear_ghost(app);
        self.request_drag_repaint(app);
    }

    pub(crate) fn handle_touch_timeout(&mut self, app: &mut App) {
        if let Some(gesture) = self.touch.as_mut() {
            if gesture.should_long_press() {
                gesture.long_pressed = true;
                let (x, y) = gesture.last;
                self.arm_key_wake(app);
                self.handle_right_click(app, x, y);
            }
        }
    }

}
