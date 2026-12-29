use super::{content_w, content_x, content_y};
use rgui_core::Rect;

pub(crate) const CONTENT_HEIGHT: i32 = 230;

pub(crate) fn update_label_y(modal: Rect) -> i32 {
    content_y(modal) + 18
}

pub(crate) fn update_status_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 30,
        content_w(modal) as u32,
        104,
    )
}

pub(crate) fn update_button_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 148,
        190,
        32,
    )
}
