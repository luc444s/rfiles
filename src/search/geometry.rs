use super::*;

pub(crate) const UNIVERSAL_ROW_H: i32 = 32;

pub(crate) fn universal_rect(layout: &Layout) -> Rect {
    let w = 640.min((layout.width - 32).max(220));
    let h = 420.min((layout.height - 32).max(160));
    Rect::new(
        (layout.width - w) / 2,
        ((layout.height - h) / 2).max(0),
        w as u32,
        h as u32,
    )
}

pub(crate) fn universal_input_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + 12, modal.y + 12, (modal.w as i32 - 24).max(1) as u32, 36)
}

pub(crate) fn universal_rows_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + 8,
        modal.y + 58,
        (modal.w as i32 - 16).max(1) as u32,
        (modal.h as i32 - 58 - 24).max(0) as u32,
    )
}

pub(super) fn home_closeness(home: &Path, path: &Path) -> (u8, u32) {
    if let Ok(relative) = path.strip_prefix(home) {
        return (0, relative.components().count() as u32);
    }
    let home_components: Vec<_> = home.components().collect();
    let path_components: Vec<_> = path.components().collect();
    let common = home_components
        .iter()
        .zip(path_components.iter())
        .take_while(|(left, right)| left == right)
        .count();
    let distance = home_components.len() + path_components.len() - common * 2;
    (1, distance as u32)
}
