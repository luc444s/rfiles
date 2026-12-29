//! Plain-text CLIPBOARD selection support for the Wayland backend.

use super::*;
use rgui_core::clipboard::{MAX_TEXT_BYTES, TEXT_MIMES, decode_text, preferred_text_mime};

const CLIPBOARD_TIMEOUT: Duration = Duration::from_millis(700);

fn read_pipe_bounded(mut file: File, timeout: Duration) -> Option<Vec<u8>> {
    let fd = file.as_raw_fd();
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let now = Instant::now();
        if now >= deadline {
            return (!out.is_empty()).then_some(out);
        }
        let remaining = deadline.saturating_duration_since(now);
        let millis = remaining
            .as_millis()
            .saturating_add(1)
            .min(i32::MAX as u128) as i32;
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: pfd is a valid one-element poll array.
        let ready = unsafe { libc::poll(&mut pfd, 1, millis) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if ready == 0 {
            return None;
        }
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let room = MAX_TEXT_BYTES.saturating_sub(out.len());
                out.extend_from_slice(&buf[..n.min(room)]);
                if out.len() >= MAX_TEXT_BYTES {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    (!out.is_empty()).then_some(out)
}

impl App {
    /// Offer plain UTF-8 text on the Wayland CLIPBOARD selection. Requires a
    /// recent input serial so the compositor accepts `set_selection`.
    pub fn set_clipboard_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let Some(serial) = self.state.last_serial else {
            return false;
        };
        let Some(manager) = self.state.globals.data_device_manager.clone() else {
            return false;
        };
        let Some(device) = self.state.data_device.clone() else {
            return false;
        };
        let q = self.queue.handle();
        let source = manager.create_data_source(&q, ());
        for mime in TEXT_MIMES {
            source.offer(mime.to_owned());
        }
        if let Some(old) = self.state.clipboard_source.take() {
            old.source.destroy();
        }
        device.set_selection(Some(&source), serial);
        self.state.clipboard_source = Some(ClipboardSource {
            source,
            bytes: text.as_bytes().to_vec(),
        });
        let _ = self.conn.flush();
        true
    }

    pub fn clear_clipboard(&mut self) {
        let Some(ds) = self.state.clipboard_source.take() else {
            return;
        };
        if let Some(device) = self.state.data_device.clone() {
            device.set_selection(None, self.state.last_serial.unwrap_or(0));
        }
        ds.source.destroy();
        let _ = self.conn.flush();
    }

    /// Read plain UTF-8 text from the Wayland CLIPBOARD selection. If this
    /// process owns the selection its local text is returned directly.
    pub fn clipboard_text(&mut self) -> Option<String> {
        if let Some(ds) = self.state.clipboard_source.as_ref() {
            return Some(decode_text(&ds.bytes));
        }
        let (offer, mime) = {
            let current = self.state.clipboard_offer.as_ref()?;
            let mime = preferred_text_mime(current.mimes.iter().map(String::as_str))?.to_owned();
            (current.offer.clone(), mime)
        };
        let mut fds = [0i32; 2];
        // SAFETY: fds is a valid two-element array; pipe2 initializes both fds.
        let made = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
        if made != 0 {
            return None;
        }
        // SAFETY: both descriptors are newly created and owned exactly once.
        let read_file = unsafe { File::from_raw_fd(fds[0]) };
        let write_fd = unsafe { OwnedFd::from_raw_fd(fds[1]) };
        offer.receive(mime, write_fd.as_fd());
        drop(write_fd);
        let _ = self.conn.flush();
        let bytes = read_pipe_bounded(read_file, CLIPBOARD_TIMEOUT)?;
        Some(decode_text(&bytes))
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpPrimarySelectionDeviceManagerV1,
        _: <ZwpPrimarySelectionDeviceManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpPrimarySelectionSourceV1, ()> for State {
    fn event(
        state: &mut Self,
        source: &ZwpPrimarySelectionSourceV1,
        event: wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_source_v1::Event;
        match event {
            Event::Send { mime_type: _, fd } => {
                let bytes = state
                    .primary_source
                    .as_ref()
                    .filter(|ds| &ds.source == source)
                    .map(|ds| ds.bytes.clone())
                    .unwrap_or_default();
                std::thread::spawn(move || {
                    let mut file = File::from(fd);
                    let _ = file.write_all(&bytes);
                });
            }
            Event::Cancelled
                if state
                    .primary_source
                    .as_ref()
                    .is_some_and(|ds| &ds.source == source) =>
            {
                if let Some(ds) = state.primary_source.take() {
                    ds.source.destroy();
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpPrimarySelectionOfferV1, ()> for State {
    fn event(
        state: &mut Self,
        offer: &ZwpPrimarySelectionOfferV1,
        event: wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::Event;
        if let Event::Offer { mime_type } = event {
            for current in [state.primary_pending.as_mut(), state.primary_offer.as_mut()]
                .into_iter()
                .flatten()
            {
                if &current.offer == offer {
                    current.mimes.push(mime_type.clone());
                }
            }
        }
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for State {
    event_created_child!(State, ZwpPrimarySelectionDeviceV1, [
        0 => (ZwpPrimarySelectionOfferV1, ())
    ]);
    fn event(
        state: &mut Self,
        _: &ZwpPrimarySelectionDeviceV1,
        event: wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_device_v1::Event;
        match event {
            Event::DataOffer { offer } => {
                if let Some(old) = state.primary_pending.take() {
                    old.offer.destroy();
                }
                state.primary_pending = Some(PrimaryOfferState {
                    offer,
                    mimes: Vec::new(),
                });
            }
            Event::Selection { id } => {
                if let Some(old) = state.primary_offer.take() {
                    old.offer.destroy();
                }
                match id {
                    Some(offer) => {
                        state.primary_offer = if state
                            .primary_pending
                            .as_ref()
                            .is_some_and(|pending| pending.offer == offer)
                        {
                            state.primary_pending.take()
                        } else {
                            if let Some(old) = state.primary_pending.take() {
                                old.offer.destroy();
                            }
                            Some(PrimaryOfferState {
                                offer,
                                mimes: Vec::new(),
                            })
                        };
                    }
                    None => {
                        if let Some(old) = state.primary_pending.take() {
                            old.offer.destroy();
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl App {
    /// Offer plain UTF-8 text on the Wayland PRIMARY selection when the
    /// compositor advertises `zwp_primary_selection_device_manager_v1`.
    pub fn set_primary_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let Some(serial) = self.state.last_serial else {
            return false;
        };
        let Some(manager) = self.state.globals.primary_selection_manager.clone() else {
            return false;
        };
        let Some(device) = self.state.primary_device.clone() else {
            return false;
        };
        let q = self.queue.handle();
        let source = manager.create_source(&q, ());
        for mime in TEXT_MIMES {
            source.offer(mime.to_owned());
        }
        if let Some(old) = self.state.primary_source.take() {
            old.source.destroy();
        }
        device.set_selection(Some(&source), serial);
        self.state.primary_source = Some(PrimarySource {
            source,
            bytes: text.as_bytes().to_vec(),
        });
        let _ = self.conn.flush();
        true
    }

    /// Read plain UTF-8 text from the Wayland PRIMARY selection, if the
    /// compositor advertises primary-selection support.
    pub fn primary_text(&mut self) -> Option<String> {
        if let Some(ds) = self.state.primary_source.as_ref() {
            return Some(decode_text(&ds.bytes));
        }
        let (offer, mime) = {
            let current = self.state.primary_offer.as_ref()?;
            let mime = preferred_text_mime(current.mimes.iter().map(String::as_str))?.to_owned();
            (current.offer.clone(), mime)
        };
        let mut fds = [0i32; 2];
        // SAFETY: fds is a valid two-element array; pipe2 initializes both fds.
        let made = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
        if made != 0 {
            return None;
        }
        // SAFETY: both descriptors are newly created and owned exactly once.
        let read_file = unsafe { File::from_raw_fd(fds[0]) };
        let write_fd = unsafe { OwnedFd::from_raw_fd(fds[1]) };
        offer.receive(mime, write_fd.as_fd());
        drop(write_fd);
        let _ = self.conn.flush();
        let bytes = read_pipe_bounded(read_file, CLIPBOARD_TIMEOUT)?;
        Some(decode_text(&bytes))
    }
}
