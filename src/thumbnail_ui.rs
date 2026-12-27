//! UI glue between rfiles state/paint and the independent rthumb module.
use crate::rthumb::{
    config::ThumbConfig, decoder::is_supported_image_name, prefetch_range, ThumbKey,
    ThumbnailQuality,
};
use crate::state::Files;
use crate::view::{self, ViewMode};
use crate::gui::App;

impl Files {
    fn thumbnail_key_for(&self, index: usize) -> Option<ThumbKey> {
        let spec = self.thumbnails.spec();
        if !spec.enabled() {
            return None;
        }
        let entry = self.entries.get(index)?;
        if entry.is_dir || entry.broken || !is_supported_image_name(&entry.name) {
            return None;
        }
        let dir = self.current.as_ref()?;
        let path = dir.join(&entry.name);
        Some(ThumbKey::new(
            path,
            entry.dev,
            entry.ino,
            entry.size.unwrap_or(0),
            entry.modified.unwrap_or(0) as i64,
            entry.modified_nsec,
            spec,
        ))
    }

    pub(crate) fn invalidate_thumbnails(&mut self, clear_failures: bool) {
        self.thumbnails.invalidate(clear_failures);
        self.thumb_view.clear();
    }

    /// Recompute only the visible grid window plus one prefetch row. This is
    /// called on scroll, resize, zoom, navigation and after results complete.
    pub(crate) fn sync_thumbnails(&mut self, app: &mut App) {
        if !self.thumbnails.enabled() {
            if !self.thumb_view.is_empty() {
                self.thumb_view.clear();
            }
            return;
        }
        let query_active = self.search.open && !self.search.query.is_empty();
        if self.view_mode != ViewMode::Grid || query_active {
            if !self.thumb_view.is_empty() {
                self.thumb_view.clear();
            }
            let _ = self.thumbnails.update_desired(&[]);
            return;
        }
        let count = self.entries.len();
        if count == 0 {
            if !self.thumb_view.is_empty() {
                self.thumb_view.clear();
            }
            let _ = self.thumbnails.update_desired(&[]);
            return;
        }
        let layout = self.layout;
        let visible = view::visible_range(
            &layout,
            ViewMode::Grid,
            self.scroll,
            count,
            self.grid_zoom,
        );
        let cols = view::grid_columns(layout.list, self.grid_zoom);
        let range = prefetch_range(visible, cols, count, 1);
        let viewport = layout.list;
        let center_y = viewport.y as f64 + viewport.h as f64 / 2.0;
        let center_x = viewport.x as f64 + viewport.w as f64 / 2.0;
        let mut desired = Vec::with_capacity(range.len());
        let mut thumb_view = Vec::with_capacity(range.len());
        for index in range {
            let Some(key) = self.thumbnail_key_for(index) else {
                continue;
            };
            let cell = view::item_rect(
                &layout,
                ViewMode::Grid,
                index,
                self.scroll,
                self.grid_zoom,
            );
            let cy = cell.y as f64 + cell.h as f64 / 2.0;
            let cx = cell.x as f64 + cell.w as f64 / 2.0;
            let distance = ((cy - center_y).abs() * 2.0 + (cx - center_x).abs() * 0.25) as i64;
            let outside = cell.y + cell.h as i32 <= viewport.y
                || cell.y >= viewport.y + viewport.h as i32;
            let priority = if outside { 1_000_000 + distance } else { distance };
            desired.push((key.clone(), priority));
            thumb_view.push((index, key));
        }
        self.thumb_view = thumb_view;
        if let Some(error) = self.thumbnails.update_desired(&desired) {
            self.error = Some(error);
            self.notice = None;
            app.request_repaint(self.layout.status);
        }
    }

    pub(crate) fn handle_thumbnail_results(&mut self, app: &mut App) {
        if !self.thumbnails.enabled() && self.thumbnails.metrics().worker_starts == 0 {
            return;
        }
        let changed = self.thumbnails.handle_results();
        if self.trace && !changed.is_empty() {
            let m = self.thumbnails.metrics();
            eprintln!(
                "rfiles thumb changed={} cache_entries={} cache_bytes={} cache_budget={} queued={} worker_alive={} decoded={} last_decode_us={} temp_max={} worker_starts={} worker_exits={} disk_hits={} list_w={} list_h={}",
                changed.len(), m.cache_entries, m.cache_bytes, m.cache_budget, m.queued,
                m.worker_alive, m.decoded, m.last_decode_us, m.temp_max,
                m.worker_starts, m.worker_exits, m.disk_hits,
                self.layout.list.w, self.layout.list.h
            );
        }
        if !changed.is_empty() {
            for key in changed {
                if let Some((index, _)) = self.thumb_view.iter().find(|(_, k)| *k == key) {
                    let cell = view::item_rect(
                        &self.layout,
                        ViewMode::Grid,
                        *index,
                        self.scroll,
                        self.grid_zoom,
                    );
                    app.request_repaint(cell);
                }
            }
        }
        // Refill the bounded queue and update Pending/Loading bookkeeping.
        self.sync_thumbnails(app);
    }

    /// Apply and persist a thumbnail configuration change immediately.
    pub(crate) fn apply_thumbnail_config(&mut self, app: &mut App, config: ThumbConfig) {
        if config == *self.thumbnails.config() {
            return;
        }
        let changed = self.thumbnails.set_config(config.clone());
        if let Err(error) = config.save() {
            self.error = Some(format!("Could not save thumbnail settings: {error}"));
            self.notice = None;
            app.request_repaint(self.layout.status);
        }
        self.thumb_view.clear();
        if !self.thumbnails.enabled() {
            // Return free pages from the short-lived worker arena promptly.
            // SAFETY: libc::malloc_trim is thread-safe on glibc Linux.
            #[cfg(all(unix, target_env = "gnu"))]
            unsafe {
                libc::malloc_trim(0);
            }
            if changed {
                app.request_repaint(self.layout.list);
                app.request_repaint(self.layout.status);
            }
        } else {
            self.sync_thumbnails(app);
            if changed {
                app.request_repaint(self.layout.list);
            }
        }
        app.request_overlay_repaint();
    }

    pub(crate) fn cycle_thumbnail_quality(&mut self, app: &mut App, quality: ThumbnailQuality) {
        let mut config = self.thumbnails.config().clone();
        if config.quality == quality {
            return;
        }
        config.quality = quality;
        self.apply_thumbnail_config(app, config);
    }

    pub(crate) fn toggle_thumbnail_disk_cache(&mut self, app: &mut App) {
        let mut config = self.thumbnails.config().clone();
        config.disk_cache = !config.disk_cache;
        self.apply_thumbnail_config(app, config);
    }

    pub(crate) fn adjust_thumbnail_disk_bytes(&mut self, app: &mut App, increase: bool) {
        let mut config = self.thumbnails.config().clone();
        let current = config.disk_cache_bytes_clamped();
        let step = if current <= 64 * 1024 * 1024 {
            16 * 1024 * 1024
        } else {
            64 * 1024 * 1024
        };
        config.disk_cache_bytes = if increase {
            current.saturating_add(step)
        } else {
            current.saturating_sub(step)
        }
        .clamp(
            crate::rthumb::config::MIN_DISK_CACHE_BYTES,
            crate::rthumb::config::MAX_DISK_CACHE_BYTES,
        );
        self.apply_thumbnail_config(app, config);
    }
}
