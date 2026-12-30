//! View modes (list/grid), grid geometry, zoom levels and persisted settings.
use crate::state::{Layout, ListColumns, ROW_H};
use rgui_core::Rect;
use std::{
    fs, io,
    ops::Range,
    path::PathBuf,
};

const ICON_SIZES: [i32; 12] = [20, 28, 36, 48, 64, 84, 102, 124, 148, 176, 208, 256];
pub(crate) const DEFAULT_ZOOM: usize = 2;
pub(crate) const MAX_ZOOM: usize = ICON_SIZES.len() - 1;
const THIS_PC_BASE_CARD_W: i32 = 260;
const THIS_PC_BASE_CARD_H: i32 = 92;
const THIS_PC_BASE_FOLDER_H: i32 = 68;
pub(crate) const THIS_PC_SECTION_H: i32 = 34;
pub(crate) const THIS_PC_BASE_ICON: i32 = 40;
pub(crate) const THIS_PC_BASE_DRIVE_ICON: i32 = 48;

pub(crate) fn this_pc_scale(zoom: usize) -> f32 {
    let percent = (70 + zoom.min(MAX_ZOOM) as i32 * 15).min(200);
    percent as f32 / 100.0
}

fn scaled_px(value: i32, zoom: usize) -> i32 {
    ((value as f32) * this_pc_scale(zoom)).round() as i32
}

pub(crate) fn this_pc_card_height(zoom: usize) -> i32 {
    scaled_px(THIS_PC_BASE_CARD_H, zoom).max(64)
}

pub(crate) fn this_pc_folder_height(zoom: usize) -> i32 {
    scaled_px(THIS_PC_BASE_FOLDER_H, zoom).max(48)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ViewMode {
    #[default]
    List,
    Grid,
    ThisPc,
}

impl ViewMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::List => "List",
            Self::Grid | Self::ThisPc => "Grid",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "List" => Some(Self::List),
            "Grid" => Some(Self::Grid),
            _ => None,
        }
    }

    pub(crate) fn load_preference() -> Self {
        preference_path("view")
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| Self::from_name(text.trim()))
            .unwrap_or_default()
    }

    pub(crate) fn save_preference(self) -> io::Result<()> {
        write_preference("view", &format!("{}\n", self.label()))
    }
}

pub(crate) fn icon_size(zoom: usize) -> i32 {
    ICON_SIZES[zoom.min(MAX_ZOOM)]
}

pub(crate) fn load_zoom_preference() -> usize {
    preference_path("zoom")
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse::<usize>().ok())
        .map(|zoom| zoom.min(MAX_ZOOM))
        .unwrap_or(DEFAULT_ZOOM)
}

pub(crate) fn save_zoom_preference(zoom: usize) -> io::Result<()> {
    write_preference("zoom", &format!("{}\n", zoom.min(MAX_ZOOM)))
}

pub(crate) fn load_columns_preference() -> ListColumns {
    preference_path("columns")
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|text| ListColumns::parse(&text))
        .unwrap_or_default()
}

pub(crate) fn save_columns_preference(columns: ListColumns) -> io::Result<()> {
    write_preference("columns", &columns.encode())
}

pub(crate) const DEFAULT_NOTICE_TIMEOUT: u32 = 5;
pub(crate) const MIN_NOTICE_TIMEOUT: u32 = 1;
pub(crate) const MAX_NOTICE_TIMEOUT: u32 = 60;

pub(crate) fn load_notice_timeout_preference() -> u32 {
    preference_path("notice_timeout")
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse::<u32>().ok())
        .map(|seconds| seconds.clamp(MIN_NOTICE_TIMEOUT, MAX_NOTICE_TIMEOUT))
        .unwrap_or(DEFAULT_NOTICE_TIMEOUT)
}

pub(crate) fn save_notice_timeout_preference(seconds: u32) -> io::Result<()> {
    let clamped = seconds.clamp(MIN_NOTICE_TIMEOUT, MAX_NOTICE_TIMEOUT);
    write_preference("notice_timeout", &format!("{clamped}\n"))
}

