use super::{content_w, content_x, content_y};
use crate::titlebar::TitlebarAction;
use rgui_core::Rect;

pub(crate) fn window_bar_label_y(modal: Rect) -> i32 {
    content_y(modal) + 18
}

pub(crate) fn window_bar_button_rect(modal: Rect, index: usize) -> Rect {
    let inner = content_w(modal) as i32;
    let gap = 10;
    let width = ((inner - gap) / 2).max(0);
    Rect::new(
        content_x(modal) + index as i32 * (width + gap),
        content_y(modal) + 28,
        width as u32,
        32,
    )
}

pub(crate) fn titlebar_label_y(modal: Rect) -> i32 {
    content_y(modal) + 96
}

pub(crate) fn titlebar_row_rect(modal: Rect, index: usize) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 106 + index as i32 * 36,
        content_w(modal) as u32,
        30,
    )
}

pub(crate) fn titlebar_toggle_rect(modal: Rect, index: usize) -> Rect {
    let row = titlebar_row_rect(modal, index);
    Rect::new(row.x + row.w as i32 - 12 - 76, row.y + 4, 76, 22)
}

pub(crate) fn titlebar_left_rect(modal: Rect, index: usize) -> Rect {
    let toggle = titlebar_toggle_rect(modal, index);
    Rect::new(toggle.x - 70, toggle.y, 30, 22)
}

pub(crate) fn titlebar_right_rect(modal: Rect, index: usize) -> Rect {
    let toggle = titlebar_toggle_rect(modal, index);
    Rect::new(toggle.x - 36, toggle.y, 30, 22)
}

fn titlebar_rows_end(modal: Rect) -> i32 {
    let count = TitlebarAction::ALL.len();
    if count == 0 {
        content_y(modal) + 106
    } else {
        titlebar_row_rect(modal, count - 1).y + 30
    }
}

#[cfg(not(windows))]
pub(crate) fn resize_separator_y(modal: Rect) -> i32 {
    titlebar_rows_end(modal) + 16
}

#[cfg(not(windows))]
pub(crate) fn resize_label_y(modal: Rect) -> i32 {
    titlebar_rows_end(modal) + 38
}

#[cfg(not(windows))]
pub(crate) fn resize_button_rect(modal: Rect, index: usize) -> Rect {
    let inner = content_w(modal) as i32;
    let gap = 8;
    let width = ((inner - gap * 3) / 4).max(0);
    Rect::new(
        content_x(modal) + index as i32 * (width + gap),
        titlebar_rows_end(modal) + 48,
        width as u32,
        32,
    )
}

pub(crate) fn content_height(modal: Rect) -> i32 {
    #[cfg(not(windows))]
    let bottom = resize_button_rect(modal, 0).y + 32;
    #[cfg(windows)]
    let bottom = titlebar_rows_end(modal);
    bottom - content_y(modal) + 12
}
