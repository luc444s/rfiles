use super::*;

impl Files {
    pub(super) fn toggle_this_pc_folders(&mut self, app: &mut App) {
        self.this_pc_folders_expanded = !self.this_pc_folders_expanded;
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.last_click = None;
        self.refresh_drives(app);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    pub(super) fn toggle_this_pc_drives(&mut self, app: &mut App) {
        self.this_pc_drives_expanded = !self.this_pc_drives_expanded;
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.last_click = None;
        self.refresh_drives(app);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    pub(super) fn handle_this_pc_section_click(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        if !self.this_pc_view() {
            return false;
        }
        if self.recursive_search_active() {
            return true;
        }
        let viewport = view::viewport(&self.layout, ViewMode::ThisPc);
        if !viewport.contains(x, y) {
            return false;
        }
        let folders_rect = Rect::new(
            viewport.x,
            viewport.y - self.scroll,
            viewport.w,
            crate::view::THIS_PC_SECTION_H as u32,
        );
        if folders_rect.contains(x, y) {
            if !self.home_children.is_empty() {
                self.toggle_this_pc_folders(app);
            }
            return true;
        }
        let visible_folders = self.layout.this_pc_folders.min(self.entries.len());
        let cols = view::this_pc_columns(viewport, self.grid_zoom);
        let folder_rows = if visible_folders == 0 {
            0
        } else {
            (visible_folders + cols - 1) / cols
        };
        let drives_header_top = crate::view::THIS_PC_SECTION_H
            + folder_rows as i32 * view::this_pc_folder_height(self.grid_zoom);
        let drives_rect = Rect::new(
            viewport.x,
            viewport.y + drives_header_top - self.scroll,
            viewport.w,
            crate::view::THIS_PC_SECTION_H as u32,
        );
        if drives_rect.contains(x, y) {
            if !self.drives.is_empty() {
                self.toggle_this_pc_drives(app);
            }
            return true;
        }
        false
    }
    pub(crate) fn restore_this_pc(&mut self, app: &mut App) {
        self.current = Some(this_pc_path());
        self.current_display = "This PC".into();
        self.tabs[self.active_tab].path = this_pc_path();
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.scroll = 0;
        self.loading = false;
        self.editing = false;
        self.inline_edit = None;
        self.last_click = None;
        self.refresh_drives(app);
        self.remember_location();
        app.request_layout();
    }
    pub(crate) fn show_this_pc(&mut self, app: &mut App, action: Action) {
        if self.search.open {
            self.close_search(app);
        }
        self.pending_id = self.pending_id.wrapping_add(1).max(1);
        self.loading = false;
        self.close_popups(app);
        let target = this_pc_path();
        let old = self.current.take();
        match action {
            Action::Normal => {
                if let Some(old) = old {
                    if old != target {
                        self.back.push(old);
                        self.forward.clear();
                    }
                }
            }
            Action::Back => {
                if self.back.last().is_some_and(|path| path == &target) {
                    self.back.pop();
                }
                if let Some(old) = old.filter(|path| path != &target) {
                    self.forward.push(old);
                }
            }
            Action::Forward => {
                if self.forward.last().is_some_and(|path| path == &target) {
                    self.forward.pop();
                }
                if let Some(old) = old.filter(|path| path != &target) {
                    self.back.push(old);
                }
            }
            Action::Reload => {}
        }
        self.editing = false;
        self.inline_edit = None;
        self.restore_this_pc(app);
        self.invalidate_thumbnails(true);
    }
}
