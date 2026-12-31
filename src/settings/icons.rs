use super::*;
pub(crate) fn pack(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 44,
        content_w(modal) as u32,
        30,
    )
}
pub(crate) fn action(modal: Rect, index: usize) -> Rect {
    Rect::new(
        content_x(modal) + index as i32 * 137,
        content_y(modal) + 86,
        128,
        28,
    )
}
pub(crate) fn tile(modal: Rect, index: usize) -> Rect {
    let width = ((content_w(modal) - 40) / 5).max(1);
    Rect::new(
        content_x(modal) + (index % 5) as i32 * (width + 10),
        content_y(modal) + 130 + (index / 5) as i32 * 108,
        width as u32,
        100,
    )
}
pub(crate) fn editor(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 688,
        content_w(modal) as u32,
        260,
    )
}
pub(crate) fn editor_action(modal: Rect, index: usize) -> Rect {
    let rect = editor(modal);
    Rect::new(
        rect.x + (index % 3) as i32 * 166,
        rect.y + 142 + (index / 3) as i32 * 40,
        155,
        32,
    )
}
pub(crate) fn dialog(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal) + 20,
        modal.y + 126,
        (content_w(modal) - 40) as u32,
        310,
    )
}
pub(crate) fn dialog_button(modal: Rect, index: usize) -> Rect {
    let rect = dialog(modal);
    Rect::new(rect.x + 18 + index as i32 * 128, rect.y + 252, 116, 34)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_and_add_tile_fit_content() {
        let modal = Rect::new(0, 0, 760, 720);
        assert_eq!(tile(modal, 24).y, content_y(modal) + 130 + 4 * 108);
        assert!(
            tile(modal, 24).x + tile(modal, 24).w as i32 <= content_x(modal) + content_w(modal)
        );
        assert!(dialog(modal).y + (dialog(modal).h as i32) < modal.y + modal.h as i32 - FOOTER_H);
    }
}
