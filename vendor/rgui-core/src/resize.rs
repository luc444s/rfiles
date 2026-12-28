use std::time::{Duration, Instant};

/// How resize notifications are delivered to the application's layout callback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResizeMode {
    /// Deliver every event without coalescing beyond the backend's event queue.
    #[default]
    None,
    /// Deliver only the last size after 100 ms without a new size.
    Deferred,
    /// Deliver at most one size every 33.34 ms, including the final size.
    Throttled,
    /// Deliver the latest queued size immediately.
    Live,
}

#[derive(Default)]
pub struct ResizeController {
    mode: ResizeMode,
    pending: Option<(u32, u32)>,
    deadline: Option<Instant>,
    last_delivery: Option<Instant>,
}

impl ResizeController {
    pub fn set_mode(&mut self, mode: ResizeMode) {
        self.mode = mode;
        self.deadline = None;
        self.last_delivery = None;
        // A pending size is preserved and becomes immediately due.
    }

    pub fn observe(&mut self, size: (u32, u32), now: Instant) {
        self.pending = Some(size);
        self.deadline = match self.mode {
            ResizeMode::None | ResizeMode::Live => None,
            ResizeMode::Deferred => Some(now + Duration::from_millis(100)),
            ResizeMode::Throttled => self
                .last_delivery
                .map(|last| last + Duration::from_nanos(33_333_334))
                .filter(|deadline| *deadline > now),
        };
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.pending.and(self.deadline)
    }

    pub fn blocks_render(&self) -> bool {
        self.pending.is_some() && self.deadline.is_some()
    }

    pub fn take_ready(&mut self, now: Instant) -> Option<(u32, u32)> {
        if self.deadline.is_some_and(|deadline| deadline > now) {
            return None;
        }
        let size = self.pending.take()?;
        self.deadline = None;
        self.last_delivery = Some(now);
        Some(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deferred_keeps_final_size_and_resets_one_shot_deadline() {
        let mut resize = ResizeController::default();
        resize.set_mode(ResizeMode::Deferred);
        let start = Instant::now();
        resize.observe((800, 600), start);
        resize.observe((200, 100), start + Duration::from_millis(80));
        assert_eq!(resize.take_ready(start + Duration::from_millis(100)), None);
        assert_eq!(
            resize.take_ready(start + Duration::from_millis(180)),
            Some((200, 100))
        );
        assert_eq!(resize.deadline(), None);
    }

    #[test]
    fn throttled_sends_final_size_after_burst() {
        let mut resize = ResizeController::default();
        resize.set_mode(ResizeMode::Throttled);
        let start = Instant::now();
        resize.observe((800, 600), start);
        assert_eq!(resize.take_ready(start), Some((800, 600)));
        resize.observe((300, 200), start + Duration::from_millis(5));
        resize.observe((200, 100), start + Duration::from_millis(20));
        assert_eq!(resize.take_ready(start + Duration::from_millis(30)), None);
        assert_eq!(
            resize.take_ready(start + Duration::from_millis(34)),
            Some((200, 100))
        );
    }
}
