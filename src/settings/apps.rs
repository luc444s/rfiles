use super::{content_w, content_x, content_y};
use crate::default_apps::CATEGORIES;
use rgui_core::Rect;

pub(crate) fn apps_label_y(modal: Rect) -> i32 {
    content_y(modal) + 18
}

pub(crate) fn app_row_rect(modal: Rect, index: usize) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 30 + index as i32 * 28,
        content_w(modal) as u32,
        26,
    )
}

pub(crate) fn content_height() -> i32 {
    30 + (CATEGORIES.len() + 1) as i32 * 28 + 12
}
