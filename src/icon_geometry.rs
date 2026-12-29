//! Compiled SVG icon geometry shared by file and folder icon sets.
use crate::paint::Painter;
pub(crate) type IconOp = rgui_draw::icon::IconOp<'static>;

pub(crate) fn draw_geometry(
    p: &mut Painter<'_, '_>,
    x: i32,
    y: i32,
    size: i32,
    view_w: f32,
    view_h: f32,
    ops: &[IconOp],
) {
    for &op in ops {
        draw_op(p, x, y, size, 0.0, 0.0, view_w, view_h, op);
    }
}

pub(crate) fn draw_op(
    p: &mut Painter<'_, '_>,
    x: i32,
    y: i32,
    size: i32,
    view_x: f32,
    view_y: f32,
    view_w: f32,
    view_h: f32,
    op: rgui_draw::icon::IconOp<'_>,
) {
    use rgui_draw::icon::IconOp as NativeOp;
    let size = size.max(8);
    let unit = size as f32 / view_h.max(1.0);
    let left = x as f32 + (size as f32 - view_w * unit).max(0.0) / 2.0 - view_x * unit;
    let top = y as f32 - view_y * unit;
    match op {
        NativeOp::Rect {
            x,
            y,
            w,
            h,
            r: _,
            color,
        } => {
            p.rounded(
                (left + x * unit).round() as i32,
                (top + y * unit).round() as i32,
                (w * unit).round().max(1.0) as i32,
                (h * unit).round().max(1.0) as i32,
                0,
                color,
            );
        }
        NativeOp::Circle { x, y: cy, r, color } => {
            p.circle(
                (left + (x - r) * unit).round() as i32,
                (top + (cy - r) * unit).round() as i32,
                (2.0 * r * unit).round().max(1.0) as i32,
                color,
            );
        }
        NativeOp::Path {
            edges,
            fill,
            width,
            color,
        } => {
            p.icon_path(left, top, unit, edges, fill, width, color);
        }
    }
}
