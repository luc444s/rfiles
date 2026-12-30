use super::{content_w, content_x, content_y};
use rgui_core::Rect;

pub(crate) const CONTENT_HEIGHT: i32 = 370;

pub(crate) fn view_label_y(modal: Rect) -> i32 {
    content_y(modal) + 18
}

pub(crate) fn view_button_rect(modal: Rect, index: usize) -> Rect {
    let inner = content_w(modal) as i32;
    let gap = 10;
    let width = ((inner - gap * 2) / 3).max(0);
    Rect::new(
        content_x(modal) + index as i32 * (width + gap),
        content_y(modal) + 28,
        width as u32,
        32,
    )
}

pub(crate) fn hidden_label_y(modal: Rect) -> i32 {
    content_y(modal) + 94
}

pub(crate) fn hidden_row_rect(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 102,
        content_w(modal) as u32,
        32,
    )
}

pub(crate) fn hidden_switch_rect(modal: Rect) -> Rect {
    let row = hidden_row_rect(modal);
    Rect::new(row.x + row.w as i32 - 48, row.y + 5, 48, 22)
}

pub(crate) fn scroll_label_y(modal: Rect) -> i32 {
    content_y(modal) + 164
}

pub(crate) fn scroll_controls_y(modal: Rect) -> i32 {
    content_y(modal) + 172
}

pub(crate) fn scroll_minus_rect(modal: Rect) -> Rect {
    let right = content_x(modal) + content_w(modal) as i32;
    Rect::new(right - 158, scroll_controls_y(modal), 28, 28)
}

pub(crate) fn scroll_value_rect(modal: Rect) -> Rect {
    let minus = scroll_minus_rect(modal);
    Rect::new(minus.x + 36, minus.y, 86, 28)
}

pub(crate) fn scroll_plus_rect(modal: Rect) -> Rect {
    let value = scroll_value_rect(modal);
    Rect::new(value.x + 94, value.y, 28, 28)
}

pub(crate) fn repeat_label_y(modal: Rect) -> i32 {
    content_y(modal) + 230
}

pub(crate) fn repeat_controls_y(modal: Rect) -> i32 {
    content_y(modal) + 238
}

pub(crate) fn repeat_minus_rect(modal: Rect) -> Rect {
    let right = content_x(modal) + content_w(modal) as i32;
    Rect::new(right - 158, repeat_controls_y(modal), 28, 28)
}

pub(crate) fn repeat_value_rect(modal: Rect) -> Rect {
    let minus = repeat_minus_rect(modal);
    Rect::new(minus.x + 36, minus.y, 86, 28)
}

pub(crate) fn repeat_plus_rect(modal: Rect) -> Rect {
    let value = repeat_value_rect(modal);
    Rect::new(value.x + 94, value.y, 28, 28)
}

pub(crate) fn notice_label_y(modal: Rect) -> i32 {
    content_y(modal) + 296
}

pub(crate) fn notice_controls_y(modal: Rect) -> i32 {
    content_y(modal) + 304
}

pub(crate) fn notice_minus_rect(modal: Rect) -> Rect {
    let right = content_x(modal) + content_w(modal) as i32;
    Rect::new(right - 158, notice_controls_y(modal), 28, 28)
}

pub(crate) fn notice_value_rect(modal: Rect) -> Rect {
    let minus = notice_minus_rect(modal);
    Rect::new(minus.x + 36, minus.y, 86, 28)
}

pub(crate) fn notice_plus_rect(modal: Rect) -> Rect {
    let value = notice_value_rect(modal);
    Rect::new(value.x + 94, value.y, 28, 28)
}
