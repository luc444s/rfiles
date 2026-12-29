//! Shared retained scene, input and framebuffer types.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct Decoration {
    pub(super) rect: Rect,
    pub(super) radius: u32,
    pub(super) color: Color,
    pub(super) circle: bool,
}
impl Decoration {
    pub(super) fn paint(self, canvas: &mut Canvas<'_>, origin: Rect, scale: u32) {
        rgui_draw::paint_decoration(
            canvas, self.rect, self.radius, self.color, self.circle, origin, scale,
        );
    }
}

#[derive(Clone, Copy)]
pub(super) struct KeyEvent {
    pub(super) code: u32,
    pub(super) pressed: bool,
    pub(super) ctrl: bool,
    pub(super) shift: bool,
    pub(super) alt: bool,
    pub(super) caps: bool,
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
