use super::*;

impl Files {
    pub(crate) fn handle_search_key(
        &mut self,
        app: &mut App,
        code: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) {
        match code {
            1 => {
                self.close_search(app);
                return;
            }
            14 if !ctrl && !alt => {
                if self.search.query.pop().is_some() {
                    self.search_query_changed(app);
                }
                return;
            }
            22 if ctrl => {
                if !self.search.query.is_empty() {
                    self.search.query.clear();
                    self.search_query_changed(app);
                }
                return;
            }
            30 if ctrl => {
                self.selected.clear();
                for i in 0..self.view_len() {
                    self.selected.insert(i);
                }
                self.cursor = (self.view_len() > 0).then_some(0);
                self.anchor = self.cursor;
                self.selection_changed(app);
                return;
            }
            46 if ctrl && !shift => {
                self.clipboard_from_selection(app, ClipMode::Copy);
                return;
            }
            45 if ctrl && !shift => {
                self.clipboard_from_selection(app, ClipMode::Cut);
                return;
            }
            47 if ctrl && !shift => {
                self.paste_clipboard(app);
                return;
            }
            38 if ctrl && !alt => {
                self.close_search(app);
                self.begin_edit(app);
                return;
            }
            28 | 96 if !ctrl && !alt => {
                if let Some(index) = self.cursor.or_else(|| self.selected.iter().next().copied()) {
                    self.open_entry(app, index);
                }
                return;
            }
            60 if !ctrl && !alt => {
                self.rename_selection(app);
                return;
            }
            111 if !ctrl && !alt => {
                self.trash_selection(app);
                return;
            }
            68 if shift && !ctrl && !alt => {
                let mode = self.active_view_mode();
                let viewport = view::viewport(&self.layout, mode);
                let x = viewport.x as f64 + 24.0;
                let y = if let Some(index) = self.cursor {
                    let rect = view::item_rect(&self.layout, mode, index, self.scroll, self.grid_zoom);
                    rect.y as f64 + rect.h as f64 * 0.5
                } else {
                    viewport.y as f64 + 120.0
                };
                self.open_context_menu(app, x, y);
                return;
            }
            _ => {}
        }
        if ctrl || alt {
            return;
        }
        let mode = self.active_view_mode();
        let page = view::page_step(&self.layout, mode, self.grid_zoom);
        let current = self.cursor.unwrap_or(0) as i32;
        let last = self.view_len().saturating_sub(1) as i32;
        match code {
            103 | 108 | 105 | 106 if matches!(mode, ViewMode::Grid | ViewMode::ThisPc) => {
                if let Some(next) = view::grid_move(
                    &self.layout,
                    mode,
                    self.cursor.unwrap_or(0),
                    code,
                    self.view_len(),
                    self.grid_zoom,
                ) {
                    self.move_cursor(next as i32, shift, app);
                }
                return;
            }
            103 => {
                self.move_cursor(current.saturating_sub(1), shift, app);
                return;
            }
            108 => {
                self.move_cursor(current.saturating_add(1), shift, app);
                return;
            }
            105 => {
                self.move_cursor(current.saturating_sub(1), shift, app);
                return;
            }
            106 => {
                self.move_cursor(current.saturating_add(1), shift, app);
                return;
            }
            104 => {
                self.move_cursor(current.saturating_sub(page), shift, app);
                return;
            }
            109 => {
                self.move_cursor(current.saturating_add(page), shift, app);
                return;
            }
            102 => {
                self.move_cursor(0, shift, app);
                return;
            }
            107 => {
                self.move_cursor(last, shift, app);
                return;
            }
            57 => {
                if let Some(index) = self.cursor {
                    self.toggle(index);
                    self.selection_changed(app);
                }
                return;
            }
            _ => {}
        }
        if let Some(ch) = self.text_char(code, shift) {
            self.search.query.push(ch);
            self.search_query_changed(app);
        }
    }
}
