//! Shared, scale-independent icon drawing commands.
//!
//! Static built-in icons and borrowed records from external packages can
//! describe the same geometry without depending on a particular renderer.
use rgui_core::Color;

#[derive(Clone, Copy)]
pub enum IconOp<'a> {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: Color,
    },
    Circle {
        x: f32,
        y: f32,
        r: f32,
        color: Color,
    },
    Path {
        edges: &'a [(f32, f32, f32, f32)],
        fill: bool,
        width: f32,
        color: Color,
    },
}
