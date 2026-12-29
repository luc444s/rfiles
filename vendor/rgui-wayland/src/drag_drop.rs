use super::*;

impl Dispatch<wl_data_device_manager::WlDataDeviceManager, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_data_device_manager::WlDataDeviceManager,
        _: wl_data_device_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<wl_data_source::WlDataSource, ()> for State {
    fn event(
        state: &mut Self,
        source: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let bytes = if let Some(ds) = state
                    .drag_source
                    .as_ref()
                    .filter(|ds| &ds.source == source)
                {
                    ds.payload
                        .iter()
                        .find(|(mime, _)| *mime == mime_type)
                        .map(|(_, bytes)| bytes.clone())
                        .unwrap_or_default()
                } else if let Some(ds) = state
                    .clipboard_source
                    .as_ref()
                    .filter(|ds| &ds.source == source)
                {
                    ds.bytes.clone()
                } else {
                    Vec::new()
                };
                std::thread::spawn(move || {
                    let mut file = File::from(fd);
                    let _ = file.write_all(&bytes);
                });
            }
            wl_data_source::Event::Action {
                dnd_action: WEnum::Value(action),
            } => {
                state.drag_action = Some(action);
            }
            wl_data_source::Event::Cancelled => {
                handle_source_cancelled(state, source);
            }
            wl_data_source::Event::DndFinished
                if state
                    .drag_source
                    .as_ref()
                    .is_some_and(|ds| &ds.source == source) =>
            {
                let moved = state.drag_action == Some(wl_data_device_manager::DndAction::Move);
                state.source_finished_event = Some(moved);
                cleanup_drag_source(state);
            }
            _ => {}
        }
    }
}
fn handle_source_cancelled(state: &mut State, source: &wl_data_source::WlDataSource) {
    if state
        .drag_source
        .as_ref()
        .is_some_and(|ds| &ds.source == source)
    {
        state.source_finished_event = Some(false);
        cleanup_drag_source(state);
    } else if state
        .clipboard_source
        .as_ref()
        .is_some_and(|ds| &ds.source == source)
    {
        if let Some(ds) = state.clipboard_source.take() {
            ds.source.destroy();
        }
    }
}

