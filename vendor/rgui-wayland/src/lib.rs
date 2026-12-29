use memmap2::{MmapMut, MmapOptions};
pub use rgui_core::Shape;
pub use rgui_core::ResizeMode;
use rgui_core::{Color, Dirty, Rect, ResizeController};
use rgui_draw::font::Strike;
use rgui_draw::{Canvas, RetainedText as Text};
use std::{
    error::Error,
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
    sync::{Arc, Mutex},
    time::{Duration, Instant},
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
        cursor_shape::v1::client::{
            wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
            wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        },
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
use wayland_protocols::wp::primary_selection::zv1::client::{
    zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
    zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1,
    zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1,
    zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1,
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
    primary_selection_manager: Option<ZwpPrimarySelectionDeviceManagerV1>,
    cursor_shape_manager: Option<WpCursorShapeManagerV1>,
}
#[derive(Clone, Copy)]
struct KeyEvent {
    code: u32,
    pressed: bool,
    ctrl: bool,
    shift: bool,
    alt: bool,
    caps: bool,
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
        ctrl: bool,
    },
    Key {
        code: u32,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
        caps: bool,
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
    cursor_shape_device: Option<WpCursorShapeDeviceV1>,
    pointer_enter_serial: Option<u32>,
    text_cursor: bool,
    keyboard_proxy: Option<wl_keyboard::WlKeyboard>,
    touch_proxy: Option<wl_touch::WlTouch>,
    touch_contact: Option<(i32, wl_surface::WlSurface)>,
    touch_events: Vec<TouchEvent>,
    modifiers: u32,
    locked_modifiers: u32,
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
    outputs: Vec<OutputState>,
    pointer_left: bool,
    data_device: Option<wl_data_device::WlDataDevice>,
    last_serial: Option<u32>,
    clipboard_offer: Option<DropOfferState>,
    clipboard_source: Option<ClipboardSource>,
    primary_device: Option<ZwpPrimarySelectionDeviceV1>,
    primary_pending: Option<PrimaryOfferState>,
    primary_offer: Option<PrimaryOfferState>,
    primary_source: Option<PrimarySource>,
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
struct OutputState {
    output: wl_output::WlOutput,
    scale: i32,
    current_mode: Option<(i32, i32)>,
    preferred_mode: Option<(i32, i32)>,
}
struct DragSourceState {
    source: wl_data_source::WlDataSource,
    payload: Vec<(String, Vec<u8>)>,
    icon: Option<DragIcon>,
}
struct ClipboardSource {
    source: wl_data_source::WlDataSource,
    bytes: Vec<u8>,
}
struct PrimarySource {
    source: ZwpPrimarySelectionSourceV1,
    bytes: Vec<u8>,
}
struct PrimaryOfferState {
    offer: ZwpPrimarySelectionOfferV1,
    mimes: Vec<String>,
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
                    state.outputs.push(OutputState {
                        output: registry.bind(name, version.min(3), q, ()),
                        scale: 1,
                        current_mode: None,
                        preferred_mode: None,
                    });
                }
                "zxdg_decoration_manager_v1" => {
                    g.decoration_manager = Some(registry.bind(name, version.min(1), q, ()))
                }
                "wl_data_device_manager" => {
                    g.data_device_manager = Some(registry.bind(name, version.min(3), q, ()))
                }
                "zwp_primary_selection_device_manager_v1" => {
                    g.primary_selection_manager = Some(registry.bind(name, version.min(1), q, ()))
                }
                "wp_cursor_shape_manager_v1" => {
                    g.cursor_shape_manager = Some(registry.bind(name, version.min(2), q, ()))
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
        let Some(info) = state.outputs.iter_mut().find(|info| &info.output == output) else {
            return;
        };
        match event {
            wl_output::Event::Scale { factor } => info.scale = factor.max(1),
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } => {
                let dimensions = (width.max(1), height.max(1));
                if flags.contains(wl_output::Mode::Current) {
                    info.current_mode = Some(dimensions);
                }
                if flags.contains(wl_output::Mode::Preferred) {
                    info.preferred_mode = Some(dimensions);
                }
            }
            _ => {}
        }
    }
}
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
struct Decoration {
    rect: Rect,
    color: Color,
    radius: u32,
    circle: bool,
    solid_card: Option<usize>,
}
impl Decoration {
    fn paint(self, canvas: &mut Canvas<'_>, origin: Rect, scale: u32) {
        rgui_draw::paint_decoration(
            canvas, self.rect, self.radius, self.color, self.circle, origin, scale,
        );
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
    maximized: bool,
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
    resize: ResizeController,
    idle_release_delay: Option<Duration>,
    idle_release_deadline: Option<Instant>,
    drop_reader: Option<UnixStream>,
}
impl App {
    const TITLE_HEIGHT: u32 = 32;
    const RESIZE_GRIP: f64 = 5.0;
}

mod clipboard;
mod drag_drop;
mod input;
mod resize;
mod render;
mod window;

use drag_drop::*;
