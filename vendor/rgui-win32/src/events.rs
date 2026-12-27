use super::*;

impl App {
    pub(super) fn sync(&mut self) {
        // Win32 window contents are synchronous through GDI; pump already
        // delivered pending invalidation and input messages.
    }

    pub(super) fn pump_events(&mut self) -> Result<bool> {
        let mut handled = false;
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        loop {
            // SAFETY: msg is a valid MSG output buffer; PM_REMOVE drains queue.
            let has = unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) };
            if has == 0 {
                break;
            }
            handled = true;
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if self.close {
                break;
            }
        }
        Ok(handled)
    }

    /// Request the I-beam text cursor over text fields, or the default arrow.
    pub fn set_text_cursor(&mut self, text: bool) {
        self.text_cursor = text;
    }

    pub fn set_wake_deadline(&mut self, deadline: Option<Instant>) {
        self.wake_deadline = deadline;
    }

    pub(super) fn wait_for_events(
        &mut self,
        wake_handle: Option<RawHandle>,
        wake: &mut impl FnMut(&mut Self),
    ) -> Result<()> {
        // Process messages already queued before sleeping.
        if self.pump_events()? {
            return Ok(());
        }
        loop {
            let next_deadline = [self.wake_deadline, self.idle_release_deadline]
                .into_iter()
                .flatten()
                .min();
            let timeout = next_deadline.map_or(u32::MAX, |deadline| {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    0
                } else {
                    remaining
                        .as_millis()
                        .saturating_add(1)
                        .min(u32::MAX as u128) as u32
                }
            });
            let handle: HANDLE = wake_handle.unwrap_or(std::ptr::null_mut());
            let count = if wake_handle.is_some() { 1 } else { 0 };
            // SAFETY: when count==1 handle is a caller-provided waitable
            // handle; when count==0 the pointer is never dereferenced.
            let ready = unsafe {
                MsgWaitForMultipleObjectsEx(
                    count,
                    &handle,
                    timeout,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            if ready == WAIT_TIMEOUT {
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
            if wake_handle.is_some() && ready == 0 {
                wake(self);
                return Ok(());
            }
            // WAIT_OBJECT_0 + count means window input is queued, or the wait
            // was interrupted; return so the main loop pumps messages.
            return Ok(());
        }
    }
}
