use super::{content_w, content_x, content_y};
use rgui_core::Rect;

pub(crate) const CONTENT_HEIGHT: i32 = 130;

pub(crate) fn thumbnails_label_y(modal: Rect) -> i32 {
    content_y(modal) + 18
}

pub(crate) fn thumb_button_rect(modal: Rect, index: usize) -> Rect {
    let inner = content_w(modal) as i32;
    let gap = 8;
    let width = ((inner - gap * 3) / 4).max(0);
    Rect::new(
        content_x(modal) + index as i32 * (width + gap),
        content_y(modal) + 28,
        width as u32,
        32,
    )
}

pub(crate) fn disk_toggle_rect(modal: Rect) -> Rect {
    Rect::new(content_x(modal), content_y(modal) + 82, 160, 28)
}

pub(crate) fn disk_minus_rect(modal: Rect) -> Rect {
    let right = content_x(modal) + content_w(modal) as i32;
    Rect::new(right - 158, content_y(modal) + 82, 28, 28)
}

pub(crate) fn disk_value_rect(modal: Rect) -> Rect {
    let minus = disk_minus_rect(modal);
    Rect::new(minus.x + 36, minus.y, 86, 28)
}

pub(crate) fn disk_plus_rect(modal: Rect) -> Rect {
    let value = disk_value_rect(modal);
    Rect::new(value.x + 94, value.y, 28, 28)
}
