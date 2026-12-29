use super::{content_w, content_x, content_y};
use rgui_core::Rect;

pub(crate) const CONTENT_HEIGHT: i32 = 340;

pub(crate) fn theme_label_y(modal: Rect) -> i32 {
    content_y(modal) + 18
}

pub(crate) fn theme_list_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 28,
        content_w(modal) as u32,
        152,
    )
}

pub(crate) fn theme_row_rect(modal: Rect, row: usize) -> Rect {
    let list = theme_list_rect(modal);
    Rect::new(list.x, list.y + row as i32 * 38, list.w, 34)
}

pub(crate) fn font_label_y(modal: Rect) -> i32 {
    content_y(modal) + 212
}

pub(crate) fn font_control_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 220,
        content_w(modal) as u32,
        32,
    )
}

pub(crate) fn icon_label_y(modal: Rect) -> i32 {
    content_y(modal) + 274
}

pub(crate) fn icon_control_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 282,
        content_w(modal) as u32,
        30,
    )
}
