//! In-window tabs; filesystem operations and Undo/Redo remain window-global.
use crate::state::*;
use rgui_core::Rect;
use crate::gui::App;
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

impl Files {
    pub(crate) fn update_move_zone(&self, app: &mut App) {
        let add = self.layout.tab_add_rect(self.active_tab, self.tabs.len());
        let left = add.x + add.w as i32 + 4;
        let right = self.titlebar.controls_left(&self.layout);
        let zone = (right > left).then(|| {
            Rect::new(
                left,
                self.layout.top.y + 2,
                (right - left) as u32,
                (TABS_H - 4).max(0) as u32,
            )
        });
        if self.window_bar.is_native() {
            app.set_borderless_move_zone(None);
        } else {
            app.set_borderless_move_zone(zone);
        }
    }

    fn store_active_tab(&mut self) {
        let slot = &mut self.tabs[self.active_tab];
        slot.current = self.current.take();
        slot.current_display = std::mem::take(&mut self.current_display);
        slot.entries = std::mem::replace(&mut self.entries, Arc::new(Vec::new()));
        slot.back = std::mem::take(&mut self.back);
        slot.forward = std::mem::take(&mut self.forward);
        slot.selected = std::mem::take(&mut self.selected);
        slot.anchor = self.anchor.take();
        slot.cursor = self.cursor.take();
        slot.scroll = std::mem::replace(&mut self.scroll, 0);
    }

    fn restore_tab(&mut self, index: usize) {
        self.active_tab = index;
        let slot = &mut self.tabs[index];
        self.current = slot.current.take();
        self.current_display = std::mem::take(&mut slot.current_display);
        self.entries = std::mem::replace(&mut slot.entries, Arc::new(Vec::new()));
        self.back = std::mem::take(&mut slot.back);
        self.forward = std::mem::take(&mut slot.forward);
        self.selected = std::mem::take(&mut slot.selected);
        self.anchor = slot.anchor.take();
        self.cursor = slot.cursor.take();
        self.scroll = std::mem::replace(&mut slot.scroll, 0);
        self.clamp_scroll();
    }

    fn prepare_tab_change(&mut self, app: &mut App) {
        if self.sidebar_focus.take().is_some() {
            app.request_repaint(self.layout.sidebar);
        }
        self.vim.cancel();
        self.vim.command = None;
        self.vim.mode = crate::vim::Mode::Normal;
        self.close_search(app);
        self.close_popups(app);
        self.editing = false;
        self.drag = None;
        self.clear_ghost(app);
        self.last_click = None;
        self.pending_id = self.pending_id.wrapping_add(1).max(1);
        self.loading = false;
        self.set_error(None);
        self.set_notice(None);
    }

    pub(crate) fn switch_tab(&mut self, app: &mut App, index: usize) {
        if index >= self.tabs.len() || index == self.active_tab { return; }
        self.prepare_tab_change(app);
        self.store_active_tab();
        self.restore_tab(index);
        if self.current.is_none() {
            let path = self.tabs[index].path.clone();
            if is_this_pc_path(&path) {
                self.restore_this_pc(app);
            } else {
                self.request_load(app, path, Action::Reload);
            }
        } else if self.this_pc_view() {
            self.refresh_drives(app);
        }
        self.update_move_zone(app);
        self.invalidate_thumbnails(false);
        self.sync_thumbnails(app);
        app.request_layout();
    }

    pub(crate) fn add_tab(&mut self, app: &mut App) {
        let path = self.current.clone().unwrap_or_else(|| self.tabs[self.active_tab].path.clone());
        self.add_tab_at(app, path);
    }

    pub(crate) fn add_tab_at(&mut self, app: &mut App, path: PathBuf) {
        if self.tabs.len() >= MAX_TABS {
            self.status_notice(app, "Maximum of 12 tabs");
            return;
        }
        let index = self.tabs.len();
        self.tabs.push(TabView::new(path));
        self.switch_tab(app, index);
    }

    pub(crate) fn close_tab(&mut self, app: &mut App, index: usize) {
        if index >= self.tabs.len() { return; }
        if self.tabs.len() == 1 {
            app.close();
            return;
        }
        if index != self.active_tab {
            self.tabs.remove(index);
            if index < self.active_tab { self.active_tab -= 1; }
            self.update_move_zone(app);
            app.request_repaint(self.layout.top);
            return;
        }
        self.prepare_tab_change(app);
        self.tabs.remove(index);
        // Discard the removed tab's active view, without allocating another
        // listing or retaining its navigation history.
        self.current = None;
        self.current_display.clear();
        self.entries = Arc::new(Vec::new());
        self.back.clear();
        self.forward.clear();
        self.selected = BTreeSet::new();
        self.anchor = None;
        self.cursor = None;
        self.scroll = 0;
        let next = index.min(self.tabs.len() - 1);
        self.restore_tab(next);
        if self.current.is_none() {
            let path = self.tabs[next].path.clone();
            if is_this_pc_path(&path) {
                self.restore_this_pc(app);
            } else {
                self.request_load(app, path, Action::Reload);
            }
        } else if self.this_pc_view() {
            self.refresh_drives(app);
        }
        self.update_move_zone(app);
        self.invalidate_thumbnails(false);
        self.sync_thumbnails(app);
        app.request_layout();
    }

    pub(crate) fn handle_tab_click(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        if y < self.layout.top.y as f64 || y >= (self.layout.top.y + TABS_H) as f64 {
            return false;
        }
        if self.layout.tab_add_rect(self.active_tab, self.tabs.len()).contains(x, y) {
            self.add_tab(app);
            return true;
        }
        let start = self.layout.tab_start(self.active_tab, self.tabs.len());
        let end = (start + self.layout.tab_capacity()).min(self.tabs.len());
        for index in start..end {
            let rect = self.layout.tab_rect(index, self.active_tab, self.tabs.len());
            if rect.contains(x, y) {
                if x >= (rect.x + rect.w as i32 - 26) as f64 {
                    self.close_tab(app, index);
                } else {
                    self.switch_tab(app, index);
                }
                return true;
            }
        }
        true
    }

    pub(crate) fn cycle_tab(&mut self, app: &mut App, backwards: bool) {
        let len = self.tabs.len();
        if len <= 1 { return; }
        let next = if backwards { (self.active_tab + len - 1) % len }
            else { (self.active_tab + 1) % len };
        self.switch_tab(app, next);
    }

    pub(crate) fn tab_title(&self, index: usize) -> String {
        let path: &PathBuf = if index == self.active_tab {
            self.current.as_ref().unwrap_or(&self.tabs[index].path)
        } else {
            self.tabs[index].current.as_ref().unwrap_or(&self.tabs[index].path)
        };
        if is_this_pc_path(path) {
            return "This PC".into();
        }
        path.file_name()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}