pub(crate) fn load_hidden_preference() -> bool {
    match preference_path("hidden")
        .and_then(|path| fs::read_to_string(&path).ok())
    {
        Some(text) => !matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        None => false,
    }
}

pub(crate) fn save_hidden_preference(show: bool) -> io::Result<()> {
    write_preference("hidden", if show { "1\n" } else { "0\n" })
}

/// Local ranking preference: closest-to-home matches first (enabled by default).
pub(crate) fn load_search_home_first_preference() -> bool {
    match preference_path("search_home_first")
        .and_then(|path| fs::read_to_string(path).ok())
    {
        Some(text) => !matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        None => true,
    }
}

fn preference_path(name: &str) -> Option<PathBuf> {
    let config = crate::sys::config_home().filter(|path| path.is_absolute())?;
    Some(config.join("rfiles").join(name))
}

fn write_preference(name: &str, value: &str) -> io::Result<()> {
    let path = preference_path(name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "HOME or XDG_CONFIG_HOME is required",
        )
    })?;
    fs::create_dir_all(path.parent().unwrap())?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, value)?;
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

pub(crate) fn viewport(layout: &Layout, mode: ViewMode) -> Rect {
    match mode {
        ViewMode::List => layout.rows,
        ViewMode::Grid | ViewMode::ThisPc => layout.list,
    }
}

pub(crate) fn this_pc_columns(viewport: Rect, zoom: usize) -> usize {
    (viewport.w as i32 / scaled_px(THIS_PC_BASE_CARD_W, zoom).max(180))
        .max(1) as usize
}

fn grid_min_width(zoom: usize) -> i32 {
    icon_size(zoom) + 60
}

pub(crate) fn grid_cell_height(zoom: usize) -> i32 {
    icon_size(zoom) + 56
}

pub(crate) fn grid_columns(viewport: Rect, zoom: usize) -> usize {
    (viewport.w as i32 / grid_min_width(zoom)).max(1) as usize
}

pub(crate) fn grid_cell_width(viewport: Rect, zoom: usize) -> i32 {
    (viewport.w as i32 / grid_columns(viewport, zoom) as i32).max(1)
}

fn this_pc_folder_rows(layout: &Layout, count: usize, zoom: usize) -> i32 {
    let folders = layout.this_pc_folders.min(count);
    let cols = this_pc_columns(layout.list, zoom);
    (folders as i32 + cols as i32 - 1) / cols as i32
}

fn this_pc_drive_top(layout: &Layout, count: usize, zoom: usize) -> i32 {
    THIS_PC_SECTION_H
        + this_pc_folder_rows(layout, count, zoom) * this_pc_folder_height(zoom)
        + THIS_PC_SECTION_H
}

pub(crate) fn content_height(
    layout: &Layout,
    mode: ViewMode,
    count: usize,
    zoom: usize,
) -> i32 {
    match mode {
        ViewMode::List => (count as i32).saturating_mul(ROW_H),
        ViewMode::Grid => {
            let cols = grid_columns(layout.list, zoom);
            let rows = count.div_ceil(cols);
            (rows as i32).saturating_mul(grid_cell_height(zoom))
        }
        ViewMode::ThisPc => {
            let cols = this_pc_columns(layout.list, zoom);
            let folders = layout.this_pc_folders.min(count);
            let drives = count.saturating_sub(folders);
            let drive_rows = drives.div_ceil(cols);
            this_pc_drive_top(layout, count, zoom)
                + (drive_rows as i32).saturating_mul(this_pc_card_height(zoom))
        }
    }
}

