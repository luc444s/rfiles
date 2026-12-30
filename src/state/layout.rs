use super::*;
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
}
