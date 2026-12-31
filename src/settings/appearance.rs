use super::{content_w, content_x, content_y};
use rgui_core::Rect;

pub(crate) const CONTENT_HEIGHT: i32 = 286;

pub(crate) fn theme_label_y(modal: Rect) -> i32 {
    content_y(modal) + 18
}

pub(crate) fn theme_control_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 28,
        content_w(modal) as u32,
        30,
    )
}

pub(crate) fn font_label_y(modal: Rect) -> i32 {
    content_y(modal) + 82
}

pub(crate) fn font_control_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 92,
        content_w(modal) as u32,
        30,
    )
}

pub(crate) fn icon_label_y(modal: Rect) -> i32 {
    content_y(modal) + 146
}

pub(crate) fn icon_control_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 156,
        content_w(modal) as u32,
        30,
    )
}

pub(crate) fn manage_rect(modal: Rect) -> Rect {
    Rect::new(content_x(modal)+content_w(modal)-116,content_y(modal)+196,116,30)
}
pub(crate) fn colors_edit_rect(modal: Rect) -> Rect {
    Rect::new(content_x(modal)+content_w(modal)-202,content_y(modal)+234,92,30)
}
pub(crate) fn colors_reset_rect(modal: Rect) -> Rect {
    Rect::new(content_x(modal)+content_w(modal)-100,content_y(modal)+234,96,30)
}
