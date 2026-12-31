use super::*;

pub(crate) fn header(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 44,
        content_w(modal) as u32,
        34,
    )
}
pub(crate) fn reset(modal: Rect) -> Rect {
    let head = header(modal);
    Rect::new(head.x + head.w as i32 - 136, head.y, 136, 30)
}
pub(crate) fn role(modal: Rect, index: usize) -> Rect {
    let width = (content_w(modal) - 10) / 2;
    Rect::new(
        content_x(modal) + (index % 2) as i32 * (width + 10),
        content_y(modal) + 88 + (index / 2) as i32 * 35,
        width as u32,
        31,
    )
}
pub(crate) fn sv(modal: Rect) -> Rect {
    Rect::new(content_x(modal), content_y(modal) + 530, 160, 96)
}
pub(crate) fn hue(modal: Rect) -> Rect {
    Rect::new(content_x(modal), content_y(modal) + 636, 160, 14)
}
pub(crate) fn slider(modal: Rect, channel: usize) -> Rect {
    Rect::new(
        content_x(modal) + 184,
        content_y(modal) + 540 + channel as i32 * 35,
        (content_w(modal) - 194).max(1) as u32,
        22,
    )
}
pub(crate) fn hex(modal: Rect) -> Rect {
    Rect::new(content_x(modal), content_y(modal) + 675, 144, 32)
}
pub(crate) fn apply(modal: Rect) -> Rect {
    Rect::new(content_x(modal) + 154, content_y(modal) + 675, 94, 32)
}
pub(crate) fn revert(modal: Rect) -> Rect {
    Rect::new(content_x(modal) + 258, content_y(modal) + 675, 94, 32)
}

pub(crate) fn from_hsv(h: f32, s: f32, v: f32) -> rgui_core::Color {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let offset = v - c;
    rgui_core::Color::rgb(
        ((r + offset) * 255.0).round() as u8,
        ((g + offset) * 255.0).round() as u8,
        ((b + offset) * 255.0).round() as u8,
    )
}
pub(crate) fn to_hsv(color: rgui_core::Color) -> (f32, f32, f32) {
    let (r, g, b) = (
        color.r as f32 / 255.0,
        color.g as f32 / 255.0,
        color.b as f32 / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    (h / 6.0, if max == 0.0 { 0.0 } else { delta / max }, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrips_primary_colors_and_tiles_fit() {
        for color in [
            rgui_core::Color::rgb(255, 0, 0),
            rgui_core::Color::rgb(0, 255, 0),
            rgui_core::Color::rgb(0, 0, 255),
        ] {
            let (h, s, v) = to_hsv(color);
            assert_eq!(from_hsv(h, s, v), color);
        }
        let modal = Rect::new(0, 0, 760, 720);
        assert!(
            role(modal, 21).x + role(modal, 21).w as i32 <= content_x(modal) + content_w(modal)
        );
    }
}
