//! Recursive search UI integration: bar state, virtual view mapping and the
//! lifecycle of the on-demand recursive worker. Matching lives in `rsearch`.

use crate::fs::Entry;
use rfiles::rsearch;
use crate::state::*;
use crate::view::{self, ViewMode};
use crate::gui::App;
use rgui_core::Rect;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub(crate) const UNIVERSAL_ROW_H: i32 = 32;

pub(crate) fn universal_rect(layout: &Layout) -> Rect {
    let w = 640.min((layout.width - 32).max(220));
    let h = 420.min((layout.height - 32).max(160));
    Rect::new(
        (layout.width - w) / 2,
        ((layout.height - h) / 2).max(0),
        w as u32,
        h as u32,
    )
}

pub(crate) fn universal_input_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + 12, modal.y + 12, (modal.w as i32 - 24).max(1) as u32, 36)
}

pub(crate) fn universal_rows_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + 8,
        modal.y + 58,
        (modal.w as i32 - 16).max(1) as u32,
        (modal.h as i32 - 58 - 24).max(0) as u32,
    )
}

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

    fn search_roots(&self) -> Vec<PathBuf> {
        if !self.search.universal && !self.this_pc_view() {
            return self.current.clone().into_iter().collect();
        }
        let mut roots = Vec::new();
        for place in &self.partitions {
            if place.path.is_dir() && !roots.contains(&place.path) {
                roots.push(place.path.clone());
            }
        }
        roots
    }

    fn rebuild_search_ranked(&mut self) {
        let mut merged = Vec::new();
        for ranked in &self.search.recursive.per_root {
            merged.extend_from_slice(ranked);
        }
        const TOP: usize = 512;
        if !self.search_home_first {
            let compare = |left: &rsearch::Ranked, right: &rsearch::Ranked| {
                right
                    .score
                    .cmp(&left.score)
                    .then_with(|| left.index.cmp(&right.index))
            };
            if merged.len() > TOP {
                merged.select_nth_unstable_by(TOP, compare);
                merged[..TOP].sort_unstable_by(compare);
            } else {
                merged.sort_unstable_by(compare);
            }
            self.search.recursive.ranked = Arc::new(merged);
            return;
        }
        let home = crate::sys::home_dir();
        let corpora = self.search.recursive.corpora.clone();
        let mut keyed: Vec<((u8, u32), rsearch::Ranked)> = merged
            .into_iter()
            .map(|entry| {
                let root_index = (entry.index >> 32) as usize;
                let local = (entry.index & 0xffff_ffff) as usize;
                let path = corpora
                    .get(root_index)
                    .and_then(|corpus| corpus.as_deref())
                    .and_then(|corpus| corpus.path(local));
                let closeness = path
                    .as_deref()
                    .map(|path| home_closeness(&home, path))
                    .unwrap_or((u8::MAX, u32::MAX));
                (closeness, entry)
            })
            .collect();
        let compare = |left: &((u8, u32), rsearch::Ranked),
                       right: &((u8, u32), rsearch::Ranked)| {
            left.0
                .cmp(&right.0)
                .then_with(|| right.1.score.cmp(&left.1.score))
                .then_with(|| left.1.index.cmp(&right.1.index))
        };
        if keyed.len() > TOP {
            keyed.select_nth_unstable_by(TOP, compare);
            keyed[..TOP].sort_unstable_by(compare);
        } else {
            keyed.sort_unstable_by(compare);
        }
        let ranked: Vec<rsearch::Ranked> = keyed.into_iter().map(|(_, entry)| entry).collect();
        self.search.recursive.ranked = Arc::new(ranked);
    }

    fn schedule_recursive_search(&mut self, app: &mut App) {
        self.cancel_search_job();
        let roots = self.search_roots();
        if roots.is_empty() {
            self.search.searching = false;
            self.search.error = Some(if self.search.universal || self.this_pc_view() {
                "No partitions to search".into()
            } else {
                "No folder to search".into()
            });
            return;
        }
        let query = self.search.query.clone();
        let show_hidden = self.show_hidden;
        let same_corpora = self.search.recursive.roots == roots
            && self.search.recursive.show_hidden == show_hidden
            && self.search.recursive.corpora.len() == roots.len()
            && self.search.recursive.corpora.iter().all(Option::is_some);
        self.search_job_id = self.search_job_id.wrapping_add(1).max(1);
        let id = self.search_job_id;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.search_cancel = Some(Arc::clone(&cancelled));
        self.search.searching = true;
        self.search.recursive.pending = roots.len();
        let mut spawn_error = None;
        if same_corpora {
            for (index, _) in roots.iter().enumerate() {
                let Ok(wake) = self.wake_writer.try_clone() else {
                    spawn_error = Some("Could not create search wake channel".to_string());
                    self.search.recursive.pending -= 1;
                    continue;
                };
                let corpus = Arc::clone(self.search.recursive.corpora[index].as_ref().unwrap());
                if let Err(error) = rsearch::spawn_recursive_filter(
                    self.search_sender.clone(),
                    wake,
                    id,
                    corpus,
                    query.clone(),
                    None,
                    Arc::clone(&cancelled),
                ) {
                    spawn_error = Some(error);
                    self.search.recursive.pending -= 1;
                }
            }
        } else {
            self.search.recursive = RecursiveSearch {
                roots: roots.clone(),
                corpora: vec![None; roots.len()],
                per_root: vec![Vec::new(); roots.len()],
                ranked: Arc::new(Vec::new()),
                query: String::new(),
                show_hidden,
                pending: roots.len(),
            };
            for root in roots {
                let Ok(wake) = self.wake_writer.try_clone() else {
                    spawn_error = Some("Could not create search wake channel".to_string());
                    self.search.recursive.pending -= 1;
                    continue;
                };
                if let Err(error) = rsearch::spawn_recursive_scan(
                    self.search_sender.clone(),
                    wake,
                    id,
                    root,
                    show_hidden,
                    query.clone(),
                    Arc::clone(&cancelled),
                ) {
                    spawn_error = Some(error);
                    self.search.recursive.pending -= 1;
                }
            }
        }
        if let Some(error) = spawn_error {
            self.search.error = Some(format!("Could not start search: {error}"));
        }
        if self.search.recursive.pending == 0 {
            self.search.searching = false;
            self.search_cancel = None;
        }
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
    }

    pub(crate) fn handle_search_result(&mut self, app: &mut App, result: rsearch::JobResult) {
        if result.id != self.search_job_id || !self.search.open {
            return;
        }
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
        let Some(root_index) = self.search.recursive.roots.iter().position(|root| root == &result.root)
        else {
            return;
        };
        if let Some(error) = result.error {
            self.search.error = Some(format!("Search failed: {error}"));
        }
        if let Some(corpus) = result.corpus {
            if let Some(slot) = self.search.recursive.corpora.get_mut(root_index) {
                *slot = Some(corpus);
            }
        }
        if let Some(ranked) = result.ranked {
            let global = ranked
                .into_iter()
                .map(|entry| rsearch::Ranked {
                    index: (root_index << 32) | entry.index,
                    score: entry.score,
                })
                .collect();
            if let Some(slot) = self.search.recursive.per_root.get_mut(root_index) {
                *slot = global;
            }
            self.rebuild_search_ranked();
        }
        self.search.recursive.pending = self.search.recursive.pending.saturating_sub(1);
        if self.search.recursive.pending == 0 {
            self.search_cancel = None;
            self.search.searching = false;
            self.search.recursive.query = result.query;
            self.search.recursive.show_hidden = self.show_hidden;
            if self.search.universal {
                self.search.universal_selected = 0;
                self.search.universal_scroll = 0;
            } else {
                self.clear_search_selection();
            }
        }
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
        self.search.open && !self.search.universal && !self.search.query.is_empty()
    }

    pub(crate) fn view_len(&self) -> usize {
        if self.recursive_search_active() {
            self.search.recursive.ranked.len()
        } else {
            self.entries.len()
        }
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
            let (corpus, source) = self.search.recursive.match_row(row)?;
            corpus.display(source)
        } else {
            self.entries.get(row).map(Entry::display)
        }
    }

    pub(crate) fn view_is_dir(&self, row: usize) -> bool {
        if self.recursive_search_active() {
            self.search
                .recursive
                .match_row(row)
                .is_some_and(|(corpus, source)| corpus.is_dir(source))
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
            let (corpus, source) = self.search.recursive.match_row(row)?;
            corpus.path(source)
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
            self.error = None;
            app.request_repaint(self.layout.status);
        } else {
            self.error = Some(format!("Cannot locate folder for {name}"));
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

fn home_closeness(home: &Path, path: &Path) -> (u8, u32) {
    if let Ok(relative) = path.strip_prefix(home) {
        return (0, relative.components().count() as u32);
    }
    let home_components: Vec<_> = home.components().collect();
    let path_components: Vec<_> = path.components().collect();
    let common = home_components
        .iter()
        .zip(path_components.iter())
        .take_while(|(left, right)| left == right)
        .count();
    let distance = home_components.len() + path_components.len() - common * 2;
    (1, distance as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn universal_modal_geometry_fits_inside_small_and_normal_windows() {
        for (w, h) in [(320, 200), (760, 500), (1600, 1000)] {
            let layout = Layout::new(w, h, 0);
            let modal = universal_rect(&layout);
            assert!(modal.x >= 0 && modal.y >= 0);
            assert!(modal.x + modal.w as i32 <= w as i32);
            assert!(modal.y + modal.h as i32 <= h as i32);
            let input = universal_input_rect(modal);
            let rows = universal_rows_rect(modal);
            assert!(input.x >= modal.x && input.x + input.w as i32 <= modal.x + modal.w as i32);
            assert!(rows.y > input.y + input.h as i32);
            assert!(rows.x >= modal.x && rows.x + rows.w as i32 <= modal.x + modal.w as i32);
            assert!(rows.y + rows.h as i32 <= modal.y + modal.h as i32);
        }
    }

    #[test]
    fn home_closeness_prioritizes_shallower_paths_under_home() {
        let home = Path::new("/home/lucas");
        let shallow = home_closeness(home, Path::new("/home/lucas/notes.txt"));
        let deep = home_closeness(home, Path::new("/home/lucas/Projects/app/src/main.rs"));
        let outside = home_closeness(home, Path::new("/etc/hosts"));
        assert_eq!(shallow, (0, 1));
        assert_eq!(deep, (0, 4));
        assert_eq!(outside.0, 1);
        assert!(shallow < deep);
        assert!(deep < outside);
    }
}
