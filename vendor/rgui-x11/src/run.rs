use super::*;

impl App {
    /// Event-driven custom painter loop. X11 events and wake fds are polled
    /// while idle; no periodic redraw or timer runs unless a deadline was set.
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
        let diagnostics = std::env::var_os("RGUI_DIAGNOSTICS").is_some();
        let mut diagnostics_printed = false;
        while !self.close {
            self.pump_events()?;
            let drag_events = std::mem::take(&mut self.xdnd.events);
            for event in drag_events {
                on_event(state, event, &mut self);
            }
            if let Some((width, height)) = self.resize_event.take() {
                self.resize.observe((width, height), Instant::now());
            }
            if let Some((width, height)) = self.resize.take_ready(Instant::now()) {
                on_event(state, InputEvent::Resize { width, height }, &mut self);
            }
            std::mem::swap(&mut self.presses, &mut self.press_scratch);
            for i in 0..self.press_scratch.len() {
                let (serial, x, y) = self.press_scratch[i];
                let mods = self.modifiers;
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
            self.press_scratch.clear();
            std::mem::swap(&mut self.presses, &mut self.press_scratch);

            std::mem::swap(&mut self.right_presses, &mut self.right_scratch);
            for i in 0..self.right_scratch.len() {
                let (x, y) = self.right_scratch[i];
                on_event(state, InputEvent::PointerRight { x, y }, &mut self);
            }
            self.right_scratch.clear();
            std::mem::swap(&mut self.right_presses, &mut self.right_scratch);

            std::mem::swap(&mut self.motions, &mut self.motion_scratch);
            for i in 0..self.motion_scratch.len() {
                let (x, y) = self.motion_scratch[i];
                let mods = self.modifiers;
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
            std::mem::swap(&mut self.motions, &mut self.motion_scratch);

            std::mem::swap(&mut self.scrolls, &mut self.scroll_scratch);
            for i in 0..self.scroll_scratch.len() {
                let dy = self.scroll_scratch[i];
                let (x, y) = self.pointer;
                let ctrl = self.modifiers & 4 != 0;
                on_event(state, InputEvent::Scroll { x, y, dy, ctrl }, &mut self);
            }
            self.scroll_scratch.clear();
            std::mem::swap(&mut self.scrolls, &mut self.scroll_scratch);

            std::mem::swap(&mut self.releases, &mut self.release_scratch);
            for i in 0..self.release_scratch.len() {
                let (x, y) = self.release_scratch[i];
                let mods = self.modifiers;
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
            self.release_scratch.clear();
            std::mem::swap(&mut self.releases, &mut self.release_scratch);

            if std::mem::take(&mut self.pointer_left) {
                on_event(state, InputEvent::PointerLeave, &mut self);
            }

            std::mem::swap(&mut self.keys, &mut self.key_scratch);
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
            std::mem::swap(&mut self.keys, &mut self.key_scratch);

            if self.close {
                break;
            }
            let mut painter = |canvas: &mut Canvas<'_>, region: Rect, scale: u32| {
                paint(state, canvas, region, scale);
            };
            if !self.resize.blocks_render() {
                self.render_custom(&mut painter)?;
            }
            if diagnostics && !diagnostics_printed {
                self.print_render_diagnostics();
                diagnostics_printed = true;
            }
            self.wait_for_events(wake_fd, &mut |app| on_wake(state, app))?;
        }
        Ok(())
    }

    pub fn run(mut self, mut on_click: impl FnMut(&mut Self, f64, f64)) -> Result<()> {
        let diagnostics = std::env::var_os("RGUI_DIAGNOSTICS").is_some();
        let mut diagnostics_printed = false;
        while !self.close {
            self.pump_events()?;
            self.xdnd.events.clear();
            std::mem::swap(&mut self.presses, &mut self.press_scratch);
            for i in 0..self.press_scratch.len() {
                let (_, x, y) = self.press_scratch[i];
                on_click(&mut self, x, y);
            }
            self.press_scratch.clear();
            std::mem::swap(&mut self.presses, &mut self.press_scratch);
            if self.close {
                break;
            }
            self.render()?;
            if diagnostics && !diagnostics_printed {
                self.print_render_diagnostics();
                diagnostics_printed = true;
            }
            self.wait_for_events(None, &mut |_| {})?;
        }
        Ok(())
    }

    /// Acknowledge a completed inbound drop. X11 drag-and-drop is not
    /// implemented, so there is no pending offer to finish.
    pub fn finish_drop(&mut self, _accepted: bool) {}

    /// Start an outbound XDND drag exporting `text/uri-list` (or other MIME
    /// payloads) to a compatible X11 target window under the pointer.
    pub fn start_drag(
        &mut self,
        serial: u32,
        data: Vec<(String, Vec<u8>)>,
        icon_label: &str,
        allow_move: bool,
    ) -> bool {
        self.xdnd_start(serial, data, icon_label, allow_move)
    }
}
