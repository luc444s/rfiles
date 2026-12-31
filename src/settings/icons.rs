use super::*;
pub(crate) fn pack(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 8,
        content_w(modal) as u32,
        30,
    )
}
pub(crate) fn action(modal: Rect, index: usize) -> Rect {
    let width = ((content_w(modal) - 20) / 3).max(1);
    let row = index / 3;
    Rect::new(
        content_x(modal) + (index % 3) as i32 * (width + 10),
        content_y(modal) + 50 + row as i32 * 36,
        width as u32,
        28,
    )
}
pub(crate) fn tile(modal: Rect, index: usize) -> Rect {
    let width = ((content_w(modal) - 40) / 5).max(1);
    Rect::new(
        content_x(modal) + (index % 5) as i32 * (width + 10),
        content_y(modal) + 126 + (index / 5) as i32 * 108,
        width as u32,
        100,
    )
}
pub(crate) fn editor(modal: Rect) -> Rect {
    let width = 460.min(modal.w.saturating_sub(32)).max(1);
    let height = 430.min(modal.h.saturating_sub(32)).max(1);
    Rect::new(
        modal.x + (modal.w as i32 - width as i32) / 2,
        modal.y + (modal.h as i32 - height as i32) / 2,
        width,
        height,
    )
}
pub(crate) fn editor_close(modal: Rect) -> Rect {
    let rect = editor(modal);
    Rect::new(rect.x + rect.w as i32 - 42, rect.y + 10, 32, 32)
}
pub(crate) fn editor_action(modal: Rect, index: usize) -> Rect {
    let rect = editor(modal);
    let gap = 10;
    let width = ((rect.w as i32 - 40 - gap) / 2).max(1);
    Rect::new(
        rect.x + 20 + (index % 2) as i32 * (width + gap),
        rect.y + 208 + (index / 2) as i32 * 44,
        width as u32,
        34,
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
        assert_eq!(tile(modal, 24).y, content_y(modal) + 126 + 4 * 108);
        assert!(
            tile(modal, 24).x + tile(modal, 24).w as i32 <= content_x(modal) + content_w(modal)
        );
        for index in 0..5 {
            let rect = action(modal, index);
            assert!(rect.x + rect.w as i32 <= content_x(modal) + content_w(modal));
            assert!(rect.y + rect.h as i32 <= tile(modal, 0).y);
        }
        let editor = editor(modal);
        assert!(editor.x >= modal.x && editor.y >= modal.y);
        assert!(editor.x + editor.w as i32 <= modal.x + modal.w as i32);
        assert!(editor.y + editor.h as i32 <= modal.y + modal.h as i32);
        assert!(editor_close(modal).x + editor_close(modal).w as i32 <= editor.x + editor.w as i32);
        for index in 0..7 {
            let rect = editor_action(modal, index);
            assert!(rect.x + rect.w as i32 <= editor.x + editor.w as i32);
            assert!(rect.y + rect.h as i32 <= editor.y + editor.h as i32);
        }
        assert!(dialog(modal).y + (dialog(modal).h as i32) < modal.y + modal.h as i32 - FOOTER_H);
    }
}
