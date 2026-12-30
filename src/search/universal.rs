use super::*;

impl Files {
    // ----- Universal Ctrl+P modal search across all roots -----

    fn universal_visible_rows(&self) -> usize {
        let modal = universal_rect(&self.layout);
        let rows = universal_rows_rect(modal);
        ((rows.h as i32) / UNIVERSAL_ROW_H).max(1) as usize
    }

    fn universal_move_selection(&mut self, delta: i32) {
        let len = self.search.recursive.ranked.len();
        if len == 0 {
            self.search.universal_selected = 0;
            self.search.universal_scroll = 0;
            return;
        }
        let current = self.search.universal_selected.min(len - 1) as i32;
        let next = (current + delta).clamp(0, len as i32 - 1) as usize;
        self.search.universal_selected = next;
        let visible = self.universal_visible_rows();
        if next < self.search.universal_scroll {
            self.search.universal_scroll = next;
        } else if next >= self.search.universal_scroll + visible {
            self.search.universal_scroll = next + 1 - visible;
        }
    }

    pub(crate) fn open_universal_search(&mut self, app: &mut App) {
        if self.settings.is_some() || self.dialog.is_some() || self.menu.is_some() {
            return;
        }
        if self.search.open && !self.search.universal {
            self.close_search(app);
        }
        self.cancel_search_job();
        self.search.open = true;
        self.search.universal = true;
        self.search.universal_selected = 0;
        self.search.universal_scroll = 0;
        self.search.query.clear();
        self.search.error = None;
        self.search.searching = false;
        self.search.recursive = RecursiveSearch::default();
        self.search.matcher = rsearch::FuzzyMatcher::new();
        self.search_highlight.clear();
        self.sync_overlay(app);
        app.request_overlay_repaint();
    }

    pub(crate) fn close_universal_search(&mut self, app: &mut App) {
        if !self.search.universal {
            return;
        }
        self.cancel_search_job();
        self.search.open = false;
        self.search.universal = false;
        self.search.universal_selected = 0;
        self.search.universal_scroll = 0;
        self.search.query.clear();
        self.search.error = None;
        self.search.searching = false;
        self.search.recursive = RecursiveSearch::default();
        self.search.matcher = rsearch::FuzzyMatcher::new();
        self.search_highlight.clear();
        self.overlay_rect = None;
        app.set_overlay(None);
        app.request_overlay_repaint();
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }

    fn open_universal_result(&mut self, app: &mut App, row: usize) {
        let Some((corpus, source)) = self.search.recursive.match_row(row) else {
            return;
        };
        let Some(path) = corpus.path(source) else {
            return;
        };
        let is_dir = corpus.is_dir(source);
        let name = corpus
            .file_name(source)
            .map(|name| name.to_string_lossy().into_owned())
            .or_else(|| corpus.display(source).map(str::to_owned))
            .unwrap_or_else(|| path.display().to_string());
        self.close_universal_search(app);
        if is_dir {
            self.navigate(app, path, Action::Normal);
        } else if let Some(parent) = path.parent().map(|p| p.to_path_buf()) {
            self.pending_select_path = Some(path);
            self.navigate(app, parent, Action::Normal);
            self.set_notice(Some(format!("Selected {name}")));
            self.set_error(None);
            app.request_repaint(self.layout.status);
        } else {
            self.set_error(Some(format!("Cannot locate folder for {name}")));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        }
    }

    pub(crate) fn handle_universal_hover(&mut self, app: &mut App, x: f64, y: f64) {
        let modal = universal_rect(&self.layout);
        if !modal.contains(x, y) {
            return;
        }
        let rows = universal_rows_rect(modal);
        if !rows.contains(x, y) {
            return;
        }
        let offset = ((y as i32 - rows.y) / UNIVERSAL_ROW_H).max(0) as usize;
        let row = self.search.universal_scroll + offset;
        if row < self.search.recursive.ranked.len()
            && self.search.universal_selected != row
        {
            self.search.universal_selected = row;
            app.request_overlay_repaint();
        }
    }

    pub(crate) fn handle_universal_scroll(&mut self, app: &mut App, dy: f64) {
        let total = self.search.recursive.ranked.len();
        let visible = self.universal_visible_rows();
        let max_scroll = total.saturating_sub(visible);
        let delta = if dy > 0.0 { 1 } else if dy < 0.0 { -1 } else { 0 };
        let next = if delta > 0 {
            (self.search.universal_scroll + 1).min(max_scroll)
        } else if delta < 0 {
            self.search.universal_scroll.saturating_sub(1)
        } else {
            self.search.universal_scroll
        };
        if next != self.search.universal_scroll {
            self.search.universal_scroll = next;
            if self.search.universal_selected < next {
                self.search.universal_selected = next;
            } else if self.search.universal_selected >= next + visible {
                self.search.universal_selected = next + visible - 1;
            }
            app.request_overlay_repaint();
        }
    }

    pub(crate) fn handle_universal_click(&mut self, app: &mut App, x: f64, y: f64) {
        let modal = universal_rect(&self.layout);
        if !modal.contains(x, y) {
            self.close_universal_search(app);
            return;
        }
        let rows = universal_rows_rect(modal);
        if rows.contains(x, y) {
            let row = self.search.universal_scroll + ((y as i32 - rows.y) / UNIVERSAL_ROW_H).max(0) as usize;
            if row < self.search.recursive.ranked.len() {
                self.search.universal_selected = row;
                self.open_universal_result(app, row);
            }
        }
        app.request_overlay_repaint();
    }

    pub(crate) fn handle_universal_key(
        &mut self,
        app: &mut App,
        code: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) {
        match code {
            1 => self.close_universal_search(app),
            103 if !ctrl && !alt => self.universal_move_selection(-1),
            108 if !ctrl && !alt => self.universal_move_selection(1),
            104 if !ctrl && !alt => self.universal_move_selection(-(self.universal_visible_rows() as i32)),
            109 if !ctrl && !alt => self.universal_move_selection(self.universal_visible_rows() as i32),
            28 | 96 => {
                if self.search.universal_selected < self.search.recursive.ranked.len() {
                    let row = self.search.universal_selected;
                    self.open_universal_result(app, row);
                }
            }
            14 if !ctrl && !alt => {
                if self.search.query.pop().is_some() {
                    self.search_query_changed(app);
                }
            }
            22 if ctrl => {
                if !self.search.query.is_empty() {
                    self.search.query.clear();
                    self.search_query_changed(app);
                }
            }
            _ if !ctrl && !alt => {
                if let Some(ch) = self.text_char(code, shift) {
                    self.search.query.push(ch);
                    self.search_query_changed(app);
                }
            }
            _ => {}
        }
        app.request_overlay_repaint();
    }
}
