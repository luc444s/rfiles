//! Recursive search UI integration: bar state, virtual view mapping and the
//! lifecycle of the on-demand recursive worker. Matching lives in `rsearch`.

use crate::fs::Entry;
use rfiles::rsearch;
use crate::state::*;
use crate::view::{self, ViewMode};
use crate::gui::App;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

impl Files {
    fn cancel_search_job(&mut self) {
        if let Some(flag) = self.search_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.search.searching = false;
    }

    fn clear_search_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.scroll = 0;
        self.last_click = None;
    }

    fn repaint_search(&self, app: &mut App) {
        app.request_repaint(self.layout.top);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }

    pub(crate) fn open_search(&mut self, app: &mut App) {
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
        self.search.this_pc_base = if self.this_pc_view() {
            Some((self.entries.clone(), self.layout.this_pc_folders))
        } else {
            None
        };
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
        self.layout.set_search_open(false);
        self.search.query = String::new();
        self.search.error = None;
        self.search.searching = false;
        self.search.recursive = RecursiveSearch::default();
        self.search.matcher = rsearch::FuzzyMatcher::new();
        if let Some((entries, folders)) = self.search.this_pc_base.take() {
            self.entries = entries;
            self.layout.this_pc_folders = folders;
        }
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
        self.clear_search_selection();
        self.search.error = None;
        self.search.matcher.set_query(&self.search.query);
        if self.this_pc_view() {
            self.cancel_search_job();
            self.search.recursive = RecursiveSearch::default();
            self.filter_this_pc_search();
        } else if self.search.query.is_empty() {
            self.cancel_search_job();
            self.search.recursive = RecursiveSearch::default();
        } else {
            self.schedule_recursive_search(app);
        }
        self.sync_thumbnails(app);
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
    }

    pub(crate) fn filter_this_pc_search(&mut self) {
        let Some((base, base_folders)) = self.search.this_pc_base.clone() else {
            return;
        };
        if self.search.query.is_empty() {
            self.entries = base;
            self.layout.this_pc_folders = base_folders;
            return;
        }
        let mut folders = Vec::new();
        let mut drives = Vec::new();
        let mut marks = Vec::new();
        for (index, entry) in base.iter().enumerate() {
            marks.clear();
            if self.search.matcher.match_indices(entry.display(), &mut marks) {
                if index < base_folders {
                    folders.push(entry.clone());
                } else {
                    drives.push(entry.clone());
                }
            }
        }
        let folder_count = folders.len();
        folders.extend(drives);
        self.entries = Arc::new(folders);
        self.layout.this_pc_folders = folder_count;
        self.clamp_scroll();
    }

    fn schedule_recursive_search(&mut self, app: &mut App) {
        self.cancel_search_job();
        if self.search.query.is_empty() {
            self.search.recursive = RecursiveSearch::default();
            self.repaint_search(app);
            app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
            return;
        }
        let Some(root) = self.current.clone() else {
            self.search.error = Some("No folder to search".into());
            return;
        };
        let query = self.search.query.clone();
        let show_hidden = self.show_hidden;
        let has_corpus = self
            .search
            .recursive
            .corpus
            .as_ref()
            .is_some_and(|corpus| corpus.root == root && corpus.show_hidden == show_hidden);
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.search.error = Some("Could not create search wake channel".into());
            return;
        };
        self.search_job_id = self.search_job_id.wrapping_add(1).max(1);
        let id = self.search_job_id;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.search_cancel = Some(Arc::clone(&cancelled));
        self.search.searching = true;

        let started = if has_corpus {
            let corpus = Arc::clone(self.search.recursive.corpus.as_ref().unwrap());
            let previous = &self.search.recursive.query;
            let extend = !previous.is_empty()
                && query.len() > previous.len()
                && query.starts_with(previous);
            let seed = extend.then(|| Arc::clone(&self.search.recursive.ranked));
            rsearch::spawn_recursive_filter(
                self.search_sender.clone(),
                wake,
                id,
                corpus,
                query,
                seed,
                cancelled,
            )
        } else {
            self.search.recursive = RecursiveSearch {
                corpus: None,
                ranked: Arc::new(Vec::new()),
                query: String::new(),
                show_hidden,
            };
            rsearch::spawn_recursive_scan(
                self.search_sender.clone(),
                wake,
                id,
                root,
                show_hidden,
                query,
                cancelled,
            )
        };
        if let Err(error) = started {
            self.search.searching = false;
            self.search_cancel = None;
            self.search.error = Some(format!("Could not start search: {error}"));
        }
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
    }

    pub(crate) fn handle_search_result(&mut self, app: &mut App, result: rsearch::JobResult) {
        if result.id != self.search_job_id || !self.search.open {
            return;
        }
        self.search_cancel = None;
        if self.trace {
            eprintln!(
                "rfiles search root={} query={:?} scan_us={} score_us={} incremental={} cancelled={} matches={}",
                result.root.display(),
                result.query,
                result.scan_us,
                result.score_us,
                result.incremental,
                result.cancelled,
                result.ranked.as_ref().map_or(0, Vec::len),
            );
        }
        if result.cancelled {
            return;
        }
        if let Some(error) = result.error {
            self.search.error = Some(format!("Search failed: {error}"));
            self.search.searching = false;
            self.repaint_search(app);
            return;
        }
        if let Some(corpus) = result.corpus {
            self.search.recursive.corpus = Some(corpus);
        }
        if let Some(ranked) = result.ranked {
            self.search.recursive.ranked = Arc::new(ranked);
            self.search.recursive.query = result.query;
            self.search.recursive.show_hidden = self.show_hidden;
            self.search.searching = false;
            self.clear_search_selection();
            self.repaint_search(app);
            app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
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
        self.search.this_pc_base = None;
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
            // Clicking anywhere outside the search field exits search mode.
            // Consume the click so it cannot accidentally activate whatever
            // item was under the pointer in the restored directory view.
            self.close_search(app);
            return true;
        }
        false
    }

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

    // ----- Virtual view helpers shared by normal list and search results -----

    pub(crate) fn recursive_search_active(&self) -> bool {
        self.search.open && !self.search.query.is_empty() && !self.this_pc_view()
    }

    pub(crate) fn view_len(&self) -> usize {
        if self.recursive_search_active() {
            self.search.recursive.ranked.len()
        } else {
            self.entries.len()
        }
    }

    pub(crate) fn search_result_index(&self, row: usize) -> Option<usize> {
        self.search.recursive.ranked.get(row).map(|r| r.index)
    }

    pub(crate) fn view_entry(&self, row: usize) -> Option<&Entry> {
        if self.recursive_search_active() {
            None
        } else {
            self.entries.get(row)
        }
    }

    pub(crate) fn view_display(&self, row: usize) -> Option<&str> {
        if self.recursive_search_active() {
            let source = self.search_result_index(row)?;
            self.search.recursive.corpus.as_ref()?.display(source)
        } else {
            self.entries.get(row).map(Entry::display)
        }
    }

    pub(crate) fn view_is_dir(&self, row: usize) -> bool {
        if self.recursive_search_active() {
            self.search_result_index(row).is_some_and(|source| {
                self.search
                    .recursive
                    .corpus
                    .as_ref()
                    .is_some_and(|corpus| corpus.is_dir(source))
            })
        } else {
            self.entries
                .get(row)
                .is_some_and(|entry| entry.is_dir && !entry.broken)
        }
    }

    pub(crate) fn view_broken(&self, row: usize) -> bool {
        self.view_entry(row).is_some_and(|entry| entry.broken)
    }

    pub(crate) fn view_path(&self, row: usize) -> Option<PathBuf> {
        if self.recursive_search_active() {
            let source = self.search_result_index(row)?;
            self.search.recursive.corpus.as_ref()?.path(source)
        } else {
            let dir = self.current.as_ref()?;
            self.entries.get(row).map(|entry| entry.path(dir))
        }
    }

    pub(crate) fn view_executable(&self, row: usize) -> bool {
        if let Some(entry) = self.view_entry(row) {
            return entry.executable && !entry.is_dir && !entry.broken;
        }
        if self.recursive_search_active() {
            if let Some(path) = self.view_path(row) {
                if let Ok(meta) = std::fs::symlink_metadata(&path) {
                    return !meta.is_dir() && crate::sys::is_executable(&meta, &path);
                }
            }
        }
        false
    }
}
