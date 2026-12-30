use super::*;

impl Files {
    pub(crate) fn clamp_scroll(&mut self) {
        let content = view::content_height(&self.layout, self.active_view_mode(), self.view_len(), self.grid_zoom);
        let viewport_h = view::viewport(&self.layout, self.active_view_mode()).h as i32;
        let max = (content - viewport_h).max(0);
        self.scroll = self.scroll.clamp(0, max);
    }
    pub(super) fn scroll_by(&mut self, delta: i32, app: &mut App) {
        let before = self.scroll;
        self.scroll = self.scroll.saturating_add(delta);
        self.clamp_scroll();
        if self.scroll != before {
            self.last_click = None;
            self.sync_thumbnails(app);
            app.request_repaint(self.layout.list);
            self.show_scrollbar(app);
        }
    }
    pub(super) fn scrollbar_geometry(&self) -> Option<view::ScrollbarGeometry> {
        view::scrollbar(
            &self.layout,
            self.active_view_mode(),
            self.view_len(),
            self.grid_zoom,
        )
    }
    pub(crate) fn begin_scrollbar_drag(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        if self.scrollbar_visible_until.is_none() {
            return false;
        }
        let Some(geo) = self.scrollbar_geometry() else {
            return false;
        };
        let hit = Rect::new(
            geo.track.x - 4,
            geo.track.y,
            geo.track.w + 8,
            geo.track.h,
        );
        if !hit.contains(x, y) {
            return false;
        }
        let thumb = geo.thumb_rect(self.scroll);
        let grab_offset = if thumb.contains(x, y) {
            y.round() as i32 - thumb.y
        } else {
            geo.thumb_h / 2
        };
        self.scrollbar_drag = Some(ScrollbarDrag { grab_offset });
        self.apply_scrollbar_drag(app, y, geo);
        true
    }
    pub(super) fn update_scrollbar_drag(&mut self, app: &mut App, y: f64) {
        let Some(drag) = self.scrollbar_drag else {
            return;
        };
        let Some(geo) = self.scrollbar_geometry() else {
            self.scrollbar_drag = None;
            return;
        };
        let thumb_y = y.round() as i32 - drag.grab_offset;
        let next = geo.scroll_for_thumb_y(thumb_y);
        if next != self.scroll {
            self.scroll = next;
            self.clamp_scroll();
            self.last_click = None;
            self.sync_thumbnails(app);
            app.request_repaint(self.layout.list);
            self.show_scrollbar(app);
        }
    }
    pub(super) fn apply_scrollbar_drag(&mut self, app: &mut App, y: f64, geo: view::ScrollbarGeometry) {
        let Some(drag) = self.scrollbar_drag else {
            return;
        };
        let thumb_y = y.round() as i32 - drag.grab_offset;
        let next = geo.scroll_for_thumb_y(thumb_y);
        if next != self.scroll {
            self.scroll = next;
            self.clamp_scroll();
            self.last_click = None;
            self.sync_thumbnails(app);
            app.request_repaint(self.layout.list);
            self.show_scrollbar(app);
        }
    }
    pub(crate) fn ensure_visible(&mut self, app: &mut App, index: usize) {
        let before = self.scroll;
        let mode = self.active_view_mode();
        let top = view::item_top(&self.layout, mode, index, self.grid_zoom);
        let bottom = top + view::item_height(&self.layout, mode, index, self.grid_zoom);
        let view_top = self.scroll;
        let viewport_h = view::viewport(&self.layout, mode).h as i32;
        let view_bottom = view_top + viewport_h;
        if top < view_top {
            self.scroll = top;
        } else if bottom > view_bottom {
            self.scroll = bottom - viewport_h;
        }
        self.clamp_scroll();
        if self.scroll != before {
            self.show_scrollbar(app);
        }
    }
    pub(crate) fn selection_changed(&self, app: &mut App) {
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    pub(crate) fn select_single(&mut self, index: usize) {
        self.selected.clear();
        self.selected.insert(index);
        self.anchor = Some(index);
        self.cursor = Some(index);
    }
    pub(crate) fn select_range(&mut self, index: usize) {
        let anchor = self.anchor.unwrap_or(index);
        self.selected.clear();
        let (low, high) = if anchor <= index {
            (anchor, index)
        } else {
            (index, anchor)
        };
        for i in low..=high {
            self.selected.insert(i);
        }
        self.cursor = Some(index);
    }
    pub(crate) fn toggle(&mut self, index: usize) {
        if !self.selected.remove(&index) {
            self.selected.insert(index);
        }
        self.anchor = Some(index);
        self.cursor = Some(index);
    }
    pub(crate) fn open_entry(&mut self, app: &mut App, index: usize) {
        let Some(path) = self.view_path(index) else {
            return;
        };
        let name = self.view_display(index).unwrap_or("?").to_owned();
        if self.view_is_dir(index) {
            self.navigate(app, path, Action::Normal);
        } else if self.picker.as_ref().is_some_and(|picker| picker.save) {
            let len = name.chars().count();
            if let Some(picker) = self.picker.as_mut() {
                picker.name_edit.text = name;
                picker.name_edit.cursor = len;
                picker.name_edit.anchor = None;
                picker.name_focused = false;
            }
            if !self.selected.contains(&index) {
                self.select_single(index);
                self.selection_changed(app);
            }
            self.picker_accept(app);
        } else if let Some(directory) = self.picker.as_ref().map(|picker| picker.directory) {
            if directory {
                self.set_error(Some(format!("{name}: select a folder")));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
                return;
            }
            if !self.selected.contains(&index) {
                self.select_single(index);
                self.selection_changed(app);
            }
            self.picker_accept(app);
        } else if self.view_broken(index) {
            self.set_error(Some(format!("{name}: broken symbolic link")));
            app.request_repaint(self.layout.status);
        } else {
            match open_with_default(&path) {
                Ok(_) => {
                    self.set_error(None);
                    self.set_notice(Some(format!("Opened {name}")));
                }
                Err(error) => {
                    self.set_error(Some(format!("Cannot open {name}: {error}")));
                    self.set_notice(None);
                }
            }
            app.request_repaint(self.layout.status);
        }
    }
    pub(super) fn columns_changed(&mut self, app: &mut App) {
        if let Err(error) = view::save_columns_preference(self.layout.columns) {
            self.set_error(Some(format!("Cannot save column settings: {error}")));
            app.request_repaint(self.layout.status);
        }
        self.last_click = None;
        self.clamp_scroll();
        app.request_repaint(self.layout.list);
        if self.trace {
            eprintln!(
                "rfiles columns size={} type={} modified={}",
                self.layout.columns.size,
                self.layout.columns.kind,
                self.layout.columns.modified
            );
        }
    }
    pub(super) fn sort_by(&mut self, app: &mut App, key: SortKey) {
        if self.sort == key {
            self.descending = !self.descending;
        } else {
            self.sort = key;
            self.descending = false;
        }
        fs::sort_entries(Arc::<Vec<crate::fs::Entry>>::make_mut(&mut self.entries), self.sort, self.descending);
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.last_click = None;
        self.clamp_scroll();
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
        if self.trace {
            eprintln!(
                "rfiles sort key={} descending={}",
                match key {
                    SortKey::Name => "name",
                    SortKey::Size => "size",
                    SortKey::Type => "type",
                    SortKey::Modified => "modified",
                },
                self.descending
            );
        }
    }
    pub(crate) fn begin_edit(&mut self, app: &mut App) {
        if self.search.open {
            self.close_search(app);
        }
        self.last_click = None;
        self.editing = true;
        self.edit_text = self.current_display.clone();
        app.request_repaint(self.layout.top);
    }
    pub(super) fn submit_edit(&mut self, app: &mut App) {
        let input = self.edit_text.trim().to_string();
        if input.is_empty() {
            self.editing = false;
            app.request_repaint(self.layout.top);
            return;
        }
        let home = crate::sys::home_dir();
        let raw = if input == "~" {
            home.clone()
        } else if let Some(rest) = input.strip_prefix("~/") {
            home.join(rest)
        } else {
            PathBuf::from(input)
        };
        let path = if raw.is_absolute() {
            raw
        } else {
            self.current
                .as_ref()
                .filter(|path| !is_this_pc_path(path))
                .unwrap_or(&home)
                .join(raw)
        };
        self.editing = false;
        self.navigate(app, path, Action::Normal);
    }
    pub(crate) fn move_cursor(&mut self, index: i32, extend: bool, app: &mut App) {
        let len = self.view_len();
        if len == 0 {
            return;
        }
        let index = index.max(0).min(len as i32 - 1) as usize;
        let extend = extend && self.picker.as_ref().is_none_or(|picker| picker.multiple);
        if extend {
            if self.anchor.is_none() {
                self.anchor = self.cursor.or(Some(index));
            }
            self.select_range(index);
        } else {
            self.select_single(index);
        }
        self.ensure_visible(app, index);
        self.sync_thumbnails(app);
        self.selection_changed(app);
    }
    pub(crate) fn item_at(&self, x: f64, y: f64) -> Option<usize> {
        view::item_at(
            &self.layout,
            self.active_view_mode(),
            x,
            y,
            self.scroll,
            self.view_len(),
            self.grid_zoom,
        )
    }

}
