use super::*;

impl Files {
    pub(super) fn handle_vim_action(&mut self, app: &mut App, action: crate::vim::Action) {
        use crate::vim::Action as V;
        match action {
            V::Move(key, count) => {
                let mode = self.active_view_mode();
                if key == 35 && mode == ViewMode::List {
                    self.go_up(app);
                    return;
                }
                if key == 38 && mode == ViewMode::List {
                    if let Some(index) = self.cursor { self.open_entry(app, index); }
                    return;
                }
                let cols = match mode {
                    ViewMode::Grid => view::grid_columns(
                        view::viewport(&self.layout, mode), self.grid_zoom,
                    ),
                    ViewMode::ThisPc => view::this_pc_columns(
                        view::viewport(&self.layout, mode), self.grid_zoom,
                    ),
                    ViewMode::List => 1,
                };
                if let Some(index) = crate::vim::destination(
                    mode, self.cursor.unwrap_or(0), self.view_len(), cols, key, count,
                ) {
                    self.move_cursor(index.min(i32::MAX as usize) as i32, self.vim.mode != crate::vim::Mode::Normal, app);
                }
            }
            V::First => self.move_cursor(0, self.vim.mode != crate::vim::Mode::Normal, app),
            V::Last(Some(n)) => self.move_cursor(
                n.saturating_sub(1).min(i32::MAX as usize) as i32,
                self.vim.mode != crate::vim::Mode::Normal,
                app,
            ),
            V::Last(None) => self.move_cursor(
                self.view_len().saturating_sub(1).min(i32::MAX as usize) as i32,
                self.vim.mode != crate::vim::Mode::Normal,
                app,
            ),
            V::Parent => self.go_up(app),
            V::Open => {
                if let Some(index) = self.cursor { self.open_entry(app, index); }
            }
            V::Copy(n) | V::Cut(n) => {
                if n > 1 && self.selected.len() <= 1 && self.view_len() > 0 {
                    let first = self.cursor.unwrap_or(0);
                    let last = first.saturating_add(n - 1).min(self.view_len() - 1);
                    self.anchor = Some(first);
                    self.select_range(last);
                    self.selection_changed(app);
                }
                self.clipboard_from_selection(app, if matches!(action, V::Copy(_)) {
                    ClipMode::Copy
                } else { ClipMode::Cut });
            }
            V::Paste => self.paste_clipboard(app),
            V::Trash => self.trash_selection(app),
            V::Rename => self.rename_selection(app),
            V::Refresh => self.refresh_path(app),
            V::ViewList => self.apply_view_mode(app, ViewMode::List),
            V::ViewGrid => self.apply_view_mode(app, ViewMode::Grid),
            V::NextTab(Some(n)) => {
                if n > 0 { self.switch_tab(app, n - 1); }
            }
            V::NextTab(None) => self.cycle_tab(app, false),
            V::PreviousTab => self.cycle_tab(app, true),
            V::Undo => self.apply_history(app, HistoryDirection::Undo),
            V::Redo => self.apply_history(app, HistoryDirection::Redo),
            V::Search => self.open_search(app),
            V::Command => {
                self.vim.mode = crate::vim::Mode::Command;
                self.vim.command = Some(String::new());
                self.vim.history_index = self.vim.history.len();
                app.request_repaint(self.layout.status);
            }
            V::Visual | V::VisualLine => {
                let target = match action {
                    V::Visual => crate::vim::Mode::Visual,
                    _ => crate::vim::Mode::VisualLine,
                };
                if self.vim.mode == target {
                    self.vim.mode = crate::vim::Mode::Normal;
                } else {
                    self.vim.mode = target;
                    self.anchor = self.cursor;
                }
                app.request_repaint(self.layout.status);
            }
            V::ToggleSelection => {
                if let Some(index) = self.cursor {
                    self.toggle(index);
                    self.selection_changed(app);
                }
            }
        }
    }
    pub(super) fn handle_vim_command_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        match code {
            1 => { self.vim.command = None; self.vim.mode = crate::vim::Mode::Normal; self.vim.cancel(); }
            28 | 96 => {
                let command = self.vim.command.take().unwrap_or_default();
                self.vim.mode = crate::vim::Mode::Normal;
                if !command.is_empty() {
                    if self.vim.history.last() != Some(&command) {
                        self.vim.history.push(command.clone());
                    }
                    self.vim.history_index = self.vim.history.len();
                    self.execute_vim_command(app, &command);
                }
            }
            14 if !ctrl && !alt => {
                if let Some(command) = &mut self.vim.command { command.pop(); }
            }
            103 | 108 if !ctrl && !alt => {
                let len = self.vim.history.len();
                let index = if code == 103 {
                    self.vim.history_index.saturating_sub(1)
                } else { self.vim.history_index.saturating_add(1).min(len) };
                self.vim.history_index = index;
                self.vim.command = Some(self.vim.history.get(index).cloned().unwrap_or_default());
            }
            _ if !ctrl && !alt => {
                if let Some(ch) = self.text_char(code, shift) {
                    if let Some(command) = &mut self.vim.command {
                        if command.len() < 4096 { command.push(ch); }
                    }
                }
            }
            _ => {}
        }
        app.request_repaint(self.layout.status);
    }
}
