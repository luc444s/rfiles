use super::{content_w, content_x, content_y};
use rgui_core::Rect;

pub(crate) const CONTENT_HEIGHT: i32 = 444;

pub(crate) fn theme_label_y(modal: Rect) -> i32 {
    content_y(modal) + 58
}

pub(crate) fn theme_list_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 68,
        content_w(modal) as u32,
        152,
    )
}

pub(crate) fn theme_row_rect(modal: Rect, row: usize) -> Rect {
    let list = theme_list_rect(modal);
    Rect::new(list.x, list.y + row as i32 * 38, list.w, 34)
}

pub(crate) fn font_label_y(modal: Rect) -> i32 {
    content_y(modal) + 252
}

pub(crate) fn font_control_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 260,
        content_w(modal) as u32,
        32,
    )
}

pub(crate) fn icon_label_y(modal: Rect) -> i32 {
    content_y(modal) + 314
}

pub(crate) fn icon_control_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 322,
        content_w(modal) as u32,
        30,
    )
}

pub(crate) fn manage_rect(modal: Rect) -> Rect {
    Rect::new(content_x(modal)+content_w(modal)-116,content_y(modal)+358,116,30)
}
pub(crate) fn colors_edit_rect(modal: Rect) -> Rect {
    Rect::new(content_x(modal)+content_w(modal)-202,content_y(modal)+397,92,30)
}
pub(crate) fn colors_reset_rect(modal: Rect) -> Rect {
    Rect::new(content_x(modal)+content_w(modal)-100,content_y(modal)+397,96,30)
}
