use super::*;

impl App {
    /// Select how resize events reach `run_state`'s layout callback.
    /// Deferred and throttled use one-shot deadlines, never polling.
    pub fn set_resize_mode(&mut self, mode: ResizeMode) {
        self.resize.set_mode(mode);
    }
}
