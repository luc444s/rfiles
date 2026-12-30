use crate::fs::{self, Entry, LoadResult, Place, PlaceKind, SortKey};
use crate::wake::{WakeReader, WakeWriter};
use rfiles::rsearch::{FuzzyMatcher, Ranked, RecursiveCorpus};
use crate::theme::Theme;
use rgui_core::{Color, Rect};
use rgui_draw::font::Strike;
use std::{
    collections::BTreeSet,
    ffi::OsString,
    path::PathBuf,
    sync::{
        atomic::AtomicBool,
        mpsc::{Receiver, Sender},
        Arc,
    },
    time::Instant,
};

pub(crate) const TOP_BG: Color = Color::rgb(244, 246, 249);
pub(crate) const SIDE_BG: Color = Color::rgb(238, 240, 245);
pub(crate) const LIST_BG: Color = Color::rgb(255, 255, 255);
pub(crate) const STATUS_BG: Color = Color::rgb(246, 247, 250);
pub(crate) const BORDER: Color = Color::rgb(220, 224, 231);
pub(crate) const TEXT: Color = Color::rgb(35, 40, 48);
pub(crate) const MUTED: Color = Color::rgb(116, 123, 136);
pub(crate) const FAINT: Color = Color::rgb(188, 194, 203);
pub(crate) const ACCENT: Color = Color::rgb(53, 132, 228);
pub(crate) const SELECT: Color = Color::rgb(202, 224, 252);
pub(crate) const FIELD: Color = Color::rgb(229, 233, 240);
pub(crate) const FOLDER: Color = Color::rgb(224, 171, 72);
pub(crate) const FOLDER_TAB: Color = Color::rgb(204, 148, 50);
pub(crate) const PAPER: Color = Color::rgb(238, 241, 246);
pub(crate) const PAPER_EDGE: Color = Color::rgb(154, 164, 180);
pub(crate) const CLOSE_BG: Color = Color::rgb(232, 235, 241);
pub(crate) const CLOSE_INK: Color = Color::rgb(82, 89, 102);

pub(crate) fn breadcrumb_trail(
    path: &std::path::Path,
    places: &[Place],
) -> Vec<(String, PathBuf)> {
    let shortcut = places
        .iter()
        .filter(|place| {
            place.kind == PlaceKind::Partition
                || place.kind == PlaceKind::Home
                || place.kind == PlaceKind::RecycleBin
                || place.kind.is_home_child()
        })
        .filter(|place| path.starts_with(&place.path))
        .max_by_key(|place| {
            (
                place.path.components().count(),
                place.path.as_os_str().len(),
            )
        });
    if let Some(place) = shortcut {
        let mut segments = vec![(place.label.clone(), place.path.clone())];
        let mut prefix = place.path.clone();
        if let Ok(rest) = path.strip_prefix(&place.path) {
            for component in rest.components() {
                if let std::path::Component::Normal(part) = component {
                    prefix.push(part);
                    segments.push((part.to_string_lossy().into_owned(), prefix.clone()));
                }
            }
        }
        return segments;
    }
    let mut segments = Vec::new();
    let mut prefix = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                prefix.push(component.as_os_str());
            }
            std::path::Component::Normal(part) => {
                prefix.push(part);
                segments.push((part.to_string_lossy().into_owned(), prefix.clone()));
            }
            _ => {}
        }
    }
    if segments.is_empty() {
        segments.push(("System".to_string(), path.to_path_buf()));
    }
    segments
}

pub(crate) const TOP_H: i32 = 80;
pub(crate) const TABS_H: i32 = 36;
pub(crate) const TOOLBAR_OFFSET: i32 = 6;
pub(crate) const TAB_W: i32 = 152;
pub(crate) const TAB_GAP: i32 = 6;
pub(crate) const TAB_X: i32 = 10;
pub(crate) const MAX_TABS: usize = 12;
pub(crate) const STATUS_H: i32 = 30;
pub(crate) const SIDE_W: i32 = 212;
pub(crate) const HEADER_H: i32 = 30;
pub(crate) const ROW_H: i32 = 28;
pub(crate) const SIZE_W: i32 = 82;
pub(crate) const TYPE_W: i32 = 124;
pub(crate) const MOD_W: i32 = 142;
pub(crate) const MENU_W: i32 = 240;
pub(crate) const SUBMENU_W: i32 = 220;
pub(crate) const MENU_ITEM_H: i32 = 28;
pub(crate) const MENU_SEP_H: i32 = 8;

pub(crate) fn this_pc_path() -> PathBuf {
    PathBuf::from("\0This PC")
}

pub(crate) fn is_this_pc_path(path: &std::path::Path) -> bool {
    path.as_os_str().as_encoded_bytes() == b"\0This PC"
}

pub(crate) struct SavedView {
    pub(crate) selected: BTreeSet<usize>,
    pub(crate) anchor: Option<usize>,
    pub(crate) cursor: Option<usize>,
    pub(crate) scroll: i32,
}

pub(crate) struct RecursiveSearch {
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) corpora: Vec<Option<Arc<RecursiveCorpus>>>,
    pub(crate) per_root: Vec<Vec<Ranked>>,
    pub(crate) ranked: Arc<Vec<Ranked>>,
    pub(crate) query: String,
    pub(crate) show_hidden: bool,
    pub(crate) pending: usize,
}
impl RecursiveSearch {
    pub(crate) fn match_row(&self, row: usize) -> Option<(&RecursiveCorpus, usize)> {
        let global = self.ranked.get(row)?.index;
        let root_index = global >> 32;
        let local = global & 0xffff_ffff;
        let corpus = self.corpora.get(root_index)?.as_deref()?;
        (local < corpus.len()).then_some((corpus, local))
    }
}
impl Default for RecursiveSearch {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            corpora: Vec::new(),
            per_root: Vec::new(),
            ranked: Arc::new(Vec::new()),
            query: String::new(),
            show_hidden: false,
            pending: 0,
        }
    }
}

