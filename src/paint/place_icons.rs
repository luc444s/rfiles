use super::*;
pub(crate) fn draw_x(p: &mut Painter<'_, '_>, cx: f32, cy: f32, size: f32, color: Color) {
    draw_svg_icon(p, ICON_X, cx, cy, size, 2.0, color);
}

pub(crate) fn flat_triangle_up(
    p: &mut Painter<'_, '_>,
    cx: i32,
    top: i32,
    width: i32,
    height: i32,
    color: Color,
) {
    for row in 0..height.max(1) {
        let w = ((width as f32) * (row as f32 + 1.0) / height.max(1) as f32).round() as i32;
        p.fill(cx - w / 2, top + row, w.max(1), 1, color);
    }
}

pub(crate) fn flat_triangle_right(
    p: &mut Painter<'_, '_>,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    color: Color,
) {
    for row in 0..height.max(1) {
        let distance = (row - height / 2).abs();
        let w = width - distance;
        if w > 0 {
            p.fill(left, top + row, w, 1, color);
        }
    }
}

pub(crate) fn draw_side_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, kind: PlaceKind) {
    if crate::external_icons::draw_place(p, x, y, 16, kind) {
        return;
    }
    let cut = p.palette.surface;
    match kind {
        PlaceKind::Home => {
            let color = ACCENT;
            flat_triangle_up(p, x + 8, y + 1, 15, 8, color);
            p.rounded(x + 3, y + 7, 10, 8, 0, color);
            p.rounded(x + 7, y + 10, 2, 5, 0, cut);
        }
        PlaceKind::Desktop => {
            p.rounded(x + 1, y + 1, 14, 14, 0, Color::rgb(72, 132, 214));
            p.rounded(x + 2, y + 2, 12, 3, 0, Color::rgb(40, 44, 54));
            p.circle(x + 3, y + 3, 2, Color::rgb(245, 246, 250));
            p.fill(x + 10, y + 3, 3, 1, Color::rgb(220, 225, 235));
        }
        PlaceKind::Documents => {
            let color = PAPER_EDGE;
            p.rounded(x + 3, y + 1, 10, 14, 0, color);
            p.fill(x + 5, y + 5, 6, 1, cut);
            p.fill(x + 5, y + 8, 6, 1, cut);
            p.fill(x + 5, y + 11, 4, 1, cut);
        }
        PlaceKind::Downloads => {
            let color = Color::rgb(62, 165, 119);
            p.fill(x + 7, y + 1, 2, 7, color);
            for row in 0..5 {
                let w = 9 - row * 2;
                p.fill(x + 8 - w / 2, y + 7 + row, w.max(1), 1, color);
            }
            p.rounded(x + 1, y + 11, 2, 4, 0, color);
            p.rounded(x + 13, y + 11, 2, 4, 0, color);
            p.rounded(x + 2, y + 14, 12, 2, 0, color);
            p.fill(x + 3, y + 12, 10, 2, color);
        }
        PlaceKind::Pictures => {
            let color = ACCENT;
            p.rounded(x + 1, y + 2, 14, 12, 0, color);
            p.circle(x + 5, y + 4, 3, cut);
            flat_triangle_up(p, x + 8, y + 6, 12, 7, cut);
            flat_triangle_up(p, x + 5, y + 9, 7, 4, cut);
        }
        PlaceKind::Music => {
            let color = Color::rgb(225, 139, 67);
            p.rounded(x + 2, y + 10, 5, 4, 0, color);
            p.rounded(x + 9, y + 9, 5, 4, 0, color);
            p.fill(x + 6, y + 4, 1, 8, color);
            p.fill(x + 13, y + 3, 1, 8, color);
            p.fill(x + 6, y + 3, 8, 2, color);
        }
        PlaceKind::Videos => {
            let color = Color::rgb(149, 113, 213);
            p.rounded(x + 1, y + 2, 14, 12, 0, color);
            flat_triangle_right(p, x + 5, y + 5, 6, 7, cut);
        }
        PlaceKind::RecycleBin => {
            let color = PAPER_EDGE;
            p.rounded(x + 6, y + 1, 4, 2, 0, color);
            p.fill(x + 2, y + 3, 12, 2, color);
            p.rounded(x + 3, y + 5, 10, 9, 0, color);
            p.fill(x + 6, y + 7, 1, 5, cut);
            p.fill(x + 9, y + 7, 1, 5, cut);
        }
        PlaceKind::ThisPc => {
            p.rounded(x + 1, y + 1, 14, 10, 0, Color::rgb(15, 113, 184));
            p.rounded(x + 2, y + 2, 12, 8, 0, Color::rgb(26, 157, 215));
            p.rounded(x + 3, y + 3, 5, 4, 0, Color::rgb(68, 211, 235));
            p.rounded(x + 7, y + 6, 6, 3, 0, Color::rgb(18, 132, 201));
            p.fill(x + 7, y + 11, 2, 2, Color::rgb(176, 184, 190));
            p.rounded(x + 4, y + 13, 8, 2, 0, Color::rgb(150, 161, 171));
        }
        PlaceKind::Partition => {
            let color = PAPER_EDGE;
            p.rounded(x + 1, y + 4, 14, 9, 0, color);
            p.fill(x + 3, y + 8, 6, 1, cut);
            p.circle(x + 11, y + 7, 3, cut);
        }
    }
}

pub(crate) fn draw_flat_settings_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, color: Color) {
    let cx = x + 8;
    let cy = y + 8;
    // Solid gear silhouette: eight lobes, filled ring and centre.
    for (dx, dy) in [
        (0, -6),
        (0, 6),
        (-6, 0),
        (6, 0),
        (-4, -4),
        (4, -4),
        (-4, 4),
        (4, 4),
    ] {
        p.circle(cx + dx - 2, cy + dy - 2, 4, color);
    }
    p.circle(cx - 5, cy - 5, 10, color);
    p.circle(cx - 3, cy - 3, 6, p.palette.surface);
    p.circle(cx - 2, cy - 2, 4, color);
}

pub(crate) fn subtle_border(p: &Painter<'_, '_>) -> Color {
    let border = p.palette.border;
    let lift = |value: u8| -> u8 { (u16::from(value) + (255 - u16::from(value)) / 10) as u8 };
    Color::rgb(lift(border.r), lift(border.g), lift(border.b))
}
