use super::*;
impl Layout {
    /// Columns that fit in the current list width. User toggles remain in
    /// `self.columns`; narrow tiled windows temporarily hide columns instead
    /// of drawing overlapping headers/text.
    pub(crate) fn visible_columns(&self) -> ListColumns {
        let mut cols = self.columns;
        let min_name = 120;
        let budget = (self.list.w as i32 - 38 - 8 - min_name).max(0);
        let used = |c: ListColumns| {
            i32::from(c.size) * SIZE_W + i32::from(c.kind) * TYPE_W + i32::from(c.modified) * MOD_W
        };
        if used(cols) > budget && cols.kind {
            cols.kind = false;
        }
        if used(cols) > budget && cols.modified {
            cols.modified = false;
        }
        if used(cols) > budget && cols.size {
            cols.size = false;
        }
        cols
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
        let cols = self.visible_columns();
        let right = if cols.modified {
            self.modified_x()
        } else {
            self.list.x + self.list.w as i32
        };
        (right - TYPE_W).max(self.list.x)
    }
    pub(crate) fn size_x(&self) -> i32 {
        let cols = self.visible_columns();
        let right = if cols.kind {
            self.type_x()
        } else if cols.modified {
            self.modified_x()
        } else {
            self.list.x + self.list.w as i32
        };
        (right - SIZE_W).max(self.list.x)
    }
    pub(crate) fn columns_left_x(&self) -> i32 {
        let cols = self.visible_columns();
        if cols.size {
            self.size_x()
        } else if cols.kind {
            self.type_x()
        } else if cols.modified {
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
        let cols = self.visible_columns();
        if cols.modified && x >= self.modified_x() && x < self.modified_x() + MOD_W {
            return Some(SortKey::Modified);
        }
        if cols.kind && x >= self.type_x() && x < self.type_x() + TYPE_W {
            return Some(SortKey::Type);
        }
        if cols.size && x >= self.size_x() && x < self.size_x() + SIZE_W {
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