pub(crate) fn item_top(layout: &Layout, mode: ViewMode, index: usize, zoom: usize) -> i32 {
    match mode {
        ViewMode::List => (index as i32).saturating_mul(ROW_H),
        ViewMode::Grid => {
            let cols = grid_columns(layout.list, zoom);
            ((index / cols) as i32).saturating_mul(grid_cell_height(zoom))
        }
        ViewMode::ThisPc => {
            let cols = this_pc_columns(layout.list, zoom);
            let folders = layout.this_pc_folders;
            if index < folders {
                THIS_PC_SECTION_H
                    + ((index / cols) as i32).saturating_mul(this_pc_folder_height(zoom))
            } else {
                let drive = index - folders;
                this_pc_drive_top(layout, folders.max(index + 1), zoom)
                    + ((drive / cols) as i32).saturating_mul(this_pc_card_height(zoom))
            }
        }
    }
}

pub(crate) fn item_height(layout: &Layout, mode: ViewMode, index: usize, zoom: usize) -> i32 {
    match mode {
        ViewMode::List => ROW_H,
        ViewMode::Grid => grid_cell_height(zoom),
        ViewMode::ThisPc => {
            if index < layout.this_pc_folders {
                this_pc_folder_height(zoom)
            } else {
                this_pc_card_height(zoom)
            }
        }
    }
}

pub(crate) const SCROLLBAR_WIDTH: i32 = 10;
pub(crate) const SCROLLBAR_MARGIN: i32 = 4;
pub(crate) const SCROLLBAR_MIN_THUMB: i32 = 28;
pub(crate) const SCROLLBAR_MAX_THUMB: i32 = 64;

#[derive(Clone, Copy)]
pub(crate) struct ScrollbarGeometry {
    pub(crate) track: Rect,
    pub(crate) thumb_h: i32,
    pub(crate) max_scroll: i32,
    pub(crate) travel: i32,
}

impl ScrollbarGeometry {
    pub(crate) fn thumb_rect(&self, scroll: i32) -> Rect {
        let offset = if self.travel > 0 && self.max_scroll > 0 {
            let scroll = scroll.clamp(0, self.max_scroll) as i64;
            ((scroll * self.travel as i64 + self.max_scroll as i64 / 2) / self.max_scroll as i64)
                as i32
        } else {
            0
        };
        Rect::new(
            self.track.x,
            self.track.y + offset,
            self.track.w,
            self.thumb_h as u32,
        )
    }

    pub(crate) fn scroll_for_thumb_y(&self, thumb_y: i32) -> i32 {
        if self.travel <= 0 || self.max_scroll <= 0 {
            return 0;
        }
        let rel = (thumb_y - self.track.y).clamp(0, self.travel);
        ((rel as i64 * self.max_scroll as i64 + self.travel as i64 / 2) / self.travel as i64)
            as i32
    }
}

pub(crate) fn scrollbar(
    layout: &Layout,
    mode: ViewMode,
    count: usize,
    zoom: usize,
) -> Option<ScrollbarGeometry> {
    let viewport = viewport(layout, mode);
    if viewport.w == 0 || viewport.h == 0 {
        return None;
    }
    let content = content_height(layout, mode, count, zoom);
    let max_scroll = (content - viewport.h as i32).max(0);
    if max_scroll == 0 || viewport.w as i32 <= SCROLLBAR_WIDTH + SCROLLBAR_MARGIN * 2 {
        return None;
    }
    let track_h = (viewport.h as i32 - 12).max(8);
    let track = Rect::new(
        viewport.x + viewport.w as i32 - SCROLLBAR_WIDTH - SCROLLBAR_MARGIN,
        viewport.y + 6,
        SCROLLBAR_WIDTH as u32,
        track_h as u32,
    );
    let max_thumb = SCROLLBAR_MAX_THUMB.min(track_h).max(8);
    let min_thumb = SCROLLBAR_MIN_THUMB.min(max_thumb);
    let thumb_h = ((track_h as i64 * viewport.h as i64) / content.max(1) as i64)
        .clamp(min_thumb as i64, max_thumb as i64) as i32;
    Some(ScrollbarGeometry {
        track,
        thumb_h,
        max_scroll,
        travel: track_h - thumb_h,
    })
}

