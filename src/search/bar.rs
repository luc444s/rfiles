use super::*;

impl Files {
    pub(super) fn cancel_search_job(&mut self) {
        if let Some(flag) = self.search_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.search.searching = false;
    }

    pub(super) fn clear_search_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.scroll = 0;
        self.last_click = None;
    }

    pub(super) fn repaint_search(&self, app: &mut App) {
        app.request_repaint(self.layout.top);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }

    pub(crate) fn open_search(&mut self, app: &mut App) {
        if self.search.universal {
            self.close_universal_search(app);
        }
        if self.search.open {
            app.request_repaint(self.layout.top);
            return;
        }
        self.layout.set_search_open(true);
        self.search.saved = Some(SavedView {
            selected: std::mem::take(&mut self.selected),
            anchor: self.anchor.take(),
            cursor: self.cursor.take(),
            scroll: std::mem::replace(&mut self.scroll, 0),
        });
        self.search.open = true;
        self.search.query.clear();
        self.search.error = None;
        self.search.searching = false;
        self.search.recursive = RecursiveSearch::default();
        self.search.matcher = rsearch::FuzzyMatcher::new();
        self.search_highlight.clear();
        self.clear_search_selection();
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
    }

    pub(crate) fn close_search(&mut self, app: &mut App) {
        if !self.search.open {
            return;
        }
        self.cancel_search_job();
        self.search.open = false;
        self.search.universal = false;
        self.search.universal_selected = 0;
        self.search.universal_scroll = 0;
        self.layout.set_search_open(false);
        self.search.query = String::new();
        self.search.error = None;
        self.search.searching = false;
        self.search.recursive = RecursiveSearch::default();
        self.search.matcher = rsearch::FuzzyMatcher::new();
        self.search_highlight = Vec::new();
        if let Some(saved) = self.search.saved.take() {
            self.selected = saved.selected;
            self.anchor = saved.anchor;
            self.cursor = saved.cursor;
            self.scroll = saved.scroll;
        } else {
            self.clear_search_selection();
        }
        self.clamp_scroll();
        self.sync_thumbnails(app);
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
        // The worker allocates its corpus in a short-lived thread and the
        // main thread drops it on close. Return free glibc arena pages once,
        // only on explicit close, to avoid retaining search high-water pages.
        #[cfg(all(unix, target_env = "gnu"))]
        unsafe {
            extern "C" {
                fn malloc_trim(pad: usize) -> i32;
            }
            malloc_trim(0);
        }
    }

    pub(crate) fn search_query_changed(&mut self, app: &mut App) {
        if self.search.universal {
            self.search.universal_selected = 0;
            self.search.universal_scroll = 0;
        } else {
            self.clear_search_selection();
        }
        self.search.error = None;
        self.search.matcher.set_query(&self.search.query);
        if self.search.query.is_empty() {
            self.cancel_search_job();
            self.search.recursive = RecursiveSearch::default();
        } else {
            self.schedule_recursive_search(app);
        }
        self.sync_thumbnails(app);
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
        if self.search.universal {
            app.request_overlay_repaint();
        }
    }

    /// Called after the current directory is reloaded or navigated while the
    /// search bar is open. Drops the stale corpus and restarts the scan.
    pub(crate) fn refresh_search_after_navigation(&mut self, app: &mut App) {
        if !self.search.open {
            return;
        }
        self.cancel_search_job();
        self.search.saved = None;
        self.search.recursive = RecursiveSearch::default();
        self.search.error = None;
        self.clear_search_selection();
        self.search.matcher.set_query(&self.search.query);
        if self.search.query.is_empty() {
            self.search.searching = false;
        } else {
            self.schedule_recursive_search(app);
        }
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
    }

    pub(crate) fn handle_search_click(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        if self.layout.search_field_rect().contains(x, y) {
            if !self.search.open {
                self.open_search(app);
            }
            return true;
        }
        if self.search.open {
            // A click on a result (or on the current listing when the query is
            // empty) must reach the normal item selection/open handling.
            if self.item_at(x, y).is_some() {
                return false;
            }
            // Clicking anywhere outside the search field exits search mode.
            // Consume the click so it cannot accidentally activate whatever
            // item was under the pointer in the restored directory view.
            self.close_search(app);
            return true;
        }
        false
    }
}
