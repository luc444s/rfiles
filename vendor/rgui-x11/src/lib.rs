//! Native X11 backend for rGUI.
//!
//! It mirrors the public interface of `rgui-wayland`, renders exclusively on
//! the CPU through `rgui-draw`, uploads damaged regions with MIT-SHM when
//! available (falling back to plain XPutImage), and sleeps in `poll` while
//! idle. No threads, async runtimes or GPU APIs are created.

mod clipboard;
mod create;
mod events;
mod render;
mod render_api;
mod resize;
mod run;
mod slots;
mod types;
mod window;
mod xcb;
mod xcb_ffi;
mod xcb_more;
mod xdnd;
mod xdnd_target;

pub use rgui_core::Shape;
pub use rgui_core::ResizeMode;
use rgui_core::{Color, Dirty, Rect, ResizeController};
use rgui_draw::font::Strike;
use rgui_draw::{Canvas, RetainedText as Text};
use std::{
    error::Error,
    os::{fd::RawFd, raw::c_void},
    time::{Duration, Instant},
};
pub use types::InputEvent;
use types::*;
use xcb::*;
use xcb_ffi::*;
use xcb_more::*;
use xdnd::XdndState;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type CustomPainter<'a> = dyn FnMut(&mut Canvas<'_>, Rect, u32) + 'a;

pub struct App {
    conn: *mut xcb_connection_t,
    screen: *mut xcb_screen_t,
    window: u32,
    gc: u32,
    depth: u8,
    min_keycode: u8,
    atoms: Atoms,
    shm: Option<ShmInfo>,
    width: u32,
    height: u32,
    background: Color,
    title: String,
    app_id: String,
    borderless: bool,
    borderless_move_zone: Option<Rect>,
    shapes: Vec<Shape>,
    decorations: Vec<Decoration>,
    texts: Vec<Text>,
    text_scale: u32,
    dirty: Dirty,
    slots: Vec<Slot>,
    idle_release_delay: Option<Duration>,
    idle_release_deadline: Option<Instant>,
    wake_deadline: Option<Instant>,
    pointer: (f64, f64),
    pointer_root: (i32, i32),
    last_time: u32,
    pointer_left: bool,
    modifiers: u32,
    close: bool,
    resize_event: Option<(u32, u32)>,
    resize: ResizeController,
    presses: Vec<(u32, f64, f64)>,
    right_presses: Vec<(f64, f64)>,
    motions: Vec<(f64, f64)>,
    scrolls: Vec<f64>,
    releases: Vec<(f64, f64)>,
    keys: Vec<KeyEvent>,
    press_scratch: Vec<(u32, f64, f64)>,
    right_scratch: Vec<(f64, f64)>,
    motion_scratch: Vec<(f64, f64)>,
    scroll_scratch: Vec<f64>,
    release_scratch: Vec<(f64, f64)>,
    key_scratch: Vec<KeyEvent>,
    overlay_rect: Option<Rect>,
    ghost_rect: Option<Rect>,
    paint_regions: Vec<Rect>,
    clipboard_data: Option<Vec<u8>>,
    clipboard_text: Option<String>,
    primary_text: Option<String>,
    pending_events: Vec<*mut xcb_generic_event_t>,
    xdnd: XdndState,
}

impl App {
    const RESIZE_GRIP: f64 = 5.0;
}

impl Drop for App {
    fn drop(&mut self) {
        for slot in &mut self.slots {
            slot.destroy(self.conn);
        }
        self.slots.clear();
        if !self.conn.is_null() {
            unsafe {
                xcb_flush(self.conn);
                xcb_disconnect(self.conn);
            }
        }
        self.conn = std::ptr::null_mut();
    }
}