pub(crate) fn item_rect(
    layout: &Layout,
    mode: ViewMode,
    index: usize,
    scroll: i32,
    zoom: usize,
) -> Rect {
    let viewport = viewport(layout, mode);
    match mode {
        ViewMode::List => Rect::new(
            viewport.x,
            viewport.y + item_top(layout, mode, index, zoom) - scroll,
            viewport.w,
            ROW_H as u32,
        ),
        ViewMode::Grid => {
            let cols = grid_columns(viewport, zoom);
            let cell_w = grid_cell_width(viewport, zoom);
            let col = index % cols;
            let row = index / cols;
            Rect::new(
                viewport.x + col as i32 * cell_w,
                viewport.y + row as i32 * grid_cell_height(zoom) - scroll,
                cell_w as u32,
                grid_cell_height(zoom) as u32,
            )
        }
        ViewMode::ThisPc => {
            let cols = this_pc_columns(viewport, zoom);
            let cell_w = (viewport.w as i32 / cols as i32).max(1);
            let folders = layout.this_pc_folders;
            let col = if index < folders {
                index % cols
            } else {
                (index - folders) % cols
            };
            let top = item_top(layout, ViewMode::ThisPc, index, zoom);
            let height = item_height(layout, ViewMode::ThisPc, index, zoom);
            Rect::new(
                viewport.x + col as i32 * cell_w,
                viewport.y + top - scroll,
                cell_w as u32,
                height as u32,
            )
        }
    }
}

pub(crate) fn char_byte_index(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(offset, _)| offset)
        .unwrap_or(text.len())
}

pub(crate) fn inline_text_window<F: Fn(&str) -> i32>(
    text: &str,
    cursor: usize,
    max_w: i32,
    measure: F,
    caret_w: i32,
) -> (usize, usize) {
    let count = text.chars().count();
    let cursor = cursor.min(count);
    let max_w = max_w.max(0);
    let width_of = |from: usize, to: usize| {
        let start = char_byte_index(text, from);
        let end = char_byte_index(text, to);
        measure(&text[start..end])
    };
    if width_of(0, count) + caret_w <= max_w {
        return (0, count);
    }
    let mut first = cursor;
    let mut last = cursor;
    while last < count && width_of(first, last + 1) + caret_w <= max_w {
        last += 1;
    }
    while first > 0 && width_of(first - 1, last) + caret_w <= max_w {
        first -= 1;
    }
    (first, last)
}

pub(crate) fn inline_edit_rect(
    layout: &Layout,
    mode: ViewMode,
    index: usize,
    scroll: i32,
    zoom: usize,
    content_width: i32,
) -> Rect {
    match mode {
        ViewMode::List => {
            let y = layout.rows.y + index as i32 * ROW_H - scroll;
            Rect::new(
                layout.name_x() - 3,
                y + 2,
                (layout.name_w() + 6).max(0) as u32,
                (ROW_H - 4).max(0) as u32,
            )
        }
        ViewMode::Grid => {
            let cell = item_rect(layout, mode, index, scroll, zoom);
            let max_w = (cell.w as i32 - 12).max(1);
            let desired = (content_width + 16).max(44);
            let box_w = desired.min(max_w);
            Rect::new(
                cell.x + (cell.w as i32 - box_w) / 2,
                cell.y + cell.h as i32 - 30,
                box_w.max(0) as u32,
                22,
            )
        }
        ViewMode::ThisPc => Rect::new(0, 0, 0, 0),
    }
}

