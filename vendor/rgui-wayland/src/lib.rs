use memmap2::{MmapMut, MmapOptions};
use rgui_core::{Color, Dirty, Rect};
use rgui_draw::font::Strike;
use rgui_draw::Canvas;
use std::{
    error::Error,
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
    sync::{Arc, Mutex},
    time::Instant,
};
use wayland_client::{
    event_created_child,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_data_device, wl_data_device_manager,
        wl_data_offer, wl_data_source, wl_keyboard, wl_output, wl_pointer, wl_region, wl_registry,
        wl_seat, wl_shm, wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface, wl_touch,
    },
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};
use wayland_protocols::{
    wp::{
        single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    xdg::{
        decoration::zv1::client::{
            zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
            zxdg_toplevel_decoration_v1::{self, ZxdgToplevelDecorationV1},
        },
        shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base},
    },
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type CustomPainter<'a> = dyn FnMut(&mut Canvas<'_>, Rect, u32) + 'a;

#[derive(Default)]
struct Globals {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    wm: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,
    viewporter: Option<WpViewporter>,
    pixel: Option<WpSinglePixelBufferManagerV1>,
    subcompositor: Option<wl_subcompositor::WlSubcompositor>,
    decoration_manager: Option<ZxdgDecorationManagerV1>,
    data_device_manager: Option<wl_data_device_manager::WlDataDeviceManager>,
}
#[derive(Clone, Copy)]
struct KeyEvent {
    code: u32,
    pressed: bool,
    ctrl: bool,
    shift: bool,
    alt: bool,
}
#[derive(Clone)]
enum TouchEvent {
    Down {
        serial: u32,
        surface: wl_surface::WlSurface,
        x: f64,
        y: f64,
    },
    Motion {
        surface: wl_surface::WlSurface,
        x: f64,
        y: f64,
    },
    Up,
    Cancel,
}
/// User input delivered by `App::run_state`. Key codes are Linux evdev codes.
#[derive(Clone, Debug)]
pub enum InputEvent {
    PointerDown {
        serial: u32,
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    PointerRight {
        x: f64,
        y: f64,
    },
    PointerMove {
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    PointerUp {
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    PointerLeave,
    TouchDown {
        serial: u32,
        x: f64,
        y: f64,
    },
    TouchMove {
        x: f64,
        y: f64,
    },
    TouchUp,
    TouchCancel,
    DragEnter {
        x: f64,
        y: f64,
        accepts: bool,
    },
    DragMove {
        x: f64,
        y: f64,
    },
    DragLeave,
    DropData {
        x: f64,
        y: f64,
        text: String,
        moved: bool,
    },
    DragFinished {
        moved: bool,
    },
    Scroll {
        x: f64,
        y: f64,
        dy: f64,
    },
    Key {
        code: u32,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    Resize {
        width: u32,
        height: u32,
    },
}
#[derive(Default)]
struct State {
    globals: Globals,
    configured: bool,
    close: bool,
    size: Option<(u32, u32)>,
    pointer: (f64, f64),
    pointer_offset: (f64, f64),
    pointer_proxy: Option<wl_pointer::WlPointer>,
    keyboard_proxy: Option<wl_keyboard::WlKeyboard>,
    touch_proxy: Option<wl_touch::WlTouch>,
    touch_contact: Option<(i32, wl_surface::WlSurface)>,
    touch_events: Vec<TouchEvent>,
    modifiers: u32,
    keys: Vec<KeyEvent>,
    scrolls: Vec<f64>,
    releases: Vec<(f64, f64)>,
    independent_surface: Option<(wl_surface::WlSurface, Rect)>,
    presses: Vec<(u32, f64, f64)>,
    right_presses: Vec<(f64, f64)>,
    motions: Vec<(f64, f64)>,
    released: Vec<usize>,
    server_decorated: bool,
    decoration_changed: bool,
    outputs: Vec<(wl_output::WlOutput, i32)>,
    pointer_left: bool,
    data_device: Option<wl_data_device::WlDataDevice>,
    drag_source: Option<DragSourceState>,
    drag_action: Option<wl_data_device_manager::DndAction>,
    source_finished_event: Option<bool>,
    dnd_offer: Option<DropOfferState>,
    dropped_offer: Option<wl_data_offer::WlDataOffer>,
    dnd_serial: Option<u32>,
    dnd_pos: (f64, f64),
    dnd_hover: bool,
    drag_enter_event: Option<(f64, f64, bool)>,
    drag_move_event: Option<(f64, f64)>,
    drag_leave_event: bool,
    drop_wake: Option<UnixStream>,
    drop_queue: Option<Arc<Mutex<Vec<QueuedDrop>>>>,
}
struct DragSourceState {
    source: wl_data_source::WlDataSource,
    payload: Vec<(String, Vec<u8>)>,
    icon: Option<DragIcon>,
}
struct DragIcon {
    surface: wl_surface::WlSurface,
    buffer: wl_buffer::WlBuffer,
    _map: MmapMut,
}
struct DropOfferState {
    offer: wl_data_offer::WlDataOffer,
    mimes: Vec<String>,
    action: Option<wl_data_device_manager::DndAction>,
}
struct QueuedDrop {
    x: f64,
    y: f64,
    data: Vec<u8>,
    moved: bool,
}
const MAX_DROP_BYTES: usize = 8 * 1024 * 1024;
const DRAG_ICON_SLOT_ID: usize = 1_000_000;
impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            let g = &mut state.globals;
            match interface.as_str() {
                "wl_compositor" => g.compositor = Some(registry.bind(name, version.min(4), q, ())),
                "wl_shm" => g.shm = Some(registry.bind(name, version.min(1), q, ())),
                "xdg_wm_base" => g.wm = Some(registry.bind(name, version.min(1), q, ())),
                "wl_seat" => g.seat = Some(registry.bind(name, version.min(5), q, ())),
                "wp_viewporter" => g.viewporter = Some(registry.bind(name, version.min(1), q, ())),
                "wp_single_pixel_buffer_manager_v1" => {
                    g.pixel = Some(registry.bind(name, version.min(1), q, ()))
                }
                "wl_subcompositor" => {
                    g.subcompositor = Some(registry.bind(name, version.min(1), q, ()))
                }
                "wl_output" => {
                    state
                        .outputs
                        .push((registry.bind(name, version.min(3), q, ()), 1));
                }
                "zxdg_decoration_manager_v1" => {
                    g.decoration_manager = Some(registry.bind(name, version.min(1), q, ()))
                }
                "wl_data_device_manager" => {
                    g.data_device_manager = Some(registry.bind(name, version.min(3), q, ()))
                }
                _ => {}
            }
        }
    }
}
impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Scale { factor } = event {
            if let Some((_, scale)) = state.outputs.iter_mut().find(|(o, _)| o == output) {
                *scale = factor.max(1);
            }
        }
    }
}
impl Dispatch<ZxdgToplevelDecorationV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Event::Configure { mode } = event {
            let server = matches!(
                mode,
                WEnum::Value(zxdg_toplevel_decoration_v1::Mode::ServerSide)
            );
            if state.server_decorated != server {
                state.server_decorated = server;
                state.decoration_changed = true;
            }
        }
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        proxy: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            proxy.pong(serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            proxy.ack_configure(serial);
            state.configured = true;
        }
    }
}
impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Close => state.close = true,
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                state.size = Some((width as u32, height as u32))
            }
            _ => {}
        }
    }
}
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
                    state.pointer_proxy = Some(seat.get_pointer(q, ()));
                }
            } else if let Some(pointer) = state.pointer_proxy.take() {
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
                if state.touch_contact.as_ref().is_some_and(|(active, _)| *active == id) {
                    state.touch_contact = None;
                    state.touch_events.push(TouchEvent::Up);
                }
            }
            wl_touch::Event::Cancel => {
                if state.touch_contact.take().is_some() {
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
                key,
                state: WEnum::Value(key_state),
                ..
            } => {
                let mods = state.modifiers;
                state.keys.push(KeyEvent {
                    code: key,
                    pressed: key_state == wl_keyboard::KeyState::Pressed,
                    ctrl: mods & 4 != 0,
                    shift: mods & 1 != 0,
                    alt: mods & 8 != 0,
                });
            }
            wl_keyboard::Event::Modifiers { mods_depressed, .. } => {
                state.modifiers = mods_depressed;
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
                surface,
                surface_x,
                surface_y,
                ..
            } => {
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
            } => state
                .presses
                .push((serial, state.pointer.0, state.pointer.1)),
            wl_pointer::Event::Button {
                button: 0x110,
                state: WEnum::Value(wl_pointer::ButtonState::Released),
                ..
            } => state.releases.push(state.pointer),
            wl_pointer::Event::Button {
                button: 0x111,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => state.right_presses.push((state.pointer.0, state.pointer.1)),
            _ => {}
        }
    }
}
impl Dispatch<wl_buffer::WlBuffer, usize> for State {
    fn event(
        state: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        id: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            state.released.push(*id);
        }
    }
}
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
        _: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let bytes = state
                    .drag_source
                    .as_ref()
                    .and_then(|ds| {
                        ds.payload
                            .iter()
                            .find(|(mime, _)| *mime == mime_type)
                            .map(|(_, bytes)| bytes.clone())
                    })
                    .unwrap_or_default();
                std::thread::spawn(move || {
                    let mut file = File::from(fd);
                    let _ = file.write_all(&bytes);
                });
            }
            wl_data_source::Event::Action { dnd_action } => {
                if let WEnum::Value(action) = dnd_action {
                    state.drag_action = Some(action);
                }
            }
            wl_data_source::Event::Cancelled => {
                state.source_finished_event = Some(false);
                cleanup_drag_source(state);
            }
            wl_data_source::Event::DndFinished => {
                let moved = state.drag_action == Some(wl_data_device_manager::DndAction::Move);
                state.source_finished_event = Some(moved);
                cleanup_drag_source(state);
            }
            _ => {}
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
                if let Some(current) = state.dnd_offer.as_mut() {
                    if &current.offer == offer {
                        current.mimes.push(mime_type);
                    }
                }
            }
            wl_data_offer::Event::Action { dnd_action } => {
                if let WEnum::Value(action) = dnd_action {
                    if let Some(current) = state.dnd_offer.as_mut() {
                        if &current.offer == offer {
                            current.action = Some(action);
                        }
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
                id,
                ..
            } => {
                if let Some(offer) = id {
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
                current.offer.receive("text/uri-list".into(), write_fd.as_fd());
                drop(write_fd);
                let (x, y) = state.dnd_pos;
                let moved =
                    current.action == Some(wl_data_device_manager::DndAction::Move);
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
                if let Some(offer) = id {
                    if state
                        .dnd_offer
                        .as_ref()
                        .is_some_and(|current| current.offer == offer)
                    {
                        state.dnd_offer = None;
                    }
                    offer.destroy();
                }
            }
            _ => {}
        }
    }
}
fn accept_offer(current: &DropOfferState, serial: u32) {
    if current.offer.version() >= 3 {
        current.offer.set_actions(
            wl_data_device_manager::DndAction::Copy | wl_data_device_manager::DndAction::Move,
            wl_data_device_manager::DndAction::Move,
        );
    }
    current
        .offer
        .accept(serial, Some("text/uri-list".into()));
}
fn cleanup_drag_source(state: &mut State) {
    state.drag_action = None;
    if let Some(ds) = state.drag_source.take() {
        ds.source.destroy();
        if let Some(icon) = ds.icon {
            icon.buffer.destroy();
            icon.surface.destroy();
        }
    }
}
fn drain_fd(fd: RawFd) {
    let mut buf = [0u8; 64];
    loop {
        // SAFETY: buf is a valid writable buffer of buf.len() bytes.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n <= 0 {
            break;
        }
    }
}
fn take_pending_drops(state: &mut State) -> Vec<QueuedDrop> {
    let Some(queue) = state.drop_queue.as_ref() else {
        return Vec::new();
    };
    let Ok(mut queue) = queue.lock() else {
        return Vec::new();
    };
    std::mem::take(&mut *queue)
}
fn spawn_drop_reader(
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
                queue.push(QueuedDrop {
                    x,
                    y,
                    data,
                    moved,
                });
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

struct Slot {
    buffer: wl_buffer::WlBuffer,
    map: MmapMut,
    busy: bool,
    width: u32,
    height: u32,
    initialized: bool,
    pending: Dirty,
}
fn slot(
    shm: &wl_shm::WlShm,
    q: &QueueHandle<State>,
    size: usize,
    width: u32,
    height: u32,
    id: usize,
) -> Result<Slot> {
    let name = b"rgui-shm\0";
    // SAFETY: name is NUL terminated; memfd_create returns an owned descriptor on success.
    let fd = unsafe { libc::memfd_create(name.as_ptr().cast(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: ownership of this newly created fd is transferred exactly once to File.
    let file = unsafe { File::from_raw_fd(fd) };
    file.set_len(size as u64)?;
    // SAFETY: the file is sized before mapping, and no one truncates this private memfd.
    let map = unsafe { MmapOptions::new().len(size).map_mut(&file)? };
    let pool = shm.create_pool(file.as_fd(), size as i32, q, ());
    let buffer = pool.create_buffer(
        0,
        width as i32,
        height as i32,
        (width * 4) as i32,
        wl_shm::Format::Argb8888,
        q,
        id,
    );
    pool.destroy();
    Ok(Slot {
        buffer,
        map,
        busy: false,
        width,
        height,
        initialized: false,
        pending: Dirty::default(),
    })
}
#[derive(Clone, Copy)]
pub struct Shape {
    pub rect: Rect,
    pub color: Color,
    pub clip: Option<Rect>,
}
#[derive(Clone, Copy)]
struct Decoration {
    rect: Rect,
    color: Color,
    radius: u32,
    circle: bool,
    solid_card: Option<usize>,
}
impl Decoration {
    fn paint(self, canvas: &mut Canvas<'_>, origin: Rect, scale: u32) {
        let x = self
            .rect
            .x
            .saturating_sub(origin.x)
            .saturating_mul(scale as i32);
        let y = self
            .rect
            .y
            .saturating_sub(origin.y)
            .saturating_mul(scale as i32);
        let width = self.rect.w.saturating_mul(scale);
        let height = self.rect.h.saturating_mul(scale);
        if self.circle {
            canvas.circle(x, y, width.min(height), self.color);
        } else {
            canvas.rounded_rect(
                Rect::new(x, y, width, height),
                self.radius.saturating_mul(scale),
                self.color,
            );
        }
    }
}

struct Text {
    x: i32,
    y: i32,
    value: String,
    color: Color,
    font: Option<Strike<'static>>,
}
impl Text {
    fn bounds(&self, scale: u32) -> Rect {
        if let Some(font) = self.font {
            let s = i64::from(scale);
            if let Some((left, top, right, bottom)) = font.ink_bounds(&self.value) {
                let x0 = i64::from(self.x) + i64::from(left).div_euclid(s) - 1;
                let y0 = i64::from(self.y) + i64::from(top).div_euclid(s) - 1;
                let x1 = i64::from(self.x) + (i64::from(right) + s - 1).div_euclid(s) + 1;
                let y1 = i64::from(self.y) + (i64::from(bottom) + s - 1).div_euclid(s) + 1;
                let x0 = x0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                let y0 = y0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                let w = (x1 - i64::from(x0)).clamp(0, i64::from(u32::MAX)) as u32;
                let h = (y1 - i64::from(y0)).clamp(0, i64::from(u32::MAX)) as u32;
                return Rect::new(x0, y0, w, h);
            }
            let (w, h) = font.measure(&self.value);
            return Rect::new(
                self.x,
                self.y
                    .saturating_sub(i32::from(font.ascent()).div_euclid(scale as i32)),
                w.div_ceil(scale).max(1),
                h.div_ceil(scale).max(1),
            );
        }
        Rect::new(
            self.x,
            self.y,
            self.value
                .chars()
                .count()
                .saturating_mul(12)
                .min(i32::MAX as usize) as u32,
            14,
        )
    }
}

struct Independent {
    surface: wl_surface::WlSurface,
    subsurface: wl_subsurface::WlSubsurface,
    viewport: WpViewport,
    buffers: Vec<(Color, wl_buffer::WlBuffer)>,
    id: usize,
}
struct SolidCard {
    surface: wl_surface::WlSurface,
    subsurface: wl_subsurface::WlSubsurface,
    viewport: WpViewport,
    buffers: Vec<(Color, wl_buffer::WlBuffer)>,
    attached_color: Color,
    rect: Rect,
    radius: u32,
    color: Color,
    backdrop: Color,
    follows_root: bool,
    corners: [Option<Plane>; 4],
    dirty: bool,
}
impl SolidCard {
    fn corner_bounds(&self, corner: usize) -> Rect {
        Rect::new(
            self.rect.x
                + if corner % 2 == 1 {
                    (self.rect.w - self.radius) as i32
                } else {
                    0
                },
            self.rect.y
                + if corner >= 2 {
                    (self.rect.h - self.radius) as i32
                } else {
                    0
                },
            self.radius,
            self.radius,
        )
    }
    fn destroy(mut self) {
        for plane in self.corners.iter_mut().filter_map(Option::take) {
            plane.destroy();
        }
        for (_, buffer) in self.buffers {
            buffer.destroy();
        }
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

struct Plane {
    surface: wl_surface::WlSurface,
    subsurface: wl_subsurface::WlSubsurface,
    slots: Vec<Slot>,
    bounds: Rect,
    commits: u64,
    raster_pixels: u64,
}
impl Plane {
    fn destroy(self) {
        for slot in &self.slots {
            slot.buffer.destroy();
        }
        self.subsurface.destroy();
        self.surface.destroy();
    }
}
struct Hybrid {
    title: Option<Plane>,
    text: Option<Plane>,
    overlay: Option<Plane>,
    ghost: Option<Plane>,
    regions: Vec<Rect>,
    panels: Vec<Option<Plane>>,
    title_dirty: bool,
    text_dirty: bool,
    background: Color,
}

#[derive(Debug)]
enum FrameAction {
    Content,
    Close,
    Move,
    Resize(xdg_toplevel::ResizeEdge),
}

fn resize_edge(width: u32, height: u32, x: f64, y: f64) -> Option<xdg_toplevel::ResizeEdge> {
    let w = f64::from(width);
    let h = f64::from(height);
    if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
        return None;
    }
    let g = App::RESIZE_GRIP;
    let left = x < g;
    let right = x >= w - g;
    let top = y < g;
    let bottom = y >= h - g;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(xdg_toplevel::ResizeEdge::TopLeft),
        (_, true, true, _) => Some(xdg_toplevel::ResizeEdge::TopRight),
        (true, _, _, true) => Some(xdg_toplevel::ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(xdg_toplevel::ResizeEdge::BottomRight),
        (true, _, _, _) => Some(xdg_toplevel::ResizeEdge::Left),
        (_, true, _, _) => Some(xdg_toplevel::ResizeEdge::Right),
        (_, _, true, _) => Some(xdg_toplevel::ResizeEdge::Top),
        (_, _, _, true) => Some(xdg_toplevel::ResizeEdge::Bottom),
        _ => None,
    }
}
fn frame_action(width: u32, height: u32, x: f64, y: f64) -> FrameAction {
    let w = f64::from(width);
    let h = f64::from(height);
    if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
        return FrameAction::Content;
    }
    if let Some(edge) = resize_edge(width, height, x, y) {
        return FrameAction::Resize(edge);
    }
    if y < f64::from(App::TITLE_HEIGHT) {
        if x >= w - 36.0 {
            FrameAction::Close
        } else {
            FrameAction::Move
        }
    } else {
        FrameAction::Content
    }
}

pub struct App {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    surface: wl_surface::WlSurface,
    xdg_surface: xdg_surface::XdgSurface,
    toplevel: xdg_toplevel::XdgToplevel,
    decoration: Option<ZxdgToplevelDecorationV1>,
    viewport: Option<WpViewport>,
    solid: Option<wl_buffer::WlBuffer>,
    slots: Vec<Slot>,
    width: u32,
    height: u32,
    background: Color,
    title: String,
    title_text_enabled: bool,
    borderless: bool,
    borderless_move_zone: Option<Rect>,
    shapes: Vec<Shape>,
    decorations: Vec<Decoration>,
    texts: Vec<Text>,
    text_scale: u32,
    single_buffer: bool,
    dirty: Dirty,
    independent: Option<Independent>,
    solid_cards: Vec<SolidCard>,
    hybrid: Option<Hybrid>,
    press_scratch: Vec<(u32, f64, f64)>,
    key_scratch: Vec<KeyEvent>,
    scroll_scratch: Vec<f64>,
    right_scratch: Vec<(f64, f64)>,
    motion_scratch: Vec<(f64, f64)>,
    touch_scratch: Vec<TouchEvent>,
    overlay_rect: Option<Rect>,
    overlay_dirty: bool,
    ghost_rect: Option<Rect>,
    ghost_dirty: bool,
    wake_deadline: Option<Instant>,
    drop_reader: Option<UnixStream>,
}
impl App {
    const TITLE_HEIGHT: u32 = 32;
    const RESIZE_GRIP: f64 = 5.0;
    /// Opt into one background pixel, one optional button pixel, and at
    /// most two localized SHM planes (title and aggregate content text).
    /// Call after declaring the initial shapes/texts, before `run`.
    /// Returns false without changing the app if protocols are missing.
    pub fn enable_hybrid(&mut self) -> bool {
        if self.hybrid.is_some() || !self.hybrid_eligible() {
            return false;
        }
        self.hybrid = Some(Hybrid {
            title: None,
            text: None,
            overlay: None,
            ghost: None,
            regions: Vec::new(),
            panels: Vec::new(),
            title_dirty: true,
            text_dirty: true,
            background: self.background,
        });
        true
    }
    /// Optional non-overlapping content regions for large dashboards. Each
    /// region gets at most one shared SHM plane; all labels and decorations in
    /// that region are repainted together. Set before the first render.
    pub fn set_hybrid_regions(&mut self, regions: &[Rect]) -> bool {
        if regions.len() > 24
            || self
                .hybrid
                .as_ref()
                .is_none_or(|h| h.text.is_some() || h.panels.iter().any(Option::is_some))
        {
            return false;
        }
        let bounds = self.bounds();
        for (index, region) in regions.iter().enumerate() {
            if region.w == 0
                || region.h == 0
                || region.intersect(bounds) != *region
                || regions[..index].iter().any(|other| {
                    let intersection = region.intersect(*other);
                    intersection.w > 0 && intersection.h > 0
                })
            {
                return false;
            }
        }
        let hybrid = self.hybrid.as_mut().unwrap();
        hybrid.regions.clear();
        hybrid.regions.extend_from_slice(regions);
        hybrid.panels.clear();
        hybrid.panels.resize_with(regions.len(), || None);
        hybrid.text_dirty = true;
        true
    }
    /// Replace the fixed repaint regions used by a custom-painted app.
    /// Existing panels are destroyed and old releases drained before new
    /// buffers can be created, so resizing cannot confuse release IDs.
    pub fn set_paint_regions(&mut self, regions: &[Rect]) -> bool {
        if regions.is_empty() || regions.len() > 12 || self.hybrid.is_none() {
            return false;
        }
        let bounds = self.bounds();
        for (index, region) in regions.iter().enumerate() {
            if region.w == 0
                || region.h == 0
                || region.intersect(bounds) != *region
                || regions[..index].iter().any(|other| {
                    let intersection = region.intersect(*other);
                    intersection.w > 0 && intersection.h > 0
                })
            {
                return false;
            }
        }
        let had_panels = self
            .hybrid
            .as_ref()
            .is_some_and(|h| h.panels.iter().any(Option::is_some));
        if had_panels {
            self.overlay_rect = None;
            self.overlay_dirty = false;
            self.ghost_rect = None;
            self.ghost_dirty = false;
            if let Some(hybrid) = self.hybrid.as_mut() {
                for plane in hybrid.panels.drain(..).flatten() {
                    plane.destroy();
                }
                if let Some(overlay) = hybrid.overlay.take() {
                    overlay.destroy();
                }
                if let Some(ghost) = hybrid.ghost.take() {
                    ghost.destroy();
                }
            }
            if self.queue.roundtrip(&mut self.state).is_err() {
                return false;
            }
        }
        let hybrid = self.hybrid.as_mut().unwrap();
        hybrid.regions.clear();
        hybrid.regions.extend_from_slice(regions);
        hybrid.panels.clear();
        hybrid.panels.resize_with(regions.len(), || None);
        hybrid.text_dirty = true;
        self.dirty.layout(bounds);
        true
    }
    /// Mark a logical content rectangle dirty; custom painting is confined
    /// to the matching fixed region. Does not allocate or touch buffers.
    pub fn request_repaint(&mut self, rect: Rect) {
        let rect = rect.intersect(self.bounds());
        if rect.w == 0 || rect.h == 0 {
            return;
        }
        self.dirty.content(rect);
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
    }
    pub fn request_layout(&mut self) {
        self.dirty.layout(self.bounds());
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
    }
    /// Largest advertised integer output scale (1 when no output reports one).
    /// For windows spanning outputs, callers should select the desired scale.
    pub fn output_scale(&self) -> u32 {
        self.state
            .outputs
            .iter()
            .map(|(_, scale)| (*scale).max(1) as u32)
            .max()
            .unwrap_or(1)
    }
    /// Render compiled labels at native physical resolution on the localized
    /// hybrid text plane. Call before `run`; fallback raster uses scale 1.
    pub fn set_compiled_text_scale(&mut self, scale: u32) -> bool {
        if !(1..=4).contains(&scale) || (scale > 1 && self.hybrid.is_none()) {
            return false;
        }
        if self.text_scale != scale {
            self.text_scale = scale;
            self.dirty.layout(self.bounds());
            if let Some(h) = &mut self.hybrid {
                h.text_dirty = true;
            }
            for card in &mut self.solid_cards {
                card.dirty = true;
            }
        }
        true
    }
    /// Top inset occupied by the toolkit's client-side titlebar when the
    /// compositor does not provide server-side decorations (0 otherwise).
    pub fn content_top(&self) -> i32 {
        if self.client_decorated() {
            Self::TITLE_HEIGHT as i32
        } else {
            0
        }
    }
    /// Set one temporary grouped overlay above all content planes, used by
    /// custom-painted menus and dialogs. `None` destroys and reclaims it.
    pub fn set_overlay(&mut self, rect: Option<Rect>) -> bool {
        if rect.is_some_and(|r| r.w == 0 || r.h == 0 || r.intersect(self.bounds()) != r) {
            return false;
        }
        if self.overlay_rect == rect {
            return true;
        }
        self.destroy_overlay();
        self.overlay_rect = rect;
        self.overlay_dirty = rect.is_some();
        true
    }
    fn destroy_overlay(&mut self) {
        let had = self.hybrid.as_ref().is_some_and(|h| h.overlay.is_some());
        if let Some(h) = self.hybrid.as_mut() {
            if let Some(plane) = h.overlay.take() {
                plane.destroy();
            }
        }
        if had && self.queue.roundtrip(&mut self.state).is_err() {
            // The connection will report the real error on the next dispatch.
        }
    }
    /// Repaint only the grouped overlay, without touching content panels.
    pub fn request_overlay_repaint(&mut self) {
        if self.overlay_rect.is_some() {
            self.overlay_dirty = true;
        }
    }
    /// One temporary drag ghost above all content planes. Changing only the
    /// position (same size) moves the existing subsurface without destroying
    /// its SHM buffers; a new size recreates it. `None` destroys it.
    pub fn set_ghost(&mut self, rect: Option<Rect>) -> bool {
        if self.hybrid.is_none() {
            return rect.is_none();
        }
        if rect.is_some_and(|r| r.w == 0 || r.h == 0 || r.intersect(self.bounds()) != r) {
            return false;
        }
        if self.ghost_rect == rect {
            return true;
        }
        let size_changed = match (self.ghost_rect, rect) {
            (Some(old), Some(new)) => old.w != new.w || old.h != new.h,
            _ => true,
        };
        if size_changed {
            self.destroy_ghost();
        }
        self.ghost_rect = rect;
        self.ghost_dirty = rect.is_some();
        true
    }
    fn destroy_ghost(&mut self) {
        let had = self.hybrid.as_ref().is_some_and(|h| h.ghost.is_some());
        if let Some(h) = self.hybrid.as_mut() {
            if let Some(plane) = h.ghost.take() {
                plane.destroy();
            }
        }
        if had && self.queue.roundtrip(&mut self.state).is_err() {
            // The connection will report the real error on the next dispatch.
        }
    }
    /// Repaint only the drag ghost plane without touching content panels.
    pub fn request_ghost_repaint(&mut self) {
        if self.ghost_rect.is_some() {
            self.ghost_dirty = true;
        }
    }
    /// Keep at most one SHM slot per plane. If the compositor still owns it,
    /// rendering is deferred until `wl_buffer.release`; this minimizes memory
    /// for event-driven applications at the cost of one frame of latency.
    pub fn set_single_buffer(&mut self, enabled: bool) {
        self.single_buffer = enabled;
    }
    fn hybrid_eligible(&self) -> bool {
        self.single_pixel_available()
            && self.state.globals.subcompositor.is_some()
            && self.state.globals.shm.is_some()
            && self.background.a == 255
            && self.shapes.len() == usize::from(self.independent.is_some())
            && self.texts.iter().all(|text| {
                text.color.a == 255
                    && (!self.client_decorated() || text.y >= Self::TITLE_HEIGHT as i32)
            })
    }
    fn make_plane(&self, bounds: Rect, input: bool) -> Plane {
        let q = self.queue.handle();
        let compositor = self.state.globals.compositor.as_ref().unwrap();
        let surface = compositor.create_surface(&q, ());
        if !input {
            // An empty region makes transparent glyphs pointer-transparent:
            // the text label over the button must not steal its click.
            let region = compositor.create_region(&q, ());
            surface.set_input_region(Some(&region));
            region.destroy();
        }
        let subsurface = self
            .state
            .globals
            .subcompositor
            .as_ref()
            .unwrap()
            .get_subsurface(&surface, &self.surface, &q, ());
        subsurface.set_position(bounds.x, bounds.y);
        subsurface.set_desync();
        Plane {
            surface,
            subsurface,
            slots: Vec::new(),
            bounds,
            commits: 0,
            raster_pixels: 0,
        }
    }
    fn text_bounds(&self) -> Rect {
        let mut bounds = Rect::new(0, 0, 0, 0);
        for text in &self.texts {
            let rect = text.bounds(self.text_scale).intersect(self.bounds());
            if rect.w == 0 || rect.h == 0 {
                continue;
            }
            bounds = if bounds.w == 0 {
                rect
            } else {
                bounds.union(rect)
            };
        }
        for shape in &self.decorations {
            if shape.solid_card.is_some() && self.hybrid.is_some() {
                continue;
            }
            let rect = shape.rect.intersect(self.bounds());
            if rect.w == 0 || rect.h == 0 {
                continue;
            }
            bounds = if bounds.w == 0 {
                rect
            } else {
                bounds.union(rect)
            };
        }
        bounds
    }
    fn content_bounds_in(&self, region: Rect) -> Rect {
        let region = region.intersect(self.bounds());
        let mut bounds = Rect::new(0, 0, 0, 0);
        for rect in self.texts.iter().map(|t| t.bounds(self.text_scale)).chain(
            self.decorations
                .iter()
                .filter(|shape| shape.solid_card.is_none() || self.hybrid.is_none())
                .map(|shape| shape.rect),
        ) {
            let rect = rect.intersect(region);
            if rect.w != 0 && rect.h != 0 {
                bounds = if bounds.w == 0 {
                    rect
                } else {
                    bounds.union(rect)
                };
            }
        }
        bounds
    }
    fn draw_content(
        canvas: &mut Canvas<'_>,
        bounds: Rect,
        scale: u32,
        decorations: &[Decoration],
        texts: &[Text],
    ) {
        for &shape in decorations {
            if shape.solid_card.is_some() {
                continue;
            }
            shape.paint(canvas, bounds, scale);
        }
        for text in texts {
            let x = text.x.saturating_sub(bounds.x).saturating_mul(scale as i32);
            let y = text.y.saturating_sub(bounds.y).saturating_mul(scale as i32);
            if let Some(font) = text.font {
                canvas.draw_text(&font, &text.value, x, y, text.color);
            } else {
                canvas.text(x, y, &text.value, text.color, 2 * scale);
            }
        }
    }
    fn render_plane(
        plane: &mut Plane,
        bounds: Rect,
        base: usize,
        shm: &wl_shm::WlShm,
        q: &QueueHandle<State>,
        max_slots: usize,
        draw: impl FnOnce(&mut Canvas<'_>),
    ) -> Result<bool> {
        let bytes = (bounds.w as usize)
            .checked_mul(bounds.h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("plane size overflow")?;
        if bytes > i32::MAX as usize || bounds.w > i32::MAX as u32 / 4 {
            return Err("plane too large for wl_shm".into());
        }
        let id = if let Some(id) = plane
            .slots
            .iter()
            .position(|s| !s.busy && s.width == bounds.w && s.height == bounds.h)
        {
            id
        } else if plane.slots.len() < max_slots {
            let id = plane.slots.len();
            plane
                .slots
                .push(slot(shm, q, bytes, bounds.w, bounds.h, base + id)?);
            id
        } else if let Some(id) = plane.slots.iter().position(|s| !s.busy) {
            let next = slot(shm, q, bytes, bounds.w, bounds.h, base + id)?;
            plane.slots[id].buffer.destroy();
            plane.slots[id] = next;
            id
        } else {
            return Ok(false);
        };
        let slot = &mut plane.slots[id];
        // A freshly ftruncate'd memfd reads as zero without committing any
        // physical pages. Do not fault transparent parts of sparse corner
        // strips or text planes merely to write the zeroes already there.
        if slot.initialized {
            slot.map.fill(0);
        }
        draw(&mut Canvas::new(&mut slot.map, bounds.w, bounds.h).ok_or("invalid plane canvas")?);
        slot.initialized = true;
        slot.busy = true;
        plane.surface.attach(Some(&slot.buffer), 0, 0);
        plane
            .surface
            .damage_buffer(0, 0, bounds.w as i32, bounds.h as i32);
        plane.surface.commit();
        plane.commits += 1;
        plane.raster_pixels += u64::from(bounds.w) * u64::from(bounds.h);
        Ok(true)
    }
    fn render_hybrid(&mut self, mut custom: Option<&mut CustomPainter<'_>>) -> Result<bool> {
        if self.dirty.is_empty()
            && !self.hybrid.as_ref().unwrap().title_dirty
            && !self.hybrid.as_ref().unwrap().text_dirty
            && !self.solid_cards.iter().any(|card| card.dirty)
            && !self.overlay_dirty
            && !self.ghost_dirty
        {
            return Ok(false);
        }
        let q = self.queue.handle();
        let root = self.solid.is_none()
            || self.dirty.layout_invalid()
            || self.hybrid.as_ref().unwrap().background != self.background;
        let mut parent_commit = root;
        let shm = self.state.globals.shm.as_ref().unwrap();
        let text_bounds = self.text_bounds();
        let title_bounds = Rect::new(0, 0, self.width, Self::TITLE_HEIGHT.min(self.height));
        for i in 0..self.solid_cards.len() {
            if !self.solid_cards[i].dirty {
                continue;
            }
            let color = self.solid_cards[i].color;
            let needs_buffer = self.solid_cards[i].attached_color != color
                && !self.solid_cards[i]
                    .buffers
                    .iter()
                    .any(|(cached, _)| *cached == color);
            let next = needs_buffer.then(|| self.pixel_buffer(color));
            let card = &mut self.solid_cards[i];
            if card.attached_color != color {
                if let Some(next) = next {
                    if card.buffers.len() >= 8 {
                        let (_, old) = card.buffers.remove(0);
                        old.destroy();
                    }
                    card.buffers.push((color, next));
                }
                let buffer = &card
                    .buffers
                    .iter()
                    .find(|(cached, _)| *cached == color)
                    .unwrap()
                    .1;
                card.surface.attach(Some(buffer), 0, 0);
                card.surface.damage_buffer(0, 0, 1, 1);
                card.surface.commit();
                card.attached_color = color;
            }
            for corner in 0..4 {
                let bounds = self.solid_cards[i].corner_bounds(corner);
                if self.solid_cards[i].corners[corner].is_none() {
                    let plane = self.make_plane(bounds, false);
                    self.solid_cards[i].corners[corner] = Some(plane);
                    parent_commit = true;
                }
                let card = &mut self.solid_cards[i];
                let plane = card.corners[corner].as_mut().unwrap();
                plane.surface.set_buffer_scale(self.text_scale as i32);
                let scale = self.text_scale;
                let w = card
                    .rect
                    .w
                    .checked_mul(scale)
                    .ok_or("card width overflow")?;
                let h = card
                    .rect
                    .h
                    .checked_mul(scale)
                    .ok_or("card height overflow")?;
                let corner_size = card
                    .radius
                    .checked_mul(scale)
                    .ok_or("card corner size overflow")?;
                let x = if corner % 2 == 1 {
                    -((w - corner_size) as i32)
                } else {
                    0
                };
                let y = if corner >= 2 {
                    -((h - corner_size) as i32)
                } else {
                    0
                };
                if !Self::render_plane(
                    plane,
                    Rect::new(0, 0, corner_size, corner_size),
                    160 + i * 16 + corner * 4,
                    shm,
                    &q,
                    if self.single_buffer { 1 } else { 4 },
                    |canvas| {
                        canvas.rounded_cutouts(
                            Rect::new(x, y, w, h),
                            corner_size,
                            card.color,
                            card.backdrop,
                        );
                    },
                )? {
                    return Ok(false);
                }
            }
            self.solid_cards[i].dirty = false;
        }
        if self.client_decorated() && self.hybrid.as_ref().unwrap().title_dirty {
            if self.hybrid.as_ref().unwrap().title.is_none() {
                let plane = self.make_plane(title_bounds, true);
                self.hybrid.as_mut().unwrap().title = Some(plane);
                parent_commit = true;
            }
            let plane = self.hybrid.as_mut().unwrap().title.as_mut().unwrap();
            plane.bounds = title_bounds;
            let title = if self.title_text_enabled {
                &self.title
            } else {
                ""
            };
            if !Self::render_plane(
                plane,
                title_bounds,
                16,
                shm,
                &q,
                if self.single_buffer { 1 } else { 4 },
                |canvas| {
                    Self::draw_frame(
                        canvas,
                        title_bounds.w,
                        title_bounds.h,
                        title,
                        Rect::new(0, 0, title_bounds.w, title_bounds.h),
                    );
                },
            )? {
                return Ok(false);
            }
            self.hybrid.as_mut().unwrap().title_dirty = false;
        } else if !self.client_decorated() && self.hybrid.as_ref().unwrap().title_dirty {
            if let Some(plane) = self.hybrid.as_mut().unwrap().title.as_ref() {
                plane.surface.attach(None, 0, 0);
                plane.surface.commit();
            }
            self.hybrid.as_mut().unwrap().title_dirty = false;
        }
        if !self.hybrid.as_ref().unwrap().regions.is_empty() {
            let count = self.hybrid.as_ref().unwrap().regions.len();
            for index in 0..count {
                let region = self.hybrid.as_ref().unwrap().regions[index];
                let bounds = if custom.is_some() {
                    region.intersect(self.bounds())
                } else {
                    self.content_bounds_in(region)
                };
                if !self.hybrid.as_ref().unwrap().text_dirty
                    || (!self.dirty.layout_invalid()
                        && !self.dirty.regions().iter().any(|dirty| {
                            let intersect = dirty.intersect(region);
                            intersect.w != 0 && intersect.h != 0
                        }))
                {
                    continue;
                }
                if bounds.w == 0 || bounds.h == 0 {
                    if let Some(plane) = self.hybrid.as_mut().unwrap().panels[index].as_ref() {
                        plane.surface.attach(None, 0, 0);
                        plane.surface.commit();
                    }
                    continue;
                }
                if self.hybrid.as_ref().unwrap().panels[index].is_none() {
                    let plane = self.make_plane(bounds, false);
                    self.hybrid.as_mut().unwrap().panels[index] = Some(plane);
                    parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().panels[index]
                    .as_mut()
                    .unwrap();
                plane.surface.set_buffer_scale(self.text_scale as i32);
                if plane.bounds.x != bounds.x || plane.bounds.y != bounds.y {
                    plane.subsurface.set_position(bounds.x, bounds.y);
                    parent_commit = true;
                }
                plane.bounds = bounds;
                let scale = self.text_scale;
                let physical = Rect::new(
                    0,
                    0,
                    bounds.w.checked_mul(scale).ok_or("panel width overflow")?,
                    bounds.h.checked_mul(scale).ok_or("panel height overflow")?,
                );
                let max_slots = if self.single_buffer { 1 } else { 4 };
                if let Some(paint) = custom.as_deref_mut() {
                    if !Self::render_plane(
                        plane,
                        physical,
                        40 + index * 4,
                        shm,
                        &q,
                        max_slots,
                        |canvas| {
                            paint(canvas, bounds, scale);
                        },
                    )? {
                        return Ok(false);
                    }
                } else {
                    let texts = &self.texts;
                    let decorations = &self.decorations;
                    if !Self::render_plane(
                        plane,
                        physical,
                        40 + index * 4,
                        shm,
                        &q,
                        max_slots,
                        |canvas| {
                            canvas.clip(Rect::new(
                                (region.x - bounds.x).saturating_mul(scale as i32),
                                (region.y - bounds.y).saturating_mul(scale as i32),
                                region.w.saturating_mul(scale),
                                region.h.saturating_mul(scale),
                            ));
                            Self::draw_content(canvas, bounds, scale, decorations, texts);
                        },
                    )? {
                        return Ok(false);
                    }
                }
            }
            self.hybrid.as_mut().unwrap().text_dirty = false;
        } else if text_bounds.w > 0 && text_bounds.h > 0 && self.hybrid.as_ref().unwrap().text_dirty
        {
            if self.hybrid.as_ref().unwrap().text.is_none() {
                let plane = self.make_plane(text_bounds, false);
                self.hybrid.as_mut().unwrap().text = Some(plane);
                parent_commit = true;
            }
            let plane = self.hybrid.as_mut().unwrap().text.as_mut().unwrap();
            plane.surface.set_buffer_scale(self.text_scale as i32);
            if plane.bounds.x != text_bounds.x || plane.bounds.y != text_bounds.y {
                plane.subsurface.set_position(text_bounds.x, text_bounds.y);
                parent_commit = true;
            }
            plane.bounds = text_bounds;
            let texts = &self.texts;
            let decorations = &self.decorations;
            let scale = self.text_scale;
            let physical = Rect::new(
                0,
                0,
                text_bounds
                    .w
                    .checked_mul(scale)
                    .ok_or("text plane width overflow")?,
                text_bounds
                    .h
                    .checked_mul(scale)
                    .ok_or("text plane height overflow")?,
            );
            if !Self::render_plane(
                plane,
                physical,
                32,
                shm,
                &q,
                if self.single_buffer { 1 } else { 4 },
                |canvas| {
                    Self::draw_content(canvas, text_bounds, scale, decorations, texts);
                },
            )? {
                return Ok(false);
            }
            self.hybrid.as_mut().unwrap().text_dirty = false;
        } else if text_bounds.w == 0 {
            if let Some(plane) = self.hybrid.as_mut().unwrap().text.as_ref() {
                plane.surface.attach(None, 0, 0);
                plane.surface.commit();
            }
            self.hybrid.as_mut().unwrap().text_dirty = false;
        }
        if self.ghost_dirty {
            let paint = custom.as_mut().map(|paint| &mut **paint);
            if let (Some(ghost_rect), Some(paint)) = (self.ghost_rect, paint) {
                let scale = self.text_scale;
                let physical = Rect::new(
                    0,
                    0,
                    ghost_rect
                        .w
                        .checked_mul(scale)
                        .ok_or("ghost width overflow")?,
                    ghost_rect
                        .h
                        .checked_mul(scale)
                        .ok_or("ghost height overflow")?,
                );
                if self.hybrid.as_ref().unwrap().ghost.is_none() {
                    let plane = self.make_plane(ghost_rect, false);
                    self.hybrid.as_mut().unwrap().ghost = Some(plane);
                    parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().ghost.as_mut().unwrap();
                plane.surface.set_buffer_scale(scale as i32);
                if plane.bounds.x != ghost_rect.x || plane.bounds.y != ghost_rect.y {
                    plane
                        .subsurface
                        .set_position(ghost_rect.x, ghost_rect.y);
                    parent_commit = true;
                }
                plane.bounds = ghost_rect;
                if !Self::render_plane(
                    plane,
                    physical,
                    140,
                    shm,
                    &q,
                    if self.single_buffer { 1 } else { 4 },
                    |canvas| paint(canvas, ghost_rect, scale),
                )? {
                    return Ok(false);
                }
            }
            self.ghost_dirty = false;
        }
        if self.overlay_dirty {
            if let (Some(overlay_rect), Some(paint)) = (self.overlay_rect, custom) {
                let scale = self.text_scale;
                let physical = Rect::new(
                    0,
                    0,
                    overlay_rect
                        .w
                        .checked_mul(scale)
                        .ok_or("overlay width overflow")?,
                    overlay_rect
                        .h
                        .checked_mul(scale)
                        .ok_or("overlay height overflow")?,
                );
                if self.hybrid.as_ref().unwrap().overlay.is_none() {
                    let plane = self.make_plane(overlay_rect, false);
                    self.hybrid.as_mut().unwrap().overlay = Some(plane);
                    parent_commit = true;
                }
                let plane = self.hybrid.as_mut().unwrap().overlay.as_mut().unwrap();
                plane.surface.set_buffer_scale(scale as i32);
                if plane.bounds.x != overlay_rect.x || plane.bounds.y != overlay_rect.y {
                    plane
                        .subsurface
                        .set_position(overlay_rect.x, overlay_rect.y);
                    parent_commit = true;
                }
                plane.bounds = overlay_rect;
                if !Self::render_plane(
                    plane,
                    physical,
                    136,
                    shm,
                    &q,
                    if self.single_buffer { 1 } else { 4 },
                    |canvas| paint(canvas, overlay_rect, scale),
                )? {
                    return Ok(false);
                }
                self.overlay_dirty = false;
            }
        }
        if root {
            let buffer = self.pixel_buffer(self.background);
            self.viewport
                .as_ref()
                .unwrap()
                .set_destination(self.width as i32, self.height as i32);
            self.surface.attach(Some(&buffer), 0, 0);
            self.surface.damage_buffer(0, 0, 1, 1);
            if let Some(old) = self.solid.replace(buffer) {
                old.destroy();
            }
            self.hybrid.as_mut().unwrap().background = self.background;
        }
        if parent_commit {
            self.surface.commit();
        }
        self.dirty.clear();
        Ok(true)
    }
    fn release_slot(&mut self, id: usize) {
        let slot = match id {
            0..=15 => self.slots.get_mut(id),
            16..=19 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.title.as_mut())
                .and_then(|p| p.slots.get_mut(id - 16)),
            32..=35 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.text.as_mut())
                .and_then(|p| p.slots.get_mut(id - 32)),
            40..=135 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.panels.get_mut((id - 40) / 4))
                .and_then(Option::as_mut)
                .and_then(|p| p.slots.get_mut((id - 40) % 4)),
            136..=139 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.overlay.as_mut())
                .and_then(|p| p.slots.get_mut(id - 136)),
            140..=143 => self
                .hybrid
                .as_mut()
                .and_then(|h| h.ghost.as_mut())
                .and_then(|p| p.slots.get_mut(id - 140)),
            160..=287 => self
                .solid_cards
                .get_mut((id - 160) / 16)
                .and_then(|card| card.corners[((id - 160) % 16) / 4].as_mut())
                .and_then(|p| p.slots.get_mut((id - 160) % 4)),
            _ => None,
        };
        if let Some(slot) = slot {
            slot.busy = false;
        }
    }
    fn client_decorated(&self) -> bool {
        !self.borderless && !self.state.server_decorated
    }
    fn decoration_updated(&mut self) {
        if !self.state.decoration_changed {
            return;
        }
        self.state.decoration_changed = false;
        if self.client_decorated() {
            if let Some(id) = self
                .independent
                .as_ref()
                .filter(|child| self.shapes[child.id].rect.y < Self::TITLE_HEIGHT as i32)
                .map(|child| child.id)
            {
                self.demote_independent(id);
            }
        }
        self.dirty.layout(self.bounds());
        if let Some(hybrid) = &mut self.hybrid {
            hybrid.title_dirty = true;
            hybrid.text_dirty = true;
        }
    }
    fn touch_position(&self, surface: &wl_surface::WlSurface, x: f64, y: f64) -> Option<(f64, f64)> {
        let origin = if surface == &self.surface {
            (0, 0)
        } else if let Some((_, rect)) = self
            .state
            .independent_surface
            .as_ref()
            .filter(|(s, _)| s == surface)
        {
            (rect.x, rect.y)
        } else if let Some(card) = self.solid_cards.iter().find(|card| &card.surface == surface) {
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
            } else if let Some(plane) = hybrid
                .panels
                .iter()
                .flatten()
                .find(|plane| &plane.surface == surface)
            {
                (plane.bounds.x, plane.bounds.y)
            } else {
                return None;
            }
        } else {
            return None;
        };
        Some((x + f64::from(origin.0), y + f64::from(origin.1)))
    }

    fn handle_press(&mut self, serial: u32, x: f64, y: f64) -> bool {
        if self.borderless {
            if let Some(edge) = resize_edge(self.width, self.height, x, y) {
                if let Some(seat) = &self.state.globals.seat {
                    self.toplevel.resize(seat, serial, edge);
                }
                return true;
            }
            if self
                .borderless_move_zone
                .is_some_and(|zone| zone.contains(x, y))
            {
                if let Some(seat) = &self.state.globals.seat {
                    self.toplevel._move(seat, serial);
                }
                return true;
            }
            return false;
        }
        if !self.client_decorated() {
            return false;
        }
        match frame_action(self.width, self.height, x, y) {
            FrameAction::Content => false,
            FrameAction::Close => {
                self.state.close = true;
                true
            }
            FrameAction::Move => {
                if let Some(seat) = &self.state.globals.seat {
                    self.toplevel._move(seat, serial);
                }
                true
            }
            FrameAction::Resize(edge) => {
                if let Some(seat) = &self.state.globals.seat {
                    self.toplevel.resize(seat, serial, edge);
                }
                true
            }
        }
    }
    fn draw_frame(canvas: &mut Canvas<'_>, width: u32, height: u32, title: &str, region: Rect) {
        let bounds = Rect::new(0, 0, width, height);
        canvas.fill(
            Rect::new(0, 0, width, Self::TITLE_HEIGHT.min(height)),
            Color::rgb(51, 54, 62),
        );
        canvas.fill(
            Rect::new(0, Self::TITLE_HEIGHT as i32 - 1, width, 1),
            Color::rgb(80, 84, 94),
        );
        canvas.clip(region.intersect(Rect::new(
            0,
            0,
            width.saturating_sub(40),
            Self::TITLE_HEIGHT,
        )));
        canvas.text(12, 9, title, Color::rgb(237, 238, 240), 2);
        canvas.clip(region);
        let close = Rect::new((width.saturating_sub(33)) as i32, 4, 29, 24);
        canvas.fill(close, Color::rgb(145, 58, 58));
        // A minimal X: no font, image decoder or rasterizer dependency.
        for i in 0..9 {
            canvas.fill(
                Rect::new(close.x + 9 + i, 11 + i, 2, 2),
                Color::rgb(255, 255, 255),
            );
            canvas.fill(
                Rect::new(close.x + 17 - i, 11 + i, 2, 2),
                Color::rgb(255, 255, 255),
            );
        }
        canvas.border(bounds, 1, Color::rgb(80, 84, 94));
    }
    fn pixel_buffer(&self, color: Color) -> wl_buffer::WlBuffer {
        let q = self.queue.handle();
        self.state
            .globals
            .pixel
            .as_ref()
            .unwrap()
            .create_u32_rgba_buffer(
                u32::from(color.r) * 0x01010101,
                u32::from(color.g) * 0x01010101,
                u32::from(color.b) * 0x01010101,
                u32::MAX,
                &q,
                usize::MAX,
            )
    }
    pub fn new(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner(title, width, height, false)
    }
    /// A frameless xdg_toplevel. The app must provide its own close control;
    /// edges remain resizable and an optional drag region can move the window.
    pub fn new_borderless(width: u32, height: u32) -> Result<Self> {
        Self::new_inner("", width, height, true)
    }
    /// Set compositor metadata without adding a visible titlebar.
    pub fn set_window_title(&mut self, title: &str) {
        self.title = title.to_owned();
        self.toplevel.set_title(title.to_owned());
    }
    pub fn set_app_id(&mut self, app_id: &str) {
        self.toplevel.set_app_id(app_id.to_owned());
    }
    /// Logical rectangle where a borderless window can be dragged. Edge
    /// resize grips are always active independent of this rectangle.
    pub fn set_borderless_move_zone(&mut self, zone: Option<Rect>) {
        self.borderless_move_zone =
            zone.filter(|rect| rect.w > 0 && rect.h > 0 && rect.intersect(self.bounds()) == *rect);
    }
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
            canvas.rounded_rect(
                Rect::new(0, 0, width, height),
                9,
                Color::rgb(53, 132, 228),
            );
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
                wl_data_device_manager::DndAction::Copy
                    | wl_data_device_manager::DndAction::Move
            } else {
                wl_data_device_manager::DndAction::Copy
            };
            source.set_actions(actions);
        }
        self.state.drag_action = None;
        self.state
            .data_device
            .as_ref()
            .unwrap()
            .start_drag(Some(&source), &self.surface, Some(&icon_surface), serial);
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
    fn new_inner(title: &str, width: u32, height: u32, borderless: bool) -> Result<Self> {
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err("window dimensions must fit positive Wayland coordinates".into());
        }
        let conn = Connection::connect_to_env()?;
        let mut queue = conn.new_event_queue::<State>();
        let q = queue.handle();
        let display = conn.display();
        let _registry = display.get_registry(&q, ());
        let mut state = State::default();
        queue.roundtrip(&mut state)?;
        let compositor = state
            .globals
            .compositor
            .as_ref()
            .ok_or("wl_compositor missing")?;
        let wm = state.globals.wm.as_ref().ok_or("xdg_wm_base missing")?;
        let surface = compositor.create_surface(&q, ());
        let xdg_surface = wm.get_xdg_surface(&surface, &q, ());
        let toplevel = xdg_surface.get_toplevel(&q, ());
        toplevel.set_title(title.to_owned());
        toplevel.set_app_id("rgui".to_owned());
        let decoration = state
            .globals
            .decoration_manager
            .as_ref()
            .filter(|_| !borderless)
            .map(|manager| {
                let decoration = manager.get_toplevel_decoration(&toplevel, &q, ());
                decoration.set_mode(zxdg_toplevel_decoration_v1::Mode::ServerSide);
                decoration
            });
        let viewport = state
            .globals
            .viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, &q, ()));
        surface.commit();
        while !state.configured {
            queue.blocking_dispatch(&mut state)?;
        }
        queue.roundtrip(&mut state)?;
        if let (Some(manager), Some(seat)) = (
            state.globals.data_device_manager.as_ref(),
            state.globals.seat.as_ref(),
        ) {
            state.data_device = Some(manager.get_data_device(seat, &q, ()));
        }
        let (drop_reader, drop_writer) = UnixStream::pair()?;
        drop_reader.set_nonblocking(true)?;
        state.drop_wake = Some(drop_writer);
        state.drop_queue = Some(Arc::new(Mutex::new(Vec::new())));
        let mut dirty = Dirty::default();
        dirty.layout(Rect::new(0, 0, width, height));
        Ok(Self {
            conn,
            queue,
            state,
            surface,
            xdg_surface,
            toplevel,
            decoration,
            viewport,
            solid: None,
            slots: Vec::new(),
            width,
            height,
            background: Color::rgb(20, 20, 20),
            title: title.to_owned(),
            title_text_enabled: std::env::var_os("RGUI_DISABLE_TITLE_TEXT").is_none(),
            borderless,
            borderless_move_zone: None,
            shapes: Vec::new(),
            decorations: Vec::new(),
            texts: Vec::new(),
            text_scale: 1,
            single_buffer: false,
            dirty,
            independent: None,
            solid_cards: Vec::new(),
            hybrid: None,
            press_scratch: Vec::new(),
            key_scratch: Vec::new(),
            scroll_scratch: Vec::new(),
            right_scratch: Vec::new(),
            motion_scratch: Vec::new(),
            touch_scratch: Vec::new(),
            overlay_rect: None,
            overlay_dirty: false,
            ghost_rect: None,
            ghost_dirty: false,
            wake_deadline: None,
            drop_reader: Some(drop_reader),
        })
    }
    pub fn set_background(&mut self, color: Color) {
        if self.background != color {
            for card in &mut self.solid_cards {
                if card.follows_root {
                    card.backdrop = color;
                    card.dirty = true;
                }
            }
            self.background = color;
            self.dirty.content(self.bounds());
        }
    }
    /// Wake `run_state` once at this instant, invoking its wake callback.
    /// `None` cancels the pending deadline. No timer runs when unset.
    pub fn set_wake_deadline(&mut self, deadline: Option<Instant>) {
        self.wake_deadline = deadline;
    }
    pub fn add_rect(&mut self, rect: Rect, color: Color) -> usize {
        self.shapes.push(Shape {
            rect,
            color,
            clip: None,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        self.shapes.len() - 1
    }
    /// Add a retained antialiased rounded rectangle to the shared content
    /// plane. Returns an ID for `set_decoration_color`.
    pub fn add_rounded_rect(&mut self, rect: Rect, radius: u32, color: Color) -> usize {
        let id = self.decorations.len();
        self.decorations.push(Decoration {
            rect,
            radius,
            color,
            circle: false,
            solid_card: None,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
        id
    }
    /// An opaque rounded card over an opaque uniform backdrop. One single-pixel
    /// buffer stretches over its body; only four radius-sized corner squares
    /// use SHM. Can be recolored through `set_decoration_color`. Returns the
    /// decoration ID, or `None` when fallback raster is required.
    /// Call before the first render so content planes stack above it.
    pub fn add_solid_card(
        &mut self,
        rect: Rect,
        radius: u32,
        color: Color,
        backdrop: Color,
    ) -> Option<usize> {
        if self.solid_cards.len() >= 8
            || self.hybrid.is_none()
            || self.solid.is_some()
            || color.a != 255
            || backdrop.a != 255
            || radius == 0
            || radius > rect.w / 2
            || radius > rect.h / 2
            || rect.w == 0
            || rect.h == 0
            || rect.intersect(self.bounds()) != rect
            || self.state.globals.subcompositor.is_none()
            || !self.single_pixel_available()
        {
            return None;
        }
        let q = self.queue.handle();
        let compositor = self.state.globals.compositor.as_ref().unwrap();
        let surface = compositor.create_surface(&q, ());
        let region = compositor.create_region(&q, ());
        surface.set_input_region(Some(&region));
        region.destroy();
        let subsurface = self
            .state
            .globals
            .subcompositor
            .as_ref()
            .unwrap()
            .get_subsurface(&surface, &self.surface, &q, ());
        subsurface.set_position(rect.x, rect.y);
        subsurface.set_desync();
        let viewport = self
            .state
            .globals
            .viewporter
            .as_ref()
            .unwrap()
            .get_viewport(&surface, &q, ());
        viewport.set_destination(rect.w as i32, rect.h as i32);
        let buffer = self.pixel_buffer(color);
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, 1, 1);
        surface.commit();
        self.surface.commit();
        let card_index = self.solid_cards.len();
        let decoration = self.decorations.len();
        self.solid_cards.push(SolidCard {
            surface,
            subsurface,
            viewport,
            buffers: vec![(color, buffer)],
            attached_color: color,
            rect,
            radius,
            color,
            backdrop,
            follows_root: backdrop == self.background,
            corners: [None, None, None, None],
            dirty: true,
        });
        self.decorations.push(Decoration {
            rect,
            radius,
            color,
            circle: false,
            solid_card: Some(card_index),
        });
        self.dirty.content(rect);
        Some(decoration)
    }
    /// Add a circular decoration; `x, y` are its top-left, not its center.
    pub fn add_circle(&mut self, x: i32, y: i32, diameter: u32, color: Color) -> usize {
        let id = self.decorations.len();
        let rect = Rect::new(x, y, diameter, diameter);
        self.decorations.push(Decoration {
            rect,
            radius: diameter / 2,
            color,
            circle: true,
            solid_card: None,
        });
        self.dirty.content(rect.intersect(self.bounds()));
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
        id
    }
    /// Recolor a decoration without touching the single-pixel background.
    pub fn set_decoration_color(&mut self, id: usize, color: Color) {
        if let Some(shape) = self.decorations.get_mut(id) {
            if shape.color != color {
                shape.color = color;
                if let Some(card_index) = shape.solid_card {
                    let card = &mut self.solid_cards[card_index];
                    card.color = color;
                    card.dirty = true;
                } else {
                    self.dirty.content(shape.rect.intersect(self.bounds()));
                    if let Some(h) = &mut self.hybrid {
                        h.text_dirty = true;
                    }
                }
            }
        }
    }
    /// Request termination from a click callback in a borderless app.
    pub fn close(&mut self) {
        self.state.close = true;
    }
    /// Retained bitmap text; IDs are separate from rectangle IDs. ASCII
    /// letters/digits/basic punctuation; other characters become '?'.
    pub fn add_text(&mut self, x: i32, y: i32, value: &str, color: Color) -> usize {
        let id = self.texts.len();
        let text = Text {
            x,
            y,
            value: value.to_owned(),
            color,
            font: None,
        };
        self.dirty
            .content(text.bounds(self.text_scale).intersect(self.bounds()));
        self.texts.push(text);
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
        id
    }
    /// Opt-in compiled text. `y` is the baseline; `font` must outlive the app.
    /// Select an exact physical-pixel strike using `Font::strike`.
    pub fn add_compiled_text(
        &mut self,
        font: Strike<'static>,
        x: i32,
        y: i32,
        value: &str,
        color: Color,
    ) -> usize {
        let id = self.texts.len();
        let text = Text {
            x,
            y,
            value: value.to_owned(),
            color,
            font: Some(font),
        };
        self.dirty
            .content(text.bounds(self.text_scale).intersect(self.bounds()));
        self.texts.push(text);
        if let Some(h) = &mut self.hybrid {
            h.text_dirty = true;
        }
        id
    }
    pub fn set_text(&mut self, id: usize, value: &str) {
        if let Some(text) = self.texts.get_mut(id) {
            if text.value == value {
                return;
            }
            let old = text.bounds(self.text_scale);
            text.value.clear();
            text.value.push_str(value);
            let bounds = text.bounds(self.text_scale);
            self.dirty
                .content(old.union(bounds).intersect(self.bounds()));
            if let Some(h) = &mut self.hybrid {
                h.text_dirty = true;
            }
        }
    }
    pub fn set_text_color(&mut self, id: usize, color: Color) {
        if let Some(text) = self.texts.get_mut(id) {
            if text.color != color {
                text.color = color;
                self.dirty
                    .content(text.bounds(self.text_scale).intersect(self.bounds()));
                if let Some(h) = &mut self.hybrid {
                    h.text_dirty = true;
                }
            }
        }
    }
    /// Switch an existing compiled label to another precompiled physical size.
    /// Clients should call this when the output scale changes.
    pub fn set_text_strike(&mut self, id: usize, font: Strike<'static>) {
        if let Some(text) = self.texts.get_mut(id) {
            if text.font.is_none() {
                return;
            }
            let old = text.bounds(self.text_scale);
            text.font = Some(font);
            let changed = old.union(text.bounds(self.text_scale));
            self.dirty.content(changed.intersect(self.bounds()));
            if let Some(h) = &mut self.hybrid {
                h.text_dirty = true;
            }
        }
    }
    /// One opaque, independently updated rectangle above the raster parent.
    /// Falls back to the parent when a required global is absent. A single
    /// subsurface is intentionally supported: it is not a per-widget strategy.
    pub fn add_independent_rect(&mut self, rect: Rect, color: Color) -> usize {
        if self.independent.is_some()
            || color.a != 255
            || rect.w == 0
            || rect.h == 0
            || (self.client_decorated() && rect.y < Self::TITLE_HEIGHT as i32)
            || rect.w > i32::MAX as u32
            || rect.h > i32::MAX as u32
            || rect.intersect(self.bounds()) != rect
            || self.state.globals.subcompositor.is_none()
            || !self.single_pixel_available()
        {
            return self.add_rect(rect, color);
        }
        let q = self.queue.handle();
        let surface = self
            .state
            .globals
            .compositor
            .as_ref()
            .unwrap()
            .create_surface(&q, ());
        let subsurface = self
            .state
            .globals
            .subcompositor
            .as_ref()
            .unwrap()
            .get_subsurface(&surface, &self.surface, &q, ());
        subsurface.set_position(rect.x, rect.y);
        subsurface.set_desync();
        let viewport = self
            .state
            .globals
            .viewporter
            .as_ref()
            .unwrap()
            .get_viewport(&surface, &q, ());
        viewport.set_destination(rect.w as i32, rect.h as i32);
        let buffer = self.pixel_buffer(color);
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, 1, 1);
        surface.commit();
        let id = self.shapes.len();
        self.shapes.push(Shape {
            rect,
            color,
            clip: None,
        });
        self.state.independent_surface = Some((surface.clone(), rect));
        self.independent = Some(Independent {
            surface,
            subsurface,
            viewport,
            buffers: vec![(color, buffer)],
            id,
        });
        // Apply the initial synchronized child state; subsequent commits are
        // desynchronized and do not wake or redraw the parent.
        self.surface.commit();
        id
    }
    fn demote_independent(&mut self, id: usize) {
        if self.independent.as_ref().is_none_or(|child| child.id != id) {
            return;
        }
        let child = self.independent.take().unwrap();
        self.state.independent_surface = None;
        for (_, buffer) in child.buffers {
            buffer.destroy();
        }
        child.viewport.destroy();
        child.subsurface.destroy();
        child.surface.destroy();
        self.dirty.content(self.shapes[id].rect);
    }
    pub fn set_clip(&mut self, id: usize, clip: Rect) {
        self.demote_independent(id);
        if let Some(shape) = self.shapes.get_mut(id) {
            let old = shape.rect;
            shape.clip = Some(clip);
            self.dirty.content(old.intersect(self.bounds()));
        }
    }
    pub fn set_color(&mut self, id: usize, color: Color) {
        if color.a != 255 {
            self.demote_independent(id);
        }
        if let Some(shape) = self.shapes.get_mut(id) {
            if shape.color != color {
                shape.color = color;
                if self
                    .independent
                    .as_ref()
                    .is_some_and(|child| child.id == id)
                {
                    if !self
                        .independent
                        .as_ref()
                        .unwrap()
                        .buffers
                        .iter()
                        .any(|(c, _)| *c == color)
                    {
                        let next = self.pixel_buffer(color);
                        let child = self.independent.as_mut().unwrap();
                        if child.buffers.len() >= 8 {
                            let (_, old) = child.buffers.remove(0);
                            old.destroy();
                        }
                        child.buffers.push((color, next));
                    }
                    let child = self.independent.as_ref().unwrap();
                    let buffer = &child.buffers.iter().find(|(c, _)| *c == color).unwrap().1;
                    child.surface.attach(Some(buffer), 0, 0);
                    child.surface.damage_buffer(0, 0, 1, 1);
                    child.surface.commit();
                    return;
                }
                self.dirty.content(shape.rect.intersect(self.bounds()));
            }
        }
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }
    /// On-demand diagnostics; never invoked from the normal render loop.
    /// `busy` means not yet processed as released by this client. A release
    /// already queued in State is reported separately, not as reusable.
    pub fn print_render_diagnostics(&self) {
        let h = self.hybrid.as_ref();
        let planes = h.map_or(0, |h| {
            usize::from(h.title.is_some())
                + usize::from(h.text.is_some())
                + h.panels.iter().filter(|p| p.is_some()).count()
        }) + self
            .solid_cards
            .iter()
            .flat_map(|c| c.corners.iter())
            .filter(|p| p.is_some())
            .count();
        let shm = self.slots.len()
            + h.map_or(0, |h| {
                h.title.as_ref().map_or(0, |p| p.slots.len())
                    + h.text.as_ref().map_or(0, |p| p.slots.len())
                    + h.panels
                        .iter()
                        .flatten()
                        .map(|p| p.slots.len())
                        .sum::<usize>()
            })
            + self
                .solid_cards
                .iter()
                .flat_map(|c| c.corners.iter())
                .flatten()
                .map(|p| p.slots.len())
                .sum::<usize>();
        let pixels = usize::from(self.solid.is_some())
            + self.independent.as_ref().map_or(0, |i| i.buffers.len())
            + self.solid_cards.len();
        eprintln!("rgui_diag surfaces={} subsurfaces={} buffers={} single_pixel_buffers={} shm_buffers={} root_single_pixel={} independent_single_pixel={} shm_pools_live=0",
            1 + planes + usize::from(self.independent.is_some()) + self.solid_cards.len(),
            planes + usize::from(self.independent.is_some()) + self.solid_cards.len(),
            shm + pixels, pixels, shm,
            self.solid.is_some(), self.independent.is_some());
        let mut total = 0usize;
        let mut reusable = 0usize;
        let mut submitted = 0usize;
        let mut report = |name: &str,
                          bounds: Rect,
                          slots: &[Slot],
                          base: usize,
                          commits: u64,
                          raster_pixels: u64| {
            let bytes: usize = slots.iter().map(|s| s.map.len()).sum();
            total += bytes;
            for (i, slot) in slots.iter().enumerate() {
                if slot.busy {
                    submitted += slot.map.len();
                } else {
                    reusable += slot.map.len();
                }
                eprintln!("rgui_diag buffer={name}/{i} dimensions={}x{} mapped_bytes={} busy={} release_queued={}",
                    slot.width, slot.height, slot.map.len(), slot.busy,
                    self.state.released.contains(&(base + i)));
            }
            eprintln!("rgui_diag plane={name} logical=({},{} {}x{}) commits={commits} raster_pixels={raster_pixels} shm_bytes={bytes}",
                bounds.x, bounds.y, bounds.w, bounds.h);
        };
        if !self.slots.is_empty() {
            report("fallback", self.bounds(), &self.slots, 0, 0, 0);
        }
        if let Some(h) = h {
            if let Some(p) = &h.title {
                report("title", p.bounds, &p.slots, 16, p.commits, p.raster_pixels);
            }
            if let Some(p) = &h.text {
                report(
                    "content",
                    p.bounds,
                    &p.slots,
                    32,
                    p.commits,
                    p.raster_pixels,
                );
            }
            for (i, p) in h.panels.iter().enumerate() {
                if let Some(p) = p {
                    report(
                        &format!("panel-{i}"),
                        p.bounds,
                        &p.slots,
                        40 + 4 * i,
                        p.commits,
                        p.raster_pixels,
                    );
                }
            }
        }
        for (i, card) in self.solid_cards.iter().enumerate() {
            eprintln!(
                "rgui_diag solid_card={i} logical=({},{} {}x{}) single_pixel_buffer=1",
                card.rect.x, card.rect.y, card.rect.w, card.rect.h
            );
            for (corner, plane) in card.corners.iter().enumerate() {
                if let Some(p) = plane {
                    report(
                        &format!("card-{i}-{}", if corner == 0 { "top" } else { "bottom" }),
                        p.bounds,
                        &p.slots,
                        160 + i * 16 + corner * 4,
                        p.commits,
                        p.raster_pixels,
                    );
                }
            }
        }
        eprintln!("rgui_diag shm_mapped_bytes={total} submitted_bytes={submitted} reusable_bytes={reusable} release_events_queued={}",
            self.state.released.len());
    }
    pub fn shape(&self, id: usize) -> Option<Shape> {
        self.shapes.get(id).copied()
    }
    pub fn single_pixel_available(&self) -> bool {
        self.state.globals.pixel.is_some()
            && self.viewport.is_some()
            && std::env::var_os("RGUI_DISABLE_SINGLE_PIXEL").is_none()
    }
    fn render(&mut self) -> Result<bool> {
        if self.hybrid.is_some() {
            if self.hybrid_eligible() {
                return self.render_hybrid(None);
            }
            self.disable_hybrid();
        }
        if self.dirty.is_empty() || self.width == 0 || self.height == 0 {
            return Ok(false);
        }
        let q = self.queue.handle();
        let solid = !self.client_decorated()
            && self.texts.is_empty()
            && self.decorations.is_empty()
            && self.shapes.len() == usize::from(self.independent.is_some())
            && self.background.a == 255
            && self.single_pixel_available();
        if solid {
            let pixel = self.state.globals.pixel.as_ref().unwrap();
            let c = self.background;
            let buffer = pixel.create_u32_rgba_buffer(
                u32::from(c.r) * 0x01010101,
                u32::from(c.g) * 0x01010101,
                u32::from(c.b) * 0x01010101,
                u32::MAX,
                &q,
                usize::MAX,
            );
            if let Some(viewport) = &self.viewport {
                viewport.set_destination(self.width as i32, self.height as i32);
            }
            self.surface.attach(Some(&buffer), 0, 0);
            self.surface.damage_buffer(0, 0, 1, 1);
            self.surface.commit();
            if let Some(old) = self.solid.replace(buffer) {
                old.destroy();
            }
            self.dirty.clear();
            return Ok(true);
        }
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(-1, -1);
        }
        let bytes = usize::try_from(self.width)?
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("frame size overflow")?;
        if bytes > i32::MAX as usize
            || self.width > i32::MAX as u32 / 4
            || self.height > i32::MAX as u32
        {
            return Err("frame too large for wl_shm".into());
        }
        // Existing buffers of a different size remain alive until their release events arrive.
        let id = if let Some(id) = self
            .slots
            .iter()
            .position(|s| !s.busy && s.width == self.width && s.height == self.height)
        {
            id
        } else if let Some(id) = self.slots.iter().position(|s| !s.busy) {
            let shm = self.state.globals.shm.as_ref().ok_or("wl_shm missing")?;
            let replacement = slot(shm, &q, bytes, self.width, self.height, id)?;
            self.slots[id].buffer.destroy();
            self.slots[id] = replacement;
            id
        } else {
            if self.slots.len() >= 4 {
                return Ok(false);
            }
            let shm = self.state.globals.shm.as_ref().ok_or("wl_shm missing")?;
            let id = self.slots.len();
            self.slots
                .push(slot(shm, &q, bytes, self.width, self.height, id)?);
            id
        };
        let bounds = self.bounds();
        let client_decorated = self.client_decorated();
        let first_frame = !self.slots[id].initialized;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if index == id {
                if first_frame {
                    slot.pending.content(bounds);
                }
                for &region in self.dirty.regions() {
                    slot.pending.content(region);
                }
            } else if slot.width == self.width && slot.height == self.height {
                for &region in self.dirty.regions() {
                    slot.pending.content(region);
                }
                if slot.pending.regions().len() > 32 {
                    slot.pending.clear();
                    slot.pending.content(bounds);
                }
            }
        }
        let s = &mut self.slots[id];
        let mut canvas =
            Canvas::new(&mut s.map, self.width, self.height).ok_or("invalid canvas")?;
        for &region in s.pending.regions() {
            canvas.clip(region);
            canvas.fill(bounds, self.background);
            for (index, shape) in self.shapes.iter().enumerate() {
                if self
                    .independent
                    .as_ref()
                    .is_some_and(|child| child.id == index)
                {
                    continue;
                }
                canvas.clip(region.intersect(shape.clip.unwrap_or(bounds)));
                canvas.fill(shape.rect, shape.color);
            }
            canvas.clip(region);
            for &shape in &self.decorations {
                shape.paint(&mut canvas, Rect::new(0, 0, 0, 0), 1);
            }
            for text in &self.texts {
                canvas.clip(region);
                if let Some(font) = text.font {
                    canvas.draw_text(&font, &text.value, text.x, text.y, text.color);
                } else {
                    canvas.text(text.x, text.y, &text.value, text.color, 2);
                }
            }
            if client_decorated {
                canvas.clip(region);
                Self::draw_frame(
                    &mut canvas,
                    self.width,
                    self.height,
                    if self.title_text_enabled {
                        &self.title
                    } else {
                        ""
                    },
                    region,
                );
            }
        }
        s.pending.clear(); // Preserve the region vector's capacity across frames.
        s.initialized = true;
        s.busy = true;
        self.surface.attach(Some(&s.buffer), 0, 0);
        let switching_from_solid = self.solid.is_some();
        for &rect in self.dirty.regions() {
            let rect = rect.intersect(self.bounds());
            self.surface
                .damage_buffer(rect.x, rect.y, rect.w as i32, rect.h as i32);
        }
        if switching_from_solid || first_frame {
            self.surface
                .damage_buffer(0, 0, self.width as i32, self.height as i32);
        }
        self.dirty.clear();
        self.surface.commit();
        if let Some(old) = self.solid.take() {
            old.destroy();
        }
        Ok(true)
    }
    fn disable_hybrid(&mut self) {
        self.ghost_rect = None;
        self.ghost_dirty = false;
        for card in self.solid_cards.drain(..) {
            card.destroy();
        }
        if let Some(mut hybrid) = self.hybrid.take() {
            for plane in hybrid.panels.drain(..).flatten() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.overlay.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.ghost.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.text.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.title.take() {
                plane.destroy();
            }
            self.dirty.layout(self.bounds());
        }
    }
    /// Controlled updates for benchmarks. A roundtrip after each update
    /// ensures protocol processing, but also includes synchronization costs
    /// not incurred in the normal blocking event loop.
    pub fn benchmark_updates(
        &mut self,
        count: usize,
        update: impl FnMut(&mut Self, usize),
    ) -> Result<usize> {
        self.benchmark_updates_with_probe(count, update, |_| {})
    }
    /// The probe brackets the update and render/commit, excluding the
    /// synchronization roundtrip. Intended for allocation instrumentation.
    pub fn benchmark_updates_with_probe(
        &mut self,
        count: usize,
        mut update: impl FnMut(&mut Self, usize),
        mut probe: impl FnMut(bool),
    ) -> Result<usize> {
        if self.state.close {
            return Err("window closed".into());
        }
        self.render()?;
        self.queue.roundtrip(&mut self.state)?;
        let mut commits = 0;
        for n in 0..count {
            self.decoration_updated();
            let released = std::mem::take(&mut self.state.released);
            for &id in &released {
                self.release_slot(id);
            }
            self.state.released = released;
            self.state.released.clear();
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
            probe(true);
            update(self, n);
            let did_commit = self.render()? || self.independent.is_some();
            probe(false);
            if did_commit {
                commits += 1;
            }
            self.queue.roundtrip(&mut self.state)?;
            if self.state.close {
                break;
            }
        }
        Ok(commits)
    }
    fn render_custom(&mut self, paint: &mut CustomPainter<'_>) -> Result<bool> {
        if self.hybrid.is_some() {
            if self.hybrid_eligible() {
                return self.render_hybrid(Some(paint));
            }
            self.disable_hybrid();
        }
        if self.dirty.is_empty() || self.width == 0 || self.height == 0 {
            return Ok(false);
        }
        let bytes = usize::try_from(self.width)?
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("frame size overflow")?;
        if bytes > i32::MAX as usize {
            return Err("frame too large for wl_shm".into());
        }
        let q = self.queue.handle();
        let shm = self.state.globals.shm.as_ref().ok_or("wl_shm missing")?;
        let id = if let Some(id) = self
            .slots
            .iter()
            .position(|s| !s.busy && s.width == self.width && s.height == self.height)
        {
            id
        } else if let Some(id) = self.slots.iter().position(|s| !s.busy) {
            let next = slot(shm, &q, bytes, self.width, self.height, id)?;
            self.slots[id].buffer.destroy();
            self.slots[id] = next;
            id
        } else if self.slots.len() < if self.single_buffer { 1 } else { 4 } {
            let id = self.slots.len();
            self.slots
                .push(slot(shm, &q, bytes, self.width, self.height, id)?);
            id
        } else {
            return Ok(false);
        };
        let bounds = self.bounds();
        let slot = &mut self.slots[id];
        slot.map.fill(0);
        let mut canvas =
            Canvas::new(&mut slot.map, self.width, self.height).ok_or("invalid canvas")?;
        canvas.fill(bounds, self.background);
        paint(&mut canvas, bounds, 1);
        slot.initialized = true;
        slot.busy = true;
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface
            .damage_buffer(0, 0, self.width as i32, self.height as i32);
        self.surface.commit();
        self.dirty.clear();
        Ok(true)
    }
    fn wait_for_events(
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
            if wake_fd.is_none() && drop_fd.is_none() && self.wake_deadline.is_none() {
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
                    let timeout = self.wake_deadline.map_or(-1, |deadline| {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            0
                        } else {
                            remaining.as_millis().saturating_add(1).min(i32::MAX as u128) as i32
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
                        self.wake_deadline = None;
                        drop(guard);
                        wake(self);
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
                on_event(
                    state,
                    InputEvent::DragEnter { x, y, accepts },
                    &mut self,
                );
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
                    on_event(
                        state,
                        InputEvent::Resize {
                            width: w,
                            height: h,
                        },
                        &mut self,
                    );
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
            for i in 0..self.scroll_scratch.len() {
                let dy = self.scroll_scratch[i];
                let x = self.state.pointer.0;
                let y = self.state.pointer.1;
                on_event(state, InputEvent::Scroll { x, y, dy }, &mut self);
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
                    TouchEvent::Down { serial, surface, x, y } => {
                        if let Some((x, y)) = self.touch_position(&surface, x, y) {
                            if !self.handle_press(serial, x, y) {
                                on_event(
                                    state,
                                    InputEvent::TouchDown { serial, x, y },
                                    &mut self,
                                );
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
            self.render_custom(&mut painted)?;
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
                if let TouchEvent::Down { serial, surface, x, y } = self.touch_scratch[i].clone() {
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
impl Drop for App {
    fn drop(&mut self) {
        cleanup_drag_source(&mut self.state);
        if let Some(offer) = self.state.dnd_offer.take() {
            offer.offer.destroy();
        }
        if let Some(offer) = self.state.dropped_offer.take() {
            offer.destroy();
        }
        if let Some(device) = self.state.data_device.take() {
            if device.version() >= 2 {
                device.release();
            }
        }
        if let Some(mut hybrid) = self.hybrid.take() {
            for plane in hybrid.panels.drain(..).flatten() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.overlay.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.ghost.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.text.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.title.take() {
                plane.destroy();
            }
        }
        if let Some(child) = self.independent.take() {
            for (_, buffer) in child.buffers {
                buffer.destroy();
            }
            child.viewport.destroy();
            child.subsurface.destroy();
            child.surface.destroy();
        }
        for card in self.solid_cards.drain(..) {
            card.destroy();
        }
        if let Some(keyboard) = self.state.keyboard_proxy.take() {
            keyboard.release();
        }
        if let Some(pointer) = self.state.pointer_proxy.take() {
            pointer.release();
        }
        if let Some(buffer) = self.solid.take() {
            buffer.destroy();
        }
        for slot in &self.slots {
            slot.buffer.destroy();
        }
        if let Some(decoration) = &self.decoration {
            decoration.destroy();
        }
        self.toplevel.destroy();
        self.xdg_surface.destroy();
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
        self.surface.destroy();
        if let Some(seat) = &self.state.globals.seat {
            seat.release();
        }
        if let Some(manager) = &self.state.globals.pixel {
            manager.destroy();
        }
        if let Some(viewporter) = &self.state.globals.viewporter {
            viewporter.destroy();
        }
        if let Some(subcompositor) = &self.state.globals.subcompositor {
            subcompositor.destroy();
        }
        if let Some(manager) = &self.state.globals.decoration_manager {
            manager.destroy();
        }
        if let Some(wm) = &self.state.globals.wm {
            wm.destroy();
        }
        let _ = self.conn.flush();
    }
}

#[cfg(test)]
mod decoration_tests {
    use super::*;
    #[test]
    fn borderless_edges_are_resizable_without_a_titlebar() {
        assert_eq!(
            resize_edge(788, 1020, 1.0, 1.0),
            Some(xdg_toplevel::ResizeEdge::TopLeft)
        );
        assert_eq!(
            resize_edge(788, 1020, 787.0, 1019.0),
            Some(xdg_toplevel::ResizeEdge::BottomRight)
        );
        assert_eq!(resize_edge(788, 1020, 200.0, 200.0), None);
    }
    #[test]
    fn hit_test_uses_real_window_controls() {
        assert!(matches!(
            frame_action(800, 600, 10.0, 12.0),
            FrameAction::Move
        ));
        assert!(matches!(
            frame_action(800, 600, 780.0, 12.0),
            FrameAction::Close
        ));
        assert!(matches!(
            frame_action(800, 600, 1.0, 1.0),
            FrameAction::Resize(xdg_toplevel::ResizeEdge::TopLeft)
        ));
        assert!(matches!(
            frame_action(800, 600, 798.0, 598.0),
            FrameAction::Resize(xdg_toplevel::ResizeEdge::BottomRight)
        ));
        assert!(matches!(
            frame_action(800, 600, 100.0, 100.0),
            FrameAction::Content
        ));
        assert!(matches!(
            frame_action(800, 600, -1.0, 12.0),
            FrameAction::Content
        ));
    }
}
