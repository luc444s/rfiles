use super::*;

impl Files {
    pub(crate) fn handle_click(
        &mut self,
        app: &mut App,
        serial: u32,
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
    ) {
        self.drag = None;
        self.clear_ghost(app);
        self.cancel_marquee(app);
        if self.sidebar_focus.take().is_some() {
            app.request_repaint(self.layout.sidebar);
        }
        if self.preview.is_some() {
            self.close_quick_preview(app);
            return;
        }
        if self.settings.is_some() {
            self.handle_settings_click(app, x, y, shift);
            return;
        }
        if self.dialog.is_some() {
            self.handle_dialog_click(app, x, y);
            return;
        }
        if self.menu.is_some() {
            self.handle_menu_click(app, x, y);
            return;
        }
        if self.search.open && self.search.universal {
            self.handle_universal_click(app, x, y);
            return;
        }
        if self.handle_picker_click(app, x, y) {
            return;
        }
        if self.inline_edit.is_some() {
            let inside = self
                .inline_edit_rect()
                .is_some_and(|rect| rect.contains(x, y));
            if inside {
                self.begin_inline_selection(app, x, shift);
                return;
            }
            if !self.submit_inline_edit(app) {
                return;
            }
        }
        if self.begin_scrollbar_drag(app, x, y) {
            return;
        }
        let single_picker = self.picker.as_ref().is_some_and(|picker| !picker.multiple);
        let (ctrl, shift) = if single_picker { (false, false) } else { (ctrl, shift) };
        if self.editing && !self.layout.path_rect().contains(x, y) {
            self.editing = false;
            app.request_repaint(self.layout.top);
        }
        if !self.window_bar.is_native() {
            use crate::titlebar::TitlebarAction;
            for action in self.titlebar.controls.clone() {
                let rect = self.titlebar.control_rect(&self.layout, action);
                if !rect.contains(x, y) {
                    continue;
                }
                match action {
                    TitlebarAction::Minimize => app.minimize(),
                    TitlebarAction::Maximize => app.toggle_maximize(),
                    TitlebarAction::Close => {
                        if self.picker.is_some() {
                            self.picker_cancel(app);
                        } else {
                            app.close();
                        }
                    }
                }
                return;
            }
        }
        if self.handle_tab_click(app, x, y) {
            return;
        }
        if self.handle_search_click(app, x, y) {
            return;
        }
        if self.layout.settings_rect().contains(x, y) {
            self.open_settings(app);
            return;
        }
        if self.layout.path_rect().contains(x, y) {
            if self.editing {
                return;
            }
            if self.this_pc_view() {
                return;
            }
            let target = self
                .path_hits
                .iter()
                .find(|(rect, _)| rect.contains(x, y))
                .map(|(_, path)| path.clone());
            match target {
                Some(path) if self.current.as_ref() != Some(&path) => {
                    self.navigate(app, path, Action::Normal);
                }
                _ => self.begin_edit(app),
            }
            return;
        }
        if self.layout.back_rect().contains(x, y) {
            self.go_back(app);
            return;
        }
        if self.layout.forward_rect().contains(x, y) {
            self.go_forward(app);
            return;
        }
        if self.layout.up_rect().contains(x, y) {
            self.go_up(app);
            return;
        }
        if self.layout.refresh_rect().contains(x, y) {
            self.refresh_path(app);
            return;
        }
        if self.handle_this_pc_section_click(app, x, y) {
            return;
        }
        if let Some(row) = self.item_at(x, y) {
            if self.try_open_space_click_preview(app, row) {
                return;
            }
            let now = Instant::now();
            let double = !ctrl
                && !shift
                && self.last_click.is_some_and(|(then, last, lx, ly)| {
                    last == row
                        && now.duration_since(then) < Duration::from_millis(350)
                        && (x - lx).abs() <= 6.0
                        && (y - ly).abs() <= 6.0
                });
            self.last_click = if double { None } else { Some((now, row, x, y)) };
            let mut collapse = None;
            if double {
                self.select_single(row);
                self.selection_changed(app);
                self.open_entry(app, row);
            } else if ctrl {
                self.toggle(row);
                self.selection_changed(app);
            } else if shift {
                self.select_range(row);
                self.ensure_visible(app, row);
                self.selection_changed(app);
            } else if self.selected.contains(&row) {
                collapse = Some(row);
            } else {
                self.select_single(row);
                self.selection_changed(app);
            }
            if !double {
                let paths: Vec<PathBuf> = self
                    .selected
                    .iter()
                    .filter_map(|index| self.view_path(*index))
                    .collect();
                if !self.this_pc_view() && !paths.is_empty() && self.picker.is_none() {
                    self.drag = Some(DragState {
                        paths,
                        primary_row: row,
                        serial,
                        start: (x, y),
                        active: false,
                        target: None,
                        copy: ctrl,
                        collapse,
                    });
                }
            }
            return;
        }
        if self.active_view_mode() == ViewMode::List && self.layout.header.contains(x, y) {
            if self.search.open {
                return;
            }
            if let Some(key) = self.layout.header_sort_key(x) {
                self.sort_by(app, key);
            }
            return;
        }
        if self.layout.sidebar.contains(x, y) {
            if let Some(index) = self
                .places
                .iter()
                .enumerate()
                .find(|(i, _)| self.layout.place_visible(*i) && self.layout.side_item_rect(*i).contains(x, y))
                .map(|(i, _)| i)
            {
                if self.layout.side_disclosure_rect(index).contains(x, y) {
                    match self.places[index].kind {
                        crate::fs::PlaceKind::Home if !self.home_children.is_empty() => {
                            self.toggle_home(app);
                            return;
                        }
                        crate::fs::PlaceKind::ThisPc if !self.partitions.is_empty() => {
                            self.toggle_disks(app);
                            return;
                        }
                        _ => {}
                    }
                }
                let path = if self.places[index].kind == crate::fs::PlaceKind::ThisPc {
                    this_pc_path()
                } else {
                    self.places[index].path.clone()
                };
                self.navigate(app, path, Action::Normal);
            }
            return;
        }
        if self.begin_marquee(app, x, y, ctrl, shift) {
            return;
        }
        if view::viewport(&self.layout, self.active_view_mode()).contains(x, y) && !self.selected.is_empty() {
            self.selected.clear();
            self.anchor = None;
            self.cursor = None;
            self.selection_changed(app);
        }
    }
}