pub(crate) fn item_at(
    layout: &Layout,
    mode: ViewMode,
    x: f64,
    y: f64,
    scroll: i32,
    count: usize,
    zoom: usize,
) -> Option<usize> {
    let viewport = viewport(layout, mode);
    if !viewport.contains(x, y) {
        return None;
    }
    let local_y = y as i32 - viewport.y + scroll.max(0);
    if local_y < 0 {
        return None;
    }
    match mode {
        ViewMode::List => {
            let index = (local_y / ROW_H) as usize;
            (index < count).then_some(index)
        }
        ViewMode::Grid => {
            let cols = grid_columns(viewport, zoom);
            let cell_w = grid_cell_width(viewport, zoom);
            let col = ((x as i32 - viewport.x) / cell_w).max(0) as usize;
            if col >= cols {
                return None;
            }
            let row = (local_y / grid_cell_height(zoom)).max(0) as usize;
            let index = row * cols + col;
            (index < count).then_some(index)
        }
        ViewMode::ThisPc => {
            let cols = this_pc_columns(viewport, zoom);
            let cell_w = (viewport.w as i32 / cols as i32).max(1);
            let col = ((x as i32 - viewport.x) / cell_w).max(0) as usize;
            if col >= cols {
                return None;
            }
            let folder_h = this_pc_folder_height(zoom);
            let card_h = this_pc_card_height(zoom);
            let folders = layout.this_pc_folders.min(count);
            let folder_rows = this_pc_folder_rows(layout, count, zoom);
            let folders_bottom = THIS_PC_SECTION_H + folder_rows * folder_h;
            if local_y >= THIS_PC_SECTION_H && local_y < folders_bottom {
                let row = ((local_y - THIS_PC_SECTION_H) / folder_h) as usize;
                let index = row * cols + col;
                return (index < folders).then_some(index);
            }
            let drives_top = folders_bottom + THIS_PC_SECTION_H;
            if local_y < drives_top {
                return None;
            }
            let row = ((local_y - drives_top) / card_h) as usize;
            let index = folders + row * cols + col;
            (index < count).then_some(index)
        }
    }
}

pub(crate) fn visible_range(
    layout: &Layout,
    mode: ViewMode,
    scroll: i32,
    count: usize,
    zoom: usize,
) -> Range<usize> {
    let viewport = viewport(layout, mode);
    if viewport.w == 0 || viewport.h == 0 || count == 0 {
        return 0..0;
    }
    let scroll = scroll.max(0);
    match mode {
        ViewMode::List => {
            let first = (scroll / ROW_H) as usize;
            let visible = ((viewport.h as i32 + scroll.rem_euclid(ROW_H) + ROW_H - 1) / ROW_H)
                as usize
                + 1;
            let start = first.min(count);
            start..count.min(start.saturating_add(visible))
        }
        ViewMode::Grid => {
            let cols = grid_columns(viewport, zoom);
            let cell_h = grid_cell_height(zoom);
            let first_row = (scroll / cell_h) as usize;
            let visible_rows =
                ((viewport.h as i32 + scroll.rem_euclid(cell_h) + cell_h - 1) / cell_h) as usize
                    + 1;
            let start = first_row.saturating_mul(cols).min(count);
            start..count.min(start.saturating_add(visible_rows.saturating_mul(cols)))
        }
        ViewMode::ThisPc => {
            let _ = (viewport, scroll);
            0..count
        }
    }
}

pub(crate) fn page_step(layout: &Layout, mode: ViewMode, zoom: usize) -> i32 {
    let viewport = viewport(layout, mode);
    match mode {
        ViewMode::List => (viewport.h as usize / ROW_H as usize).max(1) as i32,
        ViewMode::Grid => {
            let cols = grid_columns(viewport, zoom) as i32;
            (viewport.h as i32 / grid_cell_height(zoom)).max(1) * cols
        }
        ViewMode::ThisPc => {
            let cols = this_pc_columns(viewport, zoom) as i32;
            (viewport.h as i32 / this_pc_card_height(zoom)).max(1) * cols
        }
    }
}

