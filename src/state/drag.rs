use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ClipMode {
    Copy,
    Cut,
}
#[derive(Clone)]
pub(crate) struct Clipboard {
    pub(crate) mode: ClipMode,
    pub(crate) paths: Vec<PathBuf>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DropTarget {
    Row(usize),
    Place(usize),
}
pub(crate) struct DragState {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) primary_row: usize,
    pub(crate) serial: u32,
    pub(crate) start: (f64, f64),
    pub(crate) active: bool,
    pub(crate) target: Option<DropTarget>,
    pub(crate) copy: bool,
    pub(crate) collapse: Option<usize>,
}
pub(crate) struct TouchGesture {
    pub(crate) start: (f64, f64),
    pub(crate) last: (f64, f64),
    pub(crate) serial: u32,
    pub(crate) started: Instant,
    pub(crate) scrolling: bool,
    pub(crate) activated: bool,
    pub(crate) long_pressed: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TouchMotion {
    Scroll(i32),
    Move,
    Wait,
}
impl TouchGesture {
    pub(crate) fn should_long_press(&self) -> bool {
        !self.scrolling && !self.activated && !self.long_pressed
            && self.started.elapsed() >= std::time::Duration::from_millis(600)
    }

    pub(crate) fn advance(&mut self, x: f64, y: f64, rows: Rect) -> TouchMotion {
        let (dx, dy) = (x - self.start.0, y - self.start.1);
        let in_rows = rows.contains(self.start.0, self.start.1);
        let previous_y = self.last.1;
        self.last = (x, y);
        if self.activated {
            TouchMotion::Move
        } else if in_rows && (self.scrolling || (dy.abs() > 8.0 && dy.abs() > dx.abs())) {
            self.scrolling = true;
            TouchMotion::Scroll((previous_y - y).round() as i32)
        } else if (!in_rows && dx * dx + dy * dy > 64.0)
            || (dx.abs() > 10.0 && dx.abs() > dy.abs())
        {
            TouchMotion::Move
        } else {
            TouchMotion::Wait
        }
    }
}
pub(crate) struct ExternalDrag {
    pub(crate) accepts: bool,
    pub(crate) target: Option<DropTarget>,
}
pub(crate) struct GhostIcon {
    pub(crate) rect: Rect,
    pub(crate) label: String,
    pub(crate) is_dir: bool,
    pub(crate) multiple: bool,
}
pub(crate) const GHOST_W: u32 = 176;
pub(crate) const GHOST_H: u32 = 32;
pub(crate) fn ghost_rect_at(layout: &Layout, x: f64, y: f64) -> Rect {
    let w = GHOST_W.min(layout.width.max(1) as u32);
    let h = GHOST_H.min(layout.height.max(1) as u32);
    let max_x = (layout.width - w as i32).max(0);
    let max_y = (layout.height - h as i32).max(0);
    let gx = (x.round() as i32 + 14).clamp(0, max_x);
    let gy = (y.round() as i32 + 10).clamp(0, max_y);
    Rect::new(gx, gy, w, h)
}
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn drop_target_at(
    layout: &Layout,
    places: &[Place],
    entries: &[Entry],
    scroll: i32,
    x: f64,
    y: f64,
) -> Option<DropTarget> {
    if let Some(place) = (0..places.len()).find(|index| {
        layout.place_visible(*index) && layout.side_item_rect(*index).contains(x, y)
    }) {
        return Some(DropTarget::Place(place));
    }
    if let Some(row) = layout.row_at(x, y, scroll, entries.len()) {
        let entry = &entries[row];
        if entry.is_dir && !entry.broken {
            return Some(DropTarget::Row(row));
        }
    }
    None
}
