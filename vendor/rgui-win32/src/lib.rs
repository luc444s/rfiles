//! Native Win32 backend for rGUI.
//!
//! It mirrors the public interface of `rgui-wayland`/`rgui-x11`, renders on
//! the CPU through `rgui-draw`, presents dirty regions with GDI and sleeps in
//! the Win32 message wait while idle. No external crates, GPU APIs, threads or
//! periodic timers are created.
#![cfg(windows)]

mod clipboard;
mod create;
mod events;
mod ffi;
mod render;
mod render_api;
mod run;
mod types;
mod window;

use crate::ffi::*;
use rgui_core::{Color, Dirty, Rect};
use rgui_draw::font::Strike;
use rgui_draw::Canvas;
use std::{
    error::Error,
    os::windows::io::RawHandle,
    time::{Duration, Instant},
};
pub use types::InputEvent;
use types::*;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type CustomPainter<'a> = dyn FnMut(&mut Canvas<'_>, Rect, u32) + 'a;

#[derive(Clone, Copy)]
pub struct Shape {
    pub rect: Rect,
    pub color: Color,
    pub clip: Option<Rect>,
}

pub struct App {
    hwnd: HWND,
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
    frame: Option<Vec<u8>>,
    frame_initialized: bool,
    idle_release_delay: Option<Duration>,
    idle_release_deadline: Option<Instant>,
    wake_deadline: Option<Instant>,
    pointer: (f64, f64),
    pointer_left: bool,
    modifiers: u32,
    close: bool,
    resize_event: Option<(u32, u32)>,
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
    drag_events: Vec<InputEvent>,
    text_cursor: bool,
    tracking_mouse: bool,
    pointer_serial: u32,
}

impl App {
    const RESIZE_GRIP: f64 = 5.0;
}

impl Drop for App {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: hwnd is owned by this App and still valid.
            unsafe {
                DestroyWindow(self.hwnd);
            }
            self.hwnd = std::ptr::null_mut();
        }
    }
}