pub(crate) fn half_page_step(layout: &Layout, mode: ViewMode, zoom: usize) -> i32 {
    let page = page_step(layout, mode, zoom);
    let viewport = viewport(layout, mode);
    let cols = match mode {
        ViewMode::List => 1,
        ViewMode::Grid => grid_columns(viewport, zoom) as i32,
        ViewMode::ThisPc => this_pc_columns(viewport, zoom) as i32,
    }
    .max(1);
    let rows = (page / cols).max(1);
    (rows / 2).max(1) * cols
}

pub(crate) fn grid_move(
    layout: &Layout,
    mode: ViewMode,
    index: usize,
    code: u32,
    count: usize,
    zoom: usize,
) -> Option<usize> {
    let cols = match mode {
        ViewMode::ThisPc => this_pc_columns(layout.list, zoom) as i32,
        _ => grid_columns(layout.list, zoom) as i32,
    };
    let current = index as i32;
    let last = count.saturating_sub(1) as i32;
    let next = match code {
        103 => current - cols,
        108 => current + cols,
        105 => current - 1,
        106 => current + 1,
        _ => return None,
    };
    (count > 0).then(|| next.clamp(0, last) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_geometry_roundtrips_hit_testing() {
        let layout = Layout::new(900, 600, 0);
        for zoom in 0..=MAX_ZOOM {
            let cols = grid_columns(layout.list, zoom);
            assert!(cols > 1);
            for index in 0..20 {
                let scroll = item_top(&layout, ViewMode::Grid, index, zoom);
                let rect = item_rect(&layout, ViewMode::Grid, index, scroll, zoom);
                let x = rect.x as f64 + rect.w as f64 / 2.0;
                let y = rect.y as f64 + rect.h as f64 / 2.0;
                assert_eq!(
                    item_at(&layout, ViewMode::Grid, x, y, scroll, 20, zoom),
                    Some(index)
                );
            }
        }
    }

    #[test]
    fn this_pc_cards_use_rows_and_roundtrip_hit_testing() {
        let mut layout = Layout::new(900, 600, 0);
        let mode = ViewMode::ThisPc;
        assert_eq!(viewport(&layout, mode), layout.list);
        let zoom = 2;
        let cols = this_pc_columns(layout.list, zoom);
        assert!(cols >= 1);
        let folders = cols + 1;
        layout.this_pc_folders = folders;
        let count = folders + cols * 2;
        assert_eq!(
            item_height(&layout, mode, 0, zoom),
            this_pc_folder_height(zoom)
        );
        assert_eq!(
            item_height(&layout, mode, folders, zoom),
            this_pc_card_height(zoom)
        );
        for index in 0..count {
            let scroll = item_top(&layout, mode, index, zoom);
            let rect = item_rect(&layout, mode, index, scroll, zoom);
            let x = rect.x as f64 + rect.w as f64 / 2.0;
            let y = rect.y as f64 + rect.h as f64 / 2.0;
            assert_eq!(
                item_at(&layout, mode, x, y, scroll, count, zoom),
                Some(index)
            );
        }
    }

    #[test]
    fn grid_zoom_changes_columns_and_navigation() {
        let layout = Layout::new(900, 600, 0);
        assert!(grid_columns(layout.list, 0) >= grid_columns(layout.list, MAX_ZOOM));
        let cols = grid_columns(layout.list, DEFAULT_ZOOM);
        assert_eq!(
            grid_move(&layout, ViewMode::Grid, 0, 108, 50, DEFAULT_ZOOM),
            Some(cols.min(49))
        );
        assert_eq!(
            grid_move(&layout, ViewMode::Grid, cols.min(49), 103, 50, DEFAULT_ZOOM),
            Some(0)
        );
    }

    #[test]
    fn saved_view_names_parse_and_fallback() {
        assert_eq!(ViewMode::from_name("List"), Some(ViewMode::List));
        assert_eq!(ViewMode::from_name("Grid"), Some(ViewMode::Grid));
        assert_eq!(ViewMode::from_name("Other"), None);
        assert!(icon_size(0) < icon_size(MAX_ZOOM));
    }
}
