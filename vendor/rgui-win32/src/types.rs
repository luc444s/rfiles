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

pub(super) struct Text {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) value: String,
    pub(super) color: Color,
    pub(super) font: Option<Strike<'static>>,
}
impl Text {
    pub(super) fn bounds(&self, scale: u32) -> Rect {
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

#[derive(Clone, Copy)]
pub(super) struct KeyEvent {
    pub(super) code: u32,
    pub(super) pressed: bool,
    pub(super) ctrl: bool,
    pub(super) shift: bool,
    pub(super) alt: bool,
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
    },
    Resize {
        width: u32,
        height: u32,
    },
}
