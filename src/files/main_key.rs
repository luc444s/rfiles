use super::*;

impl Files {
    pub(crate) fn handle_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        if self.preview.is_some() && self.handle_preview_key(app, code) {
            return;
        }
        if self.vim.command.is_some() {
            self.handle_vim_command_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.settings.is_some() {
            self.handle_settings_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.dialog.is_some() {
            self.handle_dialog_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.menu.is_some() {
            self.handle_menu_key(app, code);
            return;
        }
        if self.search.open && self.search.universal {
            self.handle_universal_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.picker.as_ref().is_some_and(|picker| picker.save && picker.name_focused)
            && self.handle_picker_name_key(app, code, ctrl, shift, alt)
        {
            return;
        }
        if self.inline_edit.is_some() {
            self.handle_inline_edit_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.picker.is_some() && !ctrl && !alt && code == 1 {
            self.picker_cancel(app);
            return;
        }
        if self.picker.is_some() {
            let blocked = (ctrl && !alt && matches!(code, 20 | 17 | 49 | 46 | 45 | 47 | 44 | 21))
                || (!ctrl && !alt && matches!(code, 60 | 111 | 139))
                || (shift && !ctrl && code == 68);
            if blocked {
                return;
            }
        }
        if ctrl && !alt {
            match code {
                20 => { self.add_tab(app); return; } // Ctrl+T
                17 => { self.close_tab(app, self.active_tab); return; } // Ctrl+W
                15 => { self.cycle_tab(app, shift); return; } // Ctrl+Tab
                _ => {}
            }
        }
        if ctrl && !alt && code == 33 {
            self.open_search(app); // Ctrl+F
            return;
        }
        if ctrl && !shift && !alt && code == 25 {
            self.open_universal_search(app); // Ctrl+P
            return;
        }
        if self.search.open && !self.editing {
            self.handle_search_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.editing {
            self.handle_edit_key(app, code, ctrl, shift, alt);
            return;
        }
        if ctrl && !shift && !alt && code == 49 && self.picker.is_none() {
            self.focus_sidebar(app);
            return;
        }
        if self.sidebar_focus.is_some() && self.handle_sidebar_key(app, code, ctrl, shift, alt) {
            return;
        }
        if self.vim.enabled && self.picker.is_none() {
            if ctrl && !shift && !alt && (code == 22 || code == 32) {
                self.vim.cancel();
                let mode = self.active_view_mode();
                let step = view::half_page_step(&self.layout, mode, self.grid_zoom);
                let len = self.view_len();
                if len > 0 {
                    let last = len.saturating_sub(1) as i32;
                    let current = self.cursor.unwrap_or(0) as i32;
                    let next = if code == 22 {
                        current.saturating_sub(step)
                    } else {
                        current.saturating_add(step)
                    }
                    .clamp(0, last);
                    let extend = self.vim.mode != crate::vim::Mode::Normal;
                    self.move_cursor(next, extend, app);
                }
                app.request_repaint(self.layout.status);
                return;
            }
            // Classic shortcuts remain available in the hybrid profile.
            let classic = crate::vim::conventional_key(code, ctrl, alt);
            if classic || ctrl || alt {
                if code == 1 && !ctrl && !alt {
                    self.vim.mode = crate::vim::Mode::Normal;
                    app.request_repaint(self.layout.status);
                }
                self.vim.cancel();
            } else {
                let action = self.vim.feed(code, ctrl, shift, alt);
                if let Some(action) = action {
                    self.handle_vim_action(app, action);
                    app.request_repaint(self.layout.status);
                    return;
                }
                // Unknown plain keys and incomplete sequences do not trigger
                // conventional navigation while Vim is active.
                app.request_repaint(self.layout.status);
                return;
            }
        }
        if ctrl && code == 38 {
            self.begin_edit(app); // Ctrl+L
            return;
        }
        if ctrl && code == 35 {
            let show = !self.show_hidden; // Ctrl+H
            self.apply_show_hidden(app, show);
            return;
        }
        if ctrl && code == 30 {
            if self.picker.as_ref().is_some_and(|picker| !picker.multiple) {
                return;
            }
            self.selected.clear(); // Ctrl+A
            for i in 0..self.view_len() {
                self.selected.insert(i);
            }
            self.cursor = (self.view_len() > 0).then_some(0);
            self.anchor = self.cursor;
            self.selection_changed(app);
            return;
        }
        if ctrl && !shift && code == 46 {
            self.clipboard_from_selection(app, ClipMode::Copy); // Ctrl+C
            return;
        }
        if ctrl && !shift && code == 45 {
            self.clipboard_from_selection(app, ClipMode::Cut); // Ctrl+X
            return;
        }
        if ctrl && !shift && code == 47 {
            self.paste_clipboard(app); // Ctrl+V
            return;
        }
        if ctrl && shift && code == 49 {
            self.new_folder_dialog(app); // Ctrl+Shift+N
            return;
        }
        if ctrl && code == 44 && !alt {
            self.apply_history(
                app,
                if shift {
                    HistoryDirection::Redo
                } else {
                    HistoryDirection::Undo
                },
            ); // Ctrl+Z / Ctrl+Shift+Z
            return;
        }
        if ctrl && !shift && code == 21 && !alt {
            self.apply_history(app, HistoryDirection::Redo); // Ctrl+Y
            return;
        }
        if code == 60 && !ctrl && !alt {
            self.rename_selection(app); // F2
            return;
        }
        if code == 111 && !ctrl && !alt {
            if shift {
                self.permanent_delete_selection(app); // Shift+Delete
            } else {
                self.trash_selection(app); // Delete
            }
            return;
        }
        if (code == 14 && !ctrl && !alt) || (alt && code == 103) {
            self.go_up(app); // Backspace / Alt+Up
            return;
        }
        if alt && code == 105 {
            self.go_back(app); // Alt+Left
            return;
        }
        if alt && code == 106 {
            self.go_forward(app); // Alt+Right
            return;
        }
        if (code == 68 && shift) || code == 139 {
            let mode = self.active_view_mode();
            let viewport = view::viewport(&self.layout, mode);
            let x = viewport.x as f64 + 24.0;
            let y = if let Some(index) = self.cursor {
                let rect = view::item_rect(&self.layout, mode, index, self.scroll, self.grid_zoom);
                rect.y as f64 + (rect.h as f64 * 0.5)
            } else {
                viewport.y as f64 + 120.0
            };
            self.open_context_menu(app, x, y);
            return;
        }
        if ctrl || alt {
            return;
        }
        let mode = self.active_view_mode();
        let page = view::page_step(&self.layout, mode, self.grid_zoom);
        let current = self.cursor.unwrap_or(0) as i32;
        let last = self.view_len().saturating_sub(1) as i32;
        // Classic movement must still extend an active Vim visual range.
        let extend = shift
            || (self.vim.enabled && self.vim.mode != crate::vim::Mode::Normal);
        match code {
            1 => {
                if !self.selected.is_empty() {
                    self.selected.clear();
                    self.anchor = None;
                    self.cursor = None;
                    self.selection_changed(app);
                }
            }
            28 | 96 => {
                if let Some(index) = self.cursor.or_else(|| self.selected.iter().next().copied()) {
                    self.open_entry(app, index);
                }
            }
            63 => self.refresh_path(app), // F5
            103 | 108 | 105 | 106 if matches!(mode, ViewMode::Grid | ViewMode::ThisPc) => {
                if let Some(next) = view::grid_move(
                    &self.layout,
                    mode,
                    self.cursor.unwrap_or(0),
                    code,
                    self.view_len(),
                    self.grid_zoom,
                ) {
                    self.move_cursor(next as i32, extend, app);
                }
            }
            103 => self.move_cursor(current.saturating_sub(1), extend, app),
            108 => self.move_cursor(current.saturating_add(1), extend, app),
            105 => self.move_cursor(current.saturating_sub(1), extend, app),
            106 => self.move_cursor(current.saturating_add(1), extend, app),
            104 => self.move_cursor(current.saturating_sub(page), extend, app),
            109 => self.move_cursor(current.saturating_add(page), extend, app),
            102 => self.move_cursor(0, extend, app),
            107 => self.move_cursor(last, extend, app),
            57 => {
                if let Some(index) = self.cursor {
                    self.toggle(index);
                    self.selection_changed(app);
                }
            }
            _ => {}
        }
    }
}
