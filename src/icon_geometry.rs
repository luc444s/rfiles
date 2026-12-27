//! Compiled SVG icon geometry shared by file and folder icon sets.
use crate::paint::Painter;
use rgui_core::Color;

#[derive(Clone, Copy)]
pub(crate) enum IconOp {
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
        edges: &'static [(f32, f32, f32, f32)],
        fill: bool,
        width: f32,
        color: Color,
    },
}

pub(crate) fn draw_geometry(
    p: &mut Painter<'_, '_>,
    x: i32,
    y: i32,
    size: i32,
    view_w: f32,
    view_h: f32,
    ops: &[IconOp],
) {
    let size = size.max(8);
    let unit = size as f32 / view_h.max(1.0);
    let left = x as f32 + (size as f32 - view_w * unit).max(0.0) / 2.0;
    let top = y as f32;
    for op in ops {
        match *op {
            IconOp::Rect {
                x,
                y,
                w,
                h,
                r,
                color,
            } => {
                p.rounded(
                    (left + x * unit).round() as i32,
                    (top + y * unit).round() as i32,
                    (w * unit).round().max(1.0) as i32,
                    (h * unit).round().max(1.0) as i32,
                    (r * unit).round() as u32,
                    color,
                );
            }
            IconOp::Circle { x, y: cy, r, color } => {
                p.circle(
                    (left + (x - r) * unit).round() as i32,
                    (top + (cy - r) * unit).round() as i32,
                    (2.0 * r * unit).round().max(1.0) as i32,
                    color,
                );
            }
            IconOp::Path {
                edges,
                fill,
                width,
                color,
            } => {
                p.icon_path(left, top, unit, edges, fill, width, color);
            }
        }
    }
}