pub(crate) struct SearchState {
    pub(crate) open: bool,
    pub(crate) universal: bool,
    pub(crate) universal_selected: usize,
    pub(crate) universal_scroll: usize,
    pub(crate) query: String,
    pub(crate) recursive: RecursiveSearch,
    pub(crate) matcher: FuzzyMatcher,
    pub(crate) saved: Option<SavedView>,
    pub(crate) searching: bool,
    pub(crate) error: Option<String>,
}
impl Default for SearchState {
    fn default() -> Self {
        Self {
            open: false,
            universal: false,
            universal_selected: 0,
            universal_scroll: 0,
            query: String::new(),
            recursive: RecursiveSearch::default(),
            matcher: FuzzyMatcher::new(),
            saved: None,
            searching: false,
            error: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Normal,
    Reload,
    Back,
    Forward,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryDirection {
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ListColumns {
    pub(crate) size: bool,
    pub(crate) kind: bool,
    pub(crate) modified: bool,
}

impl Default for ListColumns {
    fn default() -> Self {
        Self {
            size: true,
            kind: true,
            modified: true,
        }
    }
}

impl ListColumns {
    pub(crate) fn parse(text: &str) -> Self {
        let mut columns = Self {
            size: false,
            kind: false,
            modified: false,
        };
        for token in text.trim().split(',') {
            match token.trim() {
                "size" => columns.size = true,
                "type" => columns.kind = true,
                "modified" => columns.modified = true,
                _ => {}
            }
        }
        columns
    }

    pub(crate) fn encode(self) -> String {
        let mut out = String::from("name");
        if self.size {
            out.push_str(",size");
        }
        if self.kind {
            out.push_str(",type");
        }
        if self.modified {
            out.push_str(",modified");
        }
        out.push('\n');
        out
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) top: Rect,
    pub(crate) sidebar: Rect,
    pub(crate) list: Rect,
    pub(crate) status: Rect,
    pub(crate) header: Rect,
    pub(crate) rows: Rect,
    pub(crate) columns: ListColumns,
    search_open: bool,
    pub(crate) sidebar_scroll: i32,
    pub(crate) this_pc_folders: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    picker_footer: bool,
}
impl Layout {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn new(width: u32, height: u32, top_offset: i32) -> Self {
        Self::with_picker(width, height, top_offset, false)
    }
    pub(crate) fn with_picker(width: u32, height: u32, top_offset: i32, picker: bool) -> Self {
        let width = width.min(i32::MAX as u32) as i32;
        let height = height.min(i32::MAX as u32) as i32;
        let y0 = top_offset.clamp(0, height);
        let top_h = TOP_H.min((height - y0).max(0));
        let status_wanted = if picker { 56 } else { STATUS_H };
        let status_h = status_wanted.min((height - y0 - top_h).max(0));
        let body_y = y0 + top_h;
        let body_h = (height - body_y - status_h).max(0);
        let side_w = SIDE_W.min(width);
        let sidebar = Rect::new(0, body_y, side_w as u32, body_h as u32);
        let list = Rect::new(
            side_w,
            body_y,
            (width - side_w).max(0) as u32,
            body_h as u32,
        );
        let header_h = HEADER_H.min(body_h);
        let header = Rect::new(list.x, list.y, list.w, header_h as u32);
        let rows = Rect::new(
            list.x,
            list.y + header_h,
            list.w,
            (body_h - header_h).max(0) as u32,
        );
        Self {
            width,
            height,
            top: Rect::new(0, y0, width as u32, top_h as u32),
            sidebar,
            list,
            status: Rect::new(0, height - status_h, width as u32, status_h as u32),
            header,
            rows,
            columns: ListColumns::default(),
            search_open: false,
            sidebar_scroll: 0,
            this_pc_folders: 0,
            picker_footer: picker,
        }
    }
    pub(crate) fn set_search_open(&mut self, open: bool) {
        self.search_open = open;
    }
    pub(crate) fn regions(&self) -> Vec<Rect> {
        let mut regions = Vec::with_capacity(4);
        if self.top.w > 0 && self.top.h > 0 {
            regions.push(self.top);
        }
        if self.sidebar.w > 0 && self.sidebar.h > 0 {
            regions.push(self.sidebar);
        }
        if self.list.w > 0 && self.list.h > 0 {
            regions.push(self.list);
        }
        if self.status.w > 0 && self.status.h > 0 {
            regions.push(self.status);
        }
        regions
    }
    pub(crate) fn back_rect(&self) -> Rect {
        Rect::new(12, self.top.y + TABS_H + TOOLBAR_OFFSET, 28, 28)
    }
    pub(crate) fn forward_rect(&self) -> Rect {
        Rect::new(46, self.top.y + TABS_H + TOOLBAR_OFFSET, 28, 28)
    }
    pub(crate) fn up_rect(&self) -> Rect {
        Rect::new(80, self.top.y + TABS_H + TOOLBAR_OFFSET, 28, 28)
    }
    pub(crate) fn refresh_rect(&self) -> Rect {
        Rect::new(114, self.top.y + TABS_H + TOOLBAR_OFFSET, 28, 28)
    }
    pub(crate) fn close_rect(&self) -> Rect {
        Rect::new((self.width - 38).max(0), self.top.y + 3, 28, 29)
    }

    pub(crate) fn search_area(&self) -> Rect {
        let left = 150;
        let right = (self.width - 12).max(left);
        let available = (right - left).max(0);
        if available == 0 {
            return Rect::new(left, self.top.y + TABS_H + TOOLBAR_OFFSET - 4, 0, 36);
        }
        // Responsive field: compact when closed, wider while searching, and
        // always leaving room for the directory bar and window controls.
        let ratio = if self.search_open { 40 } else { 24 };
        let desired = available * ratio / 100;
        let minimum_path = 88.min(available / 3);
        let cap = 420.min((available - 8 - minimum_path).max(0));
        let minimum_search = 96.min(cap);
        let width = desired.min(cap).max(minimum_search);
        Rect::new((right - width).max(left), self.top.y + TABS_H + TOOLBAR_OFFSET - 4, width as u32, 36)
    }
    pub(crate) fn search_field_rect(&self) -> Rect {
        self.search_area()
    }
    pub(crate) fn path_rect(&self) -> Rect {
        let x = 150;
        let search = self.search_area();
        let w = (search.x - 8 - x).max(0);
        Rect::new(x, self.top.y + TABS_H + TOOLBAR_OFFSET - 4, w as u32, 36)
    }
    pub(crate) fn tab_capacity(&self) -> usize {
        let stride = TAB_W + TAB_GAP;
        let usable = (self.width - TAB_X - 98).max(0);
        ((usable + TAB_GAP) / stride).max(1) as usize
    }
    pub(crate) fn tab_start(&self, active: usize, count: usize) -> usize {
        active.saturating_sub(self.tab_capacity().saturating_sub(1))
            .min(count.saturating_sub(self.tab_capacity()))
    }
    pub(crate) fn tab_rect(&self, index: usize, active: usize, count: usize) -> Rect {
        let start = self.tab_start(active, count);
        let stride = TAB_W + TAB_GAP;
        let x = (TAB_X + (index.saturating_sub(start) as i32).saturating_mul(stride))
            .min(self.width.max(0));
        let w = (self.width - x - 48).clamp(0, TAB_W);
        Rect::new(x, self.top.y + 3, if index < start || index >= start + self.tab_capacity() { 0 } else { w as u32 }, 29)
    }
    pub(crate) fn tab_add_rect(&self, active: usize, count: usize) -> Rect {
        let visible = count.saturating_sub(self.tab_start(active, count)).min(self.tab_capacity());
        let stride = TAB_W + TAB_GAP;
        Rect::new((TAB_X + visible as i32 * stride).min((self.width - 36).max(0)),
            self.top.y + 3, 28.min(self.width.max(0)) as u32, 29)
    }
    pub(crate) fn side_item_rect(&self, index: usize) -> Rect {
        Rect::new(
            self.sidebar.x + 8,
            self.sidebar.y + 8 + index as i32 * 32 - self.sidebar_scroll,
            self.sidebar.w.saturating_sub(16),
            28,
        )
    }
    pub(crate) fn side_disclosure_rect(&self, index: usize) -> Rect {
        let item = self.side_item_rect(index);
        Rect::new(item.x, item.y, item.w.min(24), item.h)
    }
    pub(crate) fn sidebar_visible_rows(&self) -> i32 {
        let top = self.sidebar.y + 8;
        let bottom = self.settings_rect().y;
        ((bottom - top) / 32).max(0)
    }
    pub(crate) fn sidebar_max_scroll(&self, count: usize) -> i32 {
        (count as i32 - self.sidebar_visible_rows()).max(0) * 32
    }
    pub(crate) fn settings_rect(&self) -> Rect {
        let h = if self.sidebar.h >= 36 { 28 } else { 0 };
        Rect::new(
            self.sidebar.x + 8,
            self.sidebar.y + (self.sidebar.h as i32 - 36).max(0),
            self.sidebar.w.saturating_sub(16),
            h,
        )
    }
    pub(crate) fn picker_accept_rect(&self) -> Rect {
        let h = 32.min(self.status.h as i32);
        let y = self.status.y + ((self.status.h as i32 - h) / 2).max(0);
        Rect::new(
            (self.width - 12 - 112).max(0),
            y,
            112.min(self.width.max(0)) as u32,
            h.max(0) as u32,
        )
    }
    pub(crate) fn picker_cancel_rect(&self) -> Rect {
        let accept = self.picker_accept_rect();
        let h = accept.h as i32;
        Rect::new(
            (accept.x - 8 - 92).max(0),
            accept.y,
            92.min(accept.x.saturating_sub(8).max(0)) as u32,
            h as u32,
        )
    }
    pub(crate) fn picker_name_rect(&self) -> Rect {
        let accept = self.picker_accept_rect();
        let cancel = self.picker_cancel_rect();
        let x = self.status.x + 14;
        let right = (cancel.x - 12).max(x);
        Rect::new(
            x,
            accept.y,
            (right - x).max(0) as u32,
            accept.h,
        )
    }
    pub(crate) fn place_visible(&self, index: usize) -> bool {
        let item = self.side_item_rect(index);
        item.y >= self.sidebar.y && item.y + item.h as i32 <= self.settings_rect().y
    }
    pub(crate) fn name_x(&self) -> i32 {
        self.list.x + 38
    }
    pub(crate) fn modified_x(&self) -> i32 {
        (self.list.x + self.list.w as i32 - MOD_W).max(self.list.x)
    }
    pub(crate) fn type_x(&self) -> i32 {
        let right = if self.columns.modified {
            self.modified_x()
        } else {
            self.list.x + self.list.w as i32
        };
        (right - TYPE_W).max(self.list.x)
    }
    pub(crate) fn size_x(&self) -> i32 {
        let right = if self.columns.kind {
            self.type_x()
        } else if self.columns.modified {
            self.modified_x()
        } else {
            self.list.x + self.list.w as i32
        };
        (right - SIZE_W).max(self.list.x)
    }
    fn columns_left_x(&self) -> i32 {
        if self.columns.size {
            self.size_x()
        } else if self.columns.kind {
            self.type_x()
        } else if self.columns.modified {
            self.modified_x()
        } else {
            self.list.x + self.list.w as i32
        }
    }
    pub(crate) fn name_w(&self) -> i32 {
        (self.columns_left_x() - self.name_x() - 8).max(0)
    }
    pub(crate) fn header_sort_key(&self, x: f64) -> Option<SortKey> {
        let x = x as i32;
        if x < self.list.x || x >= self.list.x + self.list.w as i32 {
            return None;
        }
        if self.columns.modified
            && x >= self.modified_x()
            && x < self.modified_x() + MOD_W
        {
            return Some(SortKey::Modified);
        }
        if self.columns.kind && x >= self.type_x() && x < self.type_x() + TYPE_W {
            return Some(SortKey::Type);
        }
        if self.columns.size && x >= self.size_x() && x < self.size_x() + SIZE_W {
            return Some(SortKey::Size);
        }
        (x < self.columns_left_x()).then_some(SortKey::Name)
    }
    pub(crate) fn row_at(&self, x: f64, y: f64, scroll: i32, count: usize) -> Option<usize> {
        if !self.rows.contains(x, y) || x < self.rows.x as f64 {
            return None;
        }
        let local = (y as i32 - self.rows.y + scroll).max(0);
        let index = (local / ROW_H) as usize;
        (index < count && x >= self.rows.x as f64).then_some(index)
    }
}

pub(crate) fn menu_height(items: &[MenuEntry]) -> i32 {
    items
        .iter()
        .map(|item| MENU_ITEM_H + if item.separator { MENU_SEP_H } else { 0 })
        .sum::<i32>()
        + 8
}
pub(crate) fn menu_rects(menu: &Menu, layout: &Layout) -> (Rect, Option<Rect>) {
    let h = menu_height(&menu.items);
    let x = menu.x.clamp(0, (layout.width - MENU_W).max(0));
    let y = menu.y.clamp(0, (layout.height - h).max(0));
    let main = Rect::new(x, y, MENU_W as u32, h as u32);
    let sub = if menu.submenu_open {
        let sh = menu_height(&menu.submenu);
        let sx = if x + MENU_W + SUBMENU_W <= layout.width {
            x + MENU_W
        } else {
            (x - SUBMENU_W).max(0)
        };
        let sy = y.clamp(0, (layout.height - sh).max(0));
        Some(Rect::new(sx, sy, SUBMENU_W as u32, sh as u32))
    } else {
        None
    };
    (main, sub)
}
pub(crate) fn menu_hit(items: &[MenuEntry], rect: Rect, x: f64, y: f64) -> Option<usize> {
    if !rect.contains(x, y) {
        return None;
    }
    let mut yy = rect.y + 4;
    for (index, item) in items.iter().enumerate() {
        if (yy..yy + MENU_ITEM_H).contains(&(y as i32)) {
            return Some(index);
        }
        yy += MENU_ITEM_H + if item.separator { MENU_SEP_H } else { 0 };
    }
    None
}
pub(crate) fn dialog_rect(layout: &Layout, dialog: &Dialog) -> Rect {
    let w = 440.min(layout.width - 16).max(200);
    let wanted = match dialog.kind {
        DialogKind::Input { .. } => 168,
        DialogKind::Properties => 300,
        DialogKind::ConfirmUndo => 190,
        DialogKind::AppChooser { .. } => 460,
    };
    let h = wanted.min(layout.height - 16).max(120);
    Rect::new(
        (layout.width - w) / 2,
        (layout.height - h) / 2,
        w as u32,
        h as u32,
    )
}
pub(crate) fn dialog_buttons(layout: &Layout, dialog: &Dialog) -> (Rect, Rect) {
    let r = dialog_rect(layout, dialog);
    let ok = Rect::new(
        r.x + r.w as i32 - 12 - 96,
        r.y + r.h as i32 - 12 - 28,
        96,
        28,
    );
    let cancel = Rect::new(ok.x - 8 - 96, ok.y, 96, 28);
    (cancel, ok)
}
pub(crate) const APP_CHOOSER_ROW_H: i32 = 30;

pub(crate) fn app_chooser_list_rect(layout: &Layout, dialog: &Dialog) -> Rect {
    let r = dialog_rect(layout, dialog);
    Rect::new(
        r.x + 12,
        r.y + 58,
        (r.w as i32 - 30).max(0) as u32,
        (r.h as i32 - 58 - 52).max(0) as u32,
    )
}

pub(crate) fn app_chooser_max_scroll(layout: &Layout, dialog: &Dialog, count: usize) -> i32 {
    let list = app_chooser_list_rect(layout, dialog);
    (count as i32 * APP_CHOOSER_ROW_H - list.h as i32).max(0)
}

pub(crate) fn menu_entries_background(paste: bool) -> Vec<MenuEntry> {
    vec![
        MenuEntry {
            id: MenuItemId::NewFolder,
            label: "New Folder".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::NewWindow,
            label: "New Window".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::NewTab,
            label: "New Tab".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenViewMenu,
            label: "View".into(),
            enabled: true,
            submenu: true,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenSortMenu,
            label: "Sort by".into(),
            enabled: true,
            submenu: true,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenDefault,
            label: "Open With".into(),
            enabled: true,
            submenu: true,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Paste,
            label: "Paste".into(),
            enabled: paste,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::SelectAll,
            label: "Select All".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Properties,
            label: "Properties".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
    ]
}
pub(crate) fn menu_entries_header() -> Vec<MenuEntry> {
    vec![
        MenuEntry {
            id: MenuItemId::OpenViewMenu,
            label: "View".into(),
            enabled: true,
            submenu: true,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenSortMenu,
            label: "Sort by".into(),
            enabled: true,
            submenu: true,
            separator: false,
            checked: None,
        },
    ]
}

pub(crate) fn menu_entries_columns(columns: ListColumns) -> Vec<MenuEntry> {
    let toggle = |id, visible: bool, name: &str| MenuEntry {
        id,
        label: name.into(),
        enabled: true,
        submenu: false,
        separator: false,
        checked: Some(visible),
    };
    vec![
        toggle(MenuItemId::ToggleColumnSize, columns.size, "Size"),
        toggle(MenuItemId::ToggleColumnType, columns.kind, "Type"),
        toggle(
            MenuItemId::ToggleColumnModified,
            columns.modified,
            "Modified",
        ),
    ]
}

pub(crate) fn menu_entries_sort(sort: SortKey) -> Vec<MenuEntry> {
    let item = |id, name: &str, key: SortKey| MenuEntry {
        id,
        label: name.into(),
        enabled: true,
        submenu: false,
        separator: false,
        checked: Some(sort == key),
    };
    vec![
        item(MenuItemId::SortByName, "Name", SortKey::Name),
        item(MenuItemId::SortBySize, "Size", SortKey::Size),
        item(MenuItemId::SortByType, "Type", SortKey::Type),
        item(MenuItemId::SortByModified, "Modified", SortKey::Modified),
    ]
}

pub(crate) fn menu_entries_place() -> Vec<MenuEntry> {
    vec![
        MenuEntry {
            id: MenuItemId::Open,
            label: "Open".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenNewTab,
            label: "Open in New Tab".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenNewWindow,
            label: "Open in New Window".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::OpenDefault,
            label: "Open With".into(),
            enabled: true,
            submenu: true,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Properties,
            label: "Properties".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
    ]
}
pub(crate) fn menu_entries_files(in_trash: bool) -> Vec<MenuEntry> {
    let mut entries = vec![
        MenuEntry {
            id: MenuItemId::OpenDefault,
            label: "Open With".into(),
            enabled: true,
            submenu: true,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Cut,
            label: "Cut".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Copy,
            label: "Copy".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::MoveTo,
            label: "Move To...".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::CopyTo,
            label: "Copy To...".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Rename,
            label: "Rename".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Compress,
            label: "Compress...".into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: if in_trash { MenuItemId::DeletePermanent } else { MenuItemId::Trash },
            label: if in_trash { "Delete Permanently" } else { "Move to Trash" }.into(),
            enabled: true,
            submenu: false,
            separator: true,
            checked: None,
        },
        MenuEntry {
            id: MenuItemId::Properties,
            label: "Properties".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        },
    ];
    if in_trash {
        entries.insert(
            1,
            MenuEntry {
                id: MenuItemId::Restore,
                label: "Restore".into(),
                enabled: true,
                submenu: false,
                separator: true,
                checked: None,
            },
        );
    }
    entries
}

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuItemId {
    NewFolder,
    NewWindow,
    NewTab,
    Open,
    OpenNewTab,
    OpenNewWindow,
    OpenDefault,
    OpenOther,
    RunProgram,
    Paste,
    Cut,
    Copy,
    MoveTo,
    CopyTo,
    Rename,
    Compress,
    Restore,
    Trash,
    DeletePermanent,
    OpenViewMenu,
    OpenSortMenu,
    ToggleColumnSize,
    ToggleColumnType,
    ToggleColumnModified,
    SortByName,
    SortBySize,
    SortByType,
    SortByModified,
    SelectAll,
    Properties,
}
#[derive(Clone)]
pub(crate) struct MenuEntry {
    pub(crate) id: MenuItemId,
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) submenu: bool,
    pub(crate) separator: bool,
    /// Menu item with a circular mark: `Some(true)` is filled, `Some(false)` empty.
    pub(crate) checked: Option<bool>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuTarget {
    Background,
    Entries,
    Place,
    ThisPc,
    Header,
}
pub(crate) struct Menu {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) target: MenuTarget,
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) dir: PathBuf,
    pub(crate) items: Vec<MenuEntry>,
    pub(crate) submenu: Vec<MenuEntry>,
    pub(crate) submenu_open: bool,
    pub(crate) hover: Option<usize>,
    pub(crate) submenu_hover: Option<usize>,
}

pub(crate) enum InputPurpose {
    MoveTo { paths: Vec<PathBuf> },
    CopyTo { paths: Vec<PathBuf> },
    Compress { dir: PathBuf, names: Vec<OsString> },
}
#[derive(Clone, Copy)]
pub(crate) struct HeldKey {
    pub(crate) code: u32,
    pub(crate) ctrl: bool,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
    pub(crate) next_due: Instant,
}
#[derive(Clone)]
pub(crate) struct InlineEdit {
    pub(crate) path: PathBuf,
    pub(crate) text: String,
    /// Insertion caret as a character index in `text`.
    pub(crate) cursor: usize,
    /// Selection anchor as a character index; `None` means no selection.
    pub(crate) anchor: Option<usize>,
    /// True while the pointer is dragging a text selection inside the field.
    pub(crate) selecting: bool,
}
pub(crate) enum DialogKind {
    Input {
        purpose: InputPurpose,
        action: &'static str,
    },
    Properties,
    ConfirmUndo,
    AppChooser {
        paths: Vec<PathBuf>,
        apps: Vec<(String, String)>,
        scroll: i32,
    },
}
pub(crate) struct Dialog {
    pub(crate) kind: DialogKind,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) error: Option<String>,
    pub(crate) lines: Vec<String>,
}

#[derive(Clone, Copy)]
pub(crate) struct Fonts {
    pub(crate) small: Strike<'static>,
    pub(crate) body: Strike<'static>,
    pub(crate) title: Strike<'static>,
    pub(crate) status: Strike<'static>,
    pub(crate) mono: Strike<'static>,
}

#[derive(Clone, Copy)]
pub(crate) struct ScrollbarDrag {
    pub(crate) grab_offset: i32,
}

pub(crate) struct Files {
    pub(crate) layout: Layout,
    pub(crate) fonts: Fonts,
    pub(crate) font_choice: crate::font::FontChoice,
    pub(crate) key_repeat_rate: u32,
    pub(crate) scroll_speed: u32,
    pub(crate) caps_lock: bool,
    #[cfg(not(windows))]
    pub(crate) resize_mode: crate::gui::ResizeMode,
    pub(crate) held_key: Option<HeldKey>,
    pub(crate) scale: u32,
    pub(crate) places: Vec<Place>,
    pub(crate) sidebar_focus: Option<usize>,
    pub(crate) drives: Vec<fs::DriveInfo>,
    pub(crate) this_pc_folders_expanded: bool,
    pub(crate) this_pc_drives_expanded: bool,
    pub(crate) home_children: Vec<Place>,
    pub(crate) home_expanded: bool,
    pub(crate) partitions: Vec<Place>,
    pub(crate) disks_expanded: bool,
    pub(crate) theme: Theme,
    pub(crate) window_bar: crate::window_bar::WindowBar,
    pub(crate) titlebar: crate::titlebar::TitlebarConfig,
    pub(crate) settings: Option<crate::settings::SettingsModal>,
    pub(crate) view_mode: crate::view::ViewMode,
    pub(crate) vim: crate::vim::Vim,
    pub(crate) grid_zoom: usize,
    pub(crate) marquee: Option<crate::marquee::Marquee>,
    pub(crate) current: Option<PathBuf>,
    pub(crate) tabs: Vec<TabView>,
    pub(crate) active_tab: usize,
    pub(crate) current_display: String,
    pub(crate) path_hits: Vec<(Rect, PathBuf)>,
    pub(crate) entries: Arc<Vec<Entry>>,
    pub(crate) sort: SortKey,
    pub(crate) descending: bool,
    pub(crate) show_hidden: bool,
    pub(crate) search_home_first: bool,
    pub(crate) selected: BTreeSet<usize>,
    pub(crate) anchor: Option<usize>,
    pub(crate) cursor: Option<usize>,
    pub(crate) scroll: i32,
    pub(crate) scrollbar_drag: Option<ScrollbarDrag>,
    pub(crate) scrollbar_visible_until: Option<Instant>,
    pub(crate) editing: bool,
    pub(crate) edit_text: String,
    pub(crate) inline_edit: Option<InlineEdit>,
    pub(crate) pending_inline_edit: Option<PathBuf>,
    pub(crate) pending_select_path: Option<PathBuf>,
    pub(crate) error: Option<String>,
    pub(crate) notice: Option<String>,
    pub(crate) notice_deadline: Option<Instant>,
    pub(crate) notice_timeout: u32,
    pub(crate) loading: bool,
    pub(crate) pending_id: u64,
    pub(crate) pending_action: Action,
    pub(crate) last_click: Option<(Instant, usize, f64, f64)>,
    pub(crate) back: Vec<PathBuf>,
    pub(crate) forward: Vec<PathBuf>,
    pub(crate) sender: Sender<LoadResult>,
    pub(crate) receiver: Receiver<LoadResult>,
    pub(crate) wake_reader: WakeReader,
    pub(crate) wake_writer: WakeWriter,
    pub(crate) trace: bool,
    pub(crate) clipboard: Option<Clipboard>,
    pub(crate) drag: Option<DragState>,
    pub(crate) touch: Option<TouchGesture>,
    pub(crate) external_drag: Option<ExternalDrag>,
    pub(crate) ghost: Option<GhostIcon>,
    pub(crate) exported: Option<Vec<PathBuf>>,
    pub(crate) menu: Option<Menu>,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) preview: Option<crate::preview::QuickPreview>,
    pub(crate) preview_engine: crate::preview::PreviewEngine,
    pub(crate) space_down: bool,
    pub(crate) space_previewed: bool,
    pub(crate) space_release_due: Option<Instant>,
    pub(crate) overlay_rect: Option<Rect>,
    pub(crate) undo_stack: Vec<fs::UndoOp>,
    pub(crate) redo_stack: Vec<fs::UndoOp>,
    pub(crate) history_pending: Option<(u64, HistoryDirection, usize)>,
    pub(crate) drop_finish_id: Option<u64>,
    pub(crate) paste_cut_id: Option<u64>,
    pub(crate) task_id: u64,
    pub(crate) task_sender: Sender<fs::TaskResult>,
    pub(crate) task_receiver: Receiver<fs::TaskResult>,
    pub(crate) task_progress_sender: Sender<fs::TaskProgress>,
    pub(crate) task_progress_receiver: Receiver<fs::TaskProgress>,
    pub(crate) task_progress: Option<fs::TaskProgress>,
    pub(crate) confirm_sender: Sender<crate::confirm::ConfirmResult>,
    pub(crate) confirm_receiver: Receiver<crate::confirm::ConfirmResult>,
    pub(crate) pending_confirm: Option<crate::confirm::PendingConfirm>,
    pub(crate) prop_id: u64,
    pub(crate) prop_sender: Sender<fs::PropertyResult>,
    pub(crate) prop_receiver: Receiver<fs::PropertyResult>,
    pub(crate) search: SearchState,
    pub(crate) search_highlight: Vec<usize>,
    pub(crate) search_sender: Sender<rfiles::rsearch::JobResult>,
    pub(crate) search_receiver: Receiver<rfiles::rsearch::JobResult>,
    pub(crate) search_job_id: u64,
    pub(crate) search_cancel: Option<Arc<AtomicBool>>,
    pub(crate) update_status: crate::update::UpdateStatus,
    pub(crate) update_sender: Sender<crate::update::UpdateEvent>,
    pub(crate) update_receiver: Receiver<crate::update::UpdateEvent>,
    pub(crate) thumbnails: crate::rthumb::ThumbnailManager,
    pub(crate) thumb_view: Vec<(usize, crate::rthumb::ThumbKey)>,
    pub(crate) default_apps: crate::default_apps::DefaultApps,
    pub(crate) picker: Option<crate::picker::Picker>,
}

pub(crate) struct TabView {
    pub(crate) path: PathBuf,
    pub(crate) current: Option<PathBuf>,
    pub(crate) current_display: String,
    pub(crate) entries: Arc<Vec<Entry>>,
    pub(crate) back: Vec<PathBuf>,
    pub(crate) forward: Vec<PathBuf>,
    pub(crate) selected: BTreeSet<usize>,
    pub(crate) anchor: Option<usize>,
    pub(crate) cursor: Option<usize>,
    pub(crate) scroll: i32,
}
impl TabView {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path, current: None, current_display: String::new(),
            entries: Arc::new(Vec::new()), back: Vec::new(), forward: Vec::new(),
            selected: BTreeSet::new(), anchor: None, cursor: None, scroll: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn touch_scroll_uses_initial_row_and_tracks_incremental_motion() {
        let rows = Rect::new(188, 74, 400, 400);
        let mut gesture = TouchGesture { start: (240.0, 150.0), last: (240.0, 150.0), serial: 1, started: Instant::now(), scrolling: false, activated: false, long_pressed: false };
        assert_eq!(gesture.advance(242.0, 154.0, rows), TouchMotion::Wait);
        assert_eq!(gesture.advance(243.0, 170.0, rows), TouchMotion::Scroll(-16));
        assert_eq!(gesture.advance(244.0, 180.0, rows), TouchMotion::Scroll(-10));
        assert!(gesture.scrolling);
        let mut drag = TouchGesture { start: (240.0, 150.0), last: (240.0, 150.0), serial: 1, started: Instant::now(), scrolling: false, activated: false, long_pressed: false };
        assert_eq!(drag.advance(254.0, 152.0, rows), TouchMotion::Move);
        assert!(!drag.scrolling);
    }
    #[test]
    fn long_press_requires_stationary_unhandled_contact() {
        let mut touch = TouchGesture {
            start: (1.0, 1.0),
            last: (1.0, 1.0),
            serial: 1,
            started: Instant::now() - std::time::Duration::from_millis(700),
            scrolling: false,
            activated: false,
            long_pressed: false,
        };
        assert!(touch.should_long_press());
        touch.scrolling = true;
        assert!(!touch.should_long_press());
        touch.scrolling = false;
        touch.activated = true;
        assert!(!touch.should_long_press());
        touch.activated = false;
        touch.long_pressed = true;
        assert!(!touch.should_long_press());
        touch.long_pressed = false;
        touch.started = Instant::now();
        assert!(!touch.should_long_press());
    }
    #[test]
    fn layout_regions_partition_the_window_without_overlap() {
        let l = Layout::new(900, 600, 0);
        let regions = l.regions();
        assert_eq!(regions.len(), 4);
        let total: u32 = regions.iter().map(|r| r.w * r.h).sum();
        assert_eq!(total, 900 * 600);
        for (i, a) in regions.iter().enumerate() {
            for b in &regions[..i] {
                let overlap = a.intersect(*b);
                assert_eq!(overlap.w * overlap.h, 0);
            }
        }
        assert_eq!(l.row_at(260.0, l.rows.y as f64 + 1.0, 0, 10), Some(0));
        assert_eq!(l.row_at(260.0, l.rows.y as f64 + 1.0, 28, 10), Some(1));
        assert_eq!(l.row_at(260.0, 10.0, 0, 10), None);
        // Whole row width and fractional scroll offset stay aligned.
        assert_eq!(
            l.row_at(l.list.x as f64 + 1.0, l.rows.y as f64 + 1.0, 0, 10),
            Some(0)
        );
        assert_eq!(
            l.row_at(
                l.list.x as f64 + l.list.w as f64 - 1.0,
                l.rows.y as f64 + ROW_H as f64 - 1.0,
                0,
                10
            ),
            Some(0)
        );
        assert_eq!(
            l.row_at(l.list.x as f64 + 20.0, l.rows.y as f64 + 1.0, 10, 10),
            Some(0)
        );
        assert_eq!(
            l.row_at(
                l.list.x as f64 + 20.0,
                l.rows.y as f64 + ROW_H as f64 - 9.0,
                10,
                10
            ),
            Some(1)
        );
    }
    #[test]
    fn tabs_fit_and_keep_active_visible_at_window_edges() {
        for width in [1, 64, 320, 760] {
            let layout = Layout::new(width, 500, 0);
            for active in 0..MAX_TABS {
                let rect = layout.tab_rect(active, active, MAX_TABS);
                assert!(rect.w > 0 || width < 53);
                assert!(rect.x + rect.w as i32 <= width as i32);
                let add = layout.tab_add_rect(active, MAX_TABS);
                assert!(add.x >= 0 && add.x < width as i32);
                assert!(add.y < layout.back_rect().y);
            }
        }
    }
    #[test]
    fn new_tab_has_independent_navigation_and_empty_listing() {
        let first = TabView::new(PathBuf::from("/a"));
        let mut second = TabView::new(PathBuf::from("/b"));
        second.back.push(PathBuf::from("/before"));
        assert_eq!(first.path, PathBuf::from("/a"));
        assert!(first.back.is_empty() && first.entries.is_empty());
        assert_eq!(second.back, [PathBuf::from("/before")]);
    }
    #[test]
    fn context_menu_geometry_stays_inside_window_and_hit_tests() {
        let layout = Layout::new(760, 500, 0);
        let menu = Menu {
            x: 750,
            y: 490,
            target: MenuTarget::Entries,
            paths: Vec::new(),
            dir: PathBuf::from("/"),
            items: menu_entries_files(false),
            submenu: vec![
                MenuEntry {
                    id: MenuItemId::OpenDefault,
                    label: "Default Application".into(),
                    enabled: true,
                    submenu: false,
                    separator: false,
                    checked: None,
                },
                MenuEntry {
                    id: MenuItemId::RunProgram,
                    label: "Run as Program".into(),
                    enabled: false,
                    submenu: false,
                    separator: false,
                    checked: None,
                },
            ],
            submenu_open: true,
            hover: None,
            submenu_hover: None,
        };
        let (main, sub) = menu_rects(&menu, &layout);
        assert!(main.intersect(Rect::new(0, 0, 760, 500)) == main);
        let sub = sub.unwrap();
        assert!(sub.intersect(Rect::new(0, 0, 760, 500)) == sub);
        assert_eq!(main.x + main.w as i32, 760);
        assert!(menu_hit(
            &menu.items,
            main,
            main.x as f64 + 10.0,
            main.y as f64 + 10.0
        )
        .is_some());
        let entries = menu_entries_background(true);
        let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "New Folder",
                "New Window",
                "New Tab",
                "View",
                "Sort by",
                "Open With",
                "Paste",
                "Select All",
                "Properties"
            ]
        );
        let entries = menu_entries_place();
        let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Open",
                "Open in New Tab",
                "Open in New Window",
                "Open With",
                "Properties"
            ]
        );
        let files: Vec<_> = menu_entries_files(false).iter().map(|e| e.label.clone()).collect();
        assert!(files.iter().any(|label| label == "Move to Trash"));
        assert!(!files.iter().any(|label| label == "Delete Permanently"));
        let trash: Vec<_> = menu_entries_files(true).iter().map(|e| e.label.clone()).collect();
        assert!(trash.iter().any(|label| label == "Restore"));
        assert!(trash.iter().any(|label| label == "Delete Permanently"));
        assert!(!trash.iter().any(|label| label == "Move to Trash"));
    }
    #[test]
    fn settings_footer_and_places_do_not_overlap() {
        let layout = Layout::new(760, 500, 0);
        let settings = layout.settings_rect();
        assert!(layout.sidebar.intersect(settings) == settings);
        for index in 0..20 {
            let place = layout.side_item_rect(index);
            if layout.place_visible(index) {
                assert!(place.y >= layout.sidebar.y);
                assert!(place.y + place.h as i32 <= settings.y);
            }
        }
    }
    #[test]
    fn sidebar_scroll_reveals_every_place_without_touching_settings() {
        let mut layout = Layout::new(760, 500, 0);
        let settings = layout.settings_rect();
        let count = 20;
        let rows = layout.sidebar_visible_rows();
        assert!(rows > 0 && rows < count as i32);
        assert_eq!(layout.sidebar_max_scroll(count), (count as i32 - rows) * 32);
        layout.sidebar_scroll = layout.sidebar_max_scroll(count);
        assert!(!layout.place_visible(0));
        assert!(layout.place_visible(count - 1));
        let last = layout.side_item_rect(count - 1);
        assert!(last.y >= layout.sidebar.y);
        assert!(last.y + last.h as i32 <= settings.y);
        let first = layout.side_item_rect(0);
        let disclosure = layout.side_disclosure_rect(0);
        assert_eq!(disclosure.x, first.x);
        assert!(disclosure.w <= 24);
        assert_eq!(disclosure.h, first.h);
    }
    #[test]
        fn drop_targets_resolve_sidebar_folders_and_reject_files_and_background() {
        let layout = Layout::new(900, 600, 0);
        let places = vec![
            Place {
                label: "Home".into(),
                path: PathBuf::from("/home"),
                kind: crate::fs::PlaceKind::Home,
            },
            Place {
                label: "Documents".into(),
                path: PathBuf::from("/home/Documents"),
                kind: crate::fs::PlaceKind::Documents,
            },
        ];
        let entry = |name: &str, is_dir: bool, broken: bool| Entry {
            name: OsString::from(name),
            lossy_display: None,
            is_dir,
            is_symlink: broken,
            broken,
            executable: false,
            size: is_dir.then_some(None).flatten().or(Some(1)),
            modified: None,
            dev: 1,
            ino: 1,
            modified_nsec: 0,
        };
        let entries = vec![
            entry("Folder", true, false),
            entry("file.txt", false, false),
            entry("broken-link", true, true),
        ];
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, layout.side_item_rect(0).y as f64 + 8.0),
            Some(DropTarget::Place(0))
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, layout.side_item_rect(1).y as f64 + 8.0),
            Some(DropTarget::Place(1))
        );
        let row_y = layout.rows.y as f64 + ROW_H as f64 * 0.5;
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 300.0, row_y),
            Some(DropTarget::Row(0))
        );
        assert_eq!(
            drop_target_at(
                &layout,
                &places,
                &entries,
                0,
                300.0,
                row_y + ROW_H as f64
            ),
            None
        );
        assert_eq!(
            drop_target_at(
                &layout,
                &places,
                &entries,
                0,
                300.0,
                row_y + ROW_H as f64 * 2.0
            ),
            None
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 300.0, 300.0),
            None
        );
        assert_eq!(
            drop_target_at(&layout, &places, &entries, 0, 20.0, 300.0),
            None
        );
    }
    #[test]
    fn ghost_rect_follows_cursor_and_clamps_inside_window() {
        let layout = Layout::new(760, 500, 0);
        let ghost = ghost_rect_at(&layout, 300.0, 200.0);
        assert_eq!(ghost, Rect::new(314, 210, GHOST_W, GHOST_H));
        let right = ghost_rect_at(&layout, 759.0, 499.0);
        assert_eq!(right.x + right.w as i32, 760);
        assert_eq!(right.y + right.h as i32, 500);
        let tiny = Layout::new(1, 1, 0);
        assert_eq!(ghost_rect_at(&tiny, 50.0, 50.0), Rect::new(0, 0, 1, 1));
    }
    #[test]
    fn search_field_is_responsive_and_leaves_room_for_path() {
        let mut layout = Layout::new(760, 500, 0);
        let closed = layout.search_field_rect().w;
        layout.set_search_open(true);
        let open = layout.search_field_rect().w;
        assert!(open > closed);
        assert!(layout.path_rect().x + layout.path_rect().w as i32 + 8 <= layout.search_area().x);
        assert!(layout.search_area().x + layout.search_area().w as i32 <= layout.width as i32 - 12);
        for width in [320, 520, 1200] {
            let mut layout = Layout::new(width, 500, 0);
            layout.set_search_open(true);
            let path = layout.path_rect();
            let search = layout.search_area();
            assert!(search.x >= path.x + path.w as i32 + 8);
            assert!(search.x + search.w as i32 <= layout.width as i32 - 12);
            assert!(search.w > 0);
        }
    }

    #[test]
        fn very_small_windows_never_produce_empty_regions() {
        for (w, h) in [(1, 1), (100, 20), (200, 60), (320, 120)] {
            let layout = Layout::new(w, h, 0);
            let regions = layout.regions();
            assert!(!regions.is_empty());
            assert!(regions.iter().all(|r| r.w > 0 && r.h > 0));
            assert!(regions
                .iter()
                .all(|r| r.intersect(Rect::new(0, 0, w, h)) == *r));
        }
    }

    #[test]
    fn breadcrumbs_use_this_pc_disks_and_known_folder_shortcuts() {
        let places = vec![
            Place {
                label: "Home".into(),
                path: PathBuf::from("/root"),
                kind: crate::fs::PlaceKind::Home,
            },
            Place {
                label: "Desktop".into(),
                path: PathBuf::from("/root/Desktop"),
                kind: crate::fs::PlaceKind::Desktop,
            },
            Place {
                label: "sda35".into(),
                path: PathBuf::from("/"),
                kind: crate::fs::PlaceKind::Partition,
            },
            Place {
                label: "sda4".into(),
                path: PathBuf::from("/home"),
                kind: crate::fs::PlaceKind::Partition,
            },
        ];
        let labels = |path: &str| {
            breadcrumb_trail(std::path::Path::new(path), &places)
                .into_iter()
                .map(|(label, _)| label)
                .collect::<Vec<_>>()
        };
        assert_eq!(labels("/"), ["sda35"]);
        assert_eq!(labels("/etc"), ["sda35", "etc"]);
        assert_eq!(labels("/root/Desktop"), ["Desktop"]);
        assert_eq!(labels("/root/Desktop/docs"), ["Desktop", "docs"]);
        assert_eq!(labels("/home/lucas"), ["sda4", "lucas"]);
    }

    #[test]
    fn list_columns_preferences_roundtrip() {
        let all = ListColumns::default();
        assert_eq!(ListColumns::parse(&all.encode()), all);
        assert_eq!(
            ListColumns::parse("name,size\n"),
            ListColumns {
                size: true,
                kind: false,
                modified: false
            }
        );
        let only_type = ListColumns {
            size: false,
            kind: true,
            modified: false,
        };
        assert_eq!(ListColumns::parse(&only_type.encode()), only_type);
    }

    #[test]
    fn list_columns_layout_and_header_hit_testing() {
        let mut layout = Layout::new(900, 600, 0);
        let right = layout.list.x + layout.list.w as i32;
        assert_eq!(layout.modified_x(), right - MOD_W);
        assert_eq!(layout.type_x(), layout.modified_x() - TYPE_W);
        assert_eq!(layout.size_x(), layout.type_x() - SIZE_W);
        assert!(layout.name_w() > 0);
        assert_eq!(
            layout.header_sort_key(layout.list.x as f64 + 4.0),
            Some(SortKey::Name)
        );
        assert_eq!(
            layout.header_sort_key(layout.size_x() as f64 + 4.0),
            Some(SortKey::Size)
        );
        assert_eq!(
            layout.header_sort_key(layout.type_x() as f64 + 4.0),
            Some(SortKey::Type)
        );
        assert_eq!(
            layout.header_sort_key(layout.modified_x() as f64 + 4.0),
            Some(SortKey::Modified)
        );
        let before = layout.name_w();
        layout.columns.size = false;
        layout.columns.kind = false;
        layout.columns.modified = false;
        assert_eq!(layout.name_w(), layout.list.w as i32 - 38 - 8);
        assert!(layout.name_w() > before);
        assert_eq!(layout.header_sort_key(layout.list.x as f64 + 4.0), Some(SortKey::Name));
        assert_eq!(layout.header_sort_key(layout.list.x as f64 + 1.0), Some(SortKey::Name));
    }

    #[test]
    fn header_menu_exposes_view_and_sort_submenus() {
        let header = menu_entries_header();
        let labels: Vec<&str> = header.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(labels, ["View", "Sort by"]);
        assert!(header.iter().all(|entry| entry.submenu));

        let columns = menu_entries_columns(ListColumns {
            size: false,
            kind: true,
            modified: false,
        });
        let labels: Vec<&str> = columns.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(labels, ["Size", "Type", "Modified"]);
        let checks: Vec<Option<bool>> = columns.iter().map(|entry| entry.checked).collect();
        assert_eq!(checks, [Some(false), Some(true), Some(false)]);

        let sort = menu_entries_sort(SortKey::Type);
        let labels: Vec<&str> = sort.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(labels, ["Name", "Size", "Type", "Modified"]);
        let checks: Vec<Option<bool>> = sort.iter().map(|entry| entry.checked).collect();
        assert_eq!(checks, [Some(false), Some(false), Some(true), Some(false)]);
    }
}