impl Dispatch<wl_data_offer::WlDataOffer, ()> for State {
    fn event(
        state: &mut Self,
        offer: &wl_data_offer::WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_offer::Event::Offer { mime_type } => {
                for current in [state.dnd_offer.as_mut(), state.clipboard_offer.as_mut()]
                    .into_iter()
                    .flatten()
                {
                    if &current.offer == offer {
                        current.mimes.push(mime_type.clone());
                    }
                }
            }
            wl_data_offer::Event::Action {
                dnd_action: WEnum::Value(action),
            } => {
                if let Some(current) = state.dnd_offer.as_mut() {
                    if &current.offer == offer {
                        current.action = Some(action);
                    }
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_data_device::WlDataDevice, ()> for State {
    event_created_child!(State, wl_data_device::WlDataDevice, [
        0 => (wl_data_offer::WlDataOffer, ())
    ]);
    fn event(
        state: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        conn: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_device::Event;
        match event {
            Event::DataOffer { id } => {
                if let Some(old) = state.dropped_offer.take() {
                    if old.version() >= 3 {
                        old.finish();
                    }
                    old.destroy();
                }
                if let Some(old) = state.dnd_offer.take() {
                    old.offer.destroy();
                }
                state.dnd_offer = Some(DropOfferState {
                    offer: id,
                    mimes: Vec::new(),
                    action: None,
                });
            }
            Event::Enter {
                serial,
                x,
                y,
                id: Some(offer),
                ..
            } => {
                if state
                    .dnd_offer
                    .as_ref()
                    .is_none_or(|current| current.offer != offer)
                {
                    if let Some(old) = state.dnd_offer.take() {
                        old.offer.destroy();
                    }
                    state.dnd_offer = Some(DropOfferState {
                        offer,
                        mimes: Vec::new(),
                        action: None,
                    });
                }
                let accepts = state
                    .dnd_offer
                    .as_ref()
                    .is_some_and(|current| current.mimes.iter().any(|m| m == "text/uri-list"));
                if accepts {
                    if let Some(current) = state.dnd_offer.as_ref() {
                        accept_offer(current, serial);
                    }
                }
                state.dnd_hover = accepts;
                state.dnd_serial = Some(serial);
                state.dnd_pos = (x, y);
                state.drag_enter_event = Some((x, y, accepts));
            }
            Event::Motion { x, y, .. } => {
                state.dnd_pos = (x, y);
                if state.dnd_hover {
                    if let (Some(serial), Some(current)) =
                        (state.dnd_serial, state.dnd_offer.as_ref())
                    {
                        accept_offer(current, serial);
                    }
                    state.drag_move_event = Some((x, y));
                }
            }
            Event::Leave => {
                if let Some(current) = state.dnd_offer.take() {
                    current.offer.destroy();
                }
                if state.dnd_hover {
                    state.drag_leave_event = true;
                }
                state.dnd_hover = false;
                state.dnd_serial = None;
            }
            Event::Drop => {
                let had_hover = state.dnd_hover;
                state.dnd_hover = false;
                state.dnd_serial = None;
                let Some(current) = state.dnd_offer.take() else {
                    return;
                };
                if !had_hover {
                    current.offer.destroy();
                    return;
                }
                let mut fds = [0i32; 2];
                // SAFETY: fds is a valid two-element array and pipe2 initializes both descriptors.
                let made = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
                if made != 0 {
                    current.offer.destroy();
                    return;
                }
                // SAFETY: both descriptors are newly created and owned exactly once.
                let read_file = unsafe { File::from_raw_fd(fds[0]) };
                let write_fd = unsafe { OwnedFd::from_raw_fd(fds[1]) };
                current
                    .offer
                    .receive("text/uri-list".into(), write_fd.as_fd());
                drop(write_fd);
                let (x, y) = state.dnd_pos;
                let moved = current.action == Some(wl_data_device_manager::DndAction::Move);
                state.dropped_offer = Some(current.offer);
                let _ = conn.flush();
                spawn_drop_reader(
                    read_file,
                    x,
                    y,
                    moved,
                    state.drop_queue.clone(),
                    state.drop_wake.as_ref(),
                );
            }
            Event::Selection { id } => {
                if let Some(old) = state.clipboard_offer.take() {
                    old.offer.destroy();
                }
                if let Some(offer) = id {
                    if state
                        .dnd_offer
                        .as_ref()
                        .is_some_and(|current| current.offer == offer)
                    {
                        state.clipboard_offer = state.dnd_offer.take();
                    } else {
                        if let Some(old) = state.dnd_offer.take() {
                            old.offer.destroy();
                        }
                        state.clipboard_offer = Some(DropOfferState {
                            offer,
                            mimes: Vec::new(),
                            action: None,
                        });
                    }
                }
            }
            _ => {}
        }
    }
}
pub(super) fn accept_offer(current: &DropOfferState, serial: u32) {
    if current.offer.version() >= 3 {
        current.offer.set_actions(
            wl_data_device_manager::DndAction::Copy | wl_data_device_manager::DndAction::Move,
            wl_data_device_manager::DndAction::Move,
        );
    }
    current.offer.accept(serial, Some("text/uri-list".into()));
}
pub(super) fn cleanup_drag_source(state: &mut State) {
    state.drag_action = None;
    if let Some(ds) = state.drag_source.take() {
        ds.source.destroy();
        if let Some(icon) = ds.icon {
            icon.buffer.destroy();
            icon.surface.destroy();
        }
    }
}
pub(super) fn drain_fd(fd: RawFd) {
    let mut buf = [0u8; 64];
    loop {
        // SAFETY: buf is a valid writable buffer of buf.len() bytes.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n <= 0 {
            break;
        }
    }
}
pub(super) fn take_pending_drops(state: &mut State) -> Vec<QueuedDrop> {
    let Some(queue) = state.drop_queue.as_ref() else {
        return Vec::new();
    };
    let Ok(mut queue) = queue.lock() else {
        return Vec::new();
    };
    std::mem::take(&mut *queue)
}
pub(super) fn spawn_drop_reader(
    mut file: File,
    x: f64,
    y: f64,
    moved: bool,
    queue: Option<Arc<Mutex<Vec<QueuedDrop>>>>,
    wake: Option<&UnixStream>,
) {
    let wake = wake.and_then(|stream| stream.try_clone().ok());
    std::thread::spawn(move || {
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if data.len() < MAX_DROP_BYTES {
                        let room = MAX_DROP_BYTES - data.len();
                        data.extend_from_slice(&buf[..n.min(room)]);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if let Some(queue) = queue {
            if let Ok(mut queue) = queue.lock() {
                queue.push(QueuedDrop { x, y, data, moved });
            }
        }
        if let Some(mut wake) = wake {
            let _ = wake.write(&[1]);
        }
    });
}
macro_rules! ignore {
    ($($ty:ty),* $(,)?) => {$(
        impl Dispatch<$ty, ()> for State {
            fn event(_: &mut Self, _: &$ty, _: <$ty as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(
    wl_compositor::WlCompositor,
    wl_surface::WlSurface,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_region::WlRegion,
    wl_subcompositor::WlSubcompositor,
    wl_subsurface::WlSubsurface,
    WpViewporter,
    WpViewport,
    WpSinglePixelBufferManagerV1,
    ZxdgDecorationManagerV1,
    wl_callback::WlCallback
);

impl App {
    /// Acknowledge a completed inbound drop after the application finished
    /// processing its payload (for example, after copying/moving dropped
    /// files). The source only receives `dnd_finished` after this call, so it
    /// cannot delete originals while the drop is still being handled.
    pub fn finish_drop(&mut self, accepted: bool) {
        if let Some(offer) = self.state.dropped_offer.take() {
            if accepted && offer.version() >= 3 {
                offer.finish();
            }
            offer.destroy();
            let _ = self.conn.flush();
        }
    }
    /// Start a Wayland drag-and-drop export. `serial` must be the button-press
    /// serial of the implicit grab that started the gesture. The toolkit
    /// offers each MIME in `data`, serves it on `wl_data_source.send`, and
    /// shows a small SHM drag icon labelled `icon_label` until the compositor
    /// finishes or cancels the drag. Only the copy action is advertised.
    pub fn start_drag(
        &mut self,
        serial: u32,
        data: Vec<(String, Vec<u8>)>,
        icon_label: &str,
        allow_move: bool,
    ) -> bool {
        if data.is_empty()
            || data.iter().any(|(mime, _)| mime.is_empty())
            || self.state.drag_source.is_some()
            || self.state.data_device.is_none()
            || self.state.globals.data_device_manager.is_none()
            || self.state.globals.shm.is_none()
            || self.state.globals.compositor.is_none()
        {
            return false;
        }
        let q = self.queue.handle();
        let label: String = icon_label.chars().take(24).collect();
        let chars = label.chars().count() as u32;
        let width = (chars.saturating_mul(12) + 24).clamp(44, 320);
        let height = 28u32;
        let bytes = match (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
        {
            Some(bytes) => bytes,
            None => return false,
        };
        let mut icon_slot = {
            let shm = self.state.globals.shm.as_ref().unwrap();
            match slot(shm, &q, bytes, width, height, DRAG_ICON_SLOT_ID) {
                Ok(slot) => slot,
                Err(_) => return false,
            }
        };
        icon_slot.map.fill(0);
        {
            let Some(mut canvas) = Canvas::new(&mut icon_slot.map, width, height) else {
                icon_slot.buffer.destroy();
                return false;
            };
            canvas.rounded_rect(Rect::new(0, 0, width, height), 9, Color::rgb(53, 132, 228));
            canvas.text(12, 7, &label, Color::rgb(255, 255, 255), 2);
        }
        let icon_surface = self
            .state
            .globals
            .compositor
            .as_ref()
            .unwrap()
            .create_surface(&q, ());
        icon_surface.attach(Some(&icon_slot.buffer), 0, 0);
        icon_surface.damage_buffer(0, 0, width as i32, height as i32);
        icon_surface.commit();
        let source = self
            .state
            .globals
            .data_device_manager
            .as_ref()
            .unwrap()
            .create_data_source(&q, ());
        for (mime, _) in &data {
            source.offer(mime.clone());
        }
        if source.version() >= 3 {
            let actions = if allow_move {
                wl_data_device_manager::DndAction::Copy | wl_data_device_manager::DndAction::Move
            } else {
                wl_data_device_manager::DndAction::Copy
            };
            source.set_actions(actions);
        }
        self.state.drag_action = None;
        self.state.data_device.as_ref().unwrap().start_drag(
            Some(&source),
            &self.surface,
            Some(&icon_surface),
            serial,
        );
        self.state.drag_source = Some(DragSourceState {
            source,
            payload: data,
            icon: Some(DragIcon {
                surface: icon_surface,
                buffer: icon_slot.buffer,
                _map: icon_slot.map,
            }),
        });
        let _ = self.conn.flush();
        true
    }
}
