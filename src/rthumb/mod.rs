//! Native, asynchronous, optional thumbnail subsystem for rfiles.
//!
//! The module is split into configuration, bounded decoding, a byte-accounted
//! LRU cache (with an optional disk tier), a single on-demand worker, pixel
//! formats and the UI-facing manager. No rGUI core code depends on rfiles.
pub mod cache;
pub mod config;
pub mod decoder;
pub mod format;
pub mod worker;

pub use cache::{DiskCache, ThumbKey};
pub use config::{ThumbConfig, ThumbSpec, ThumbnailQuality};
pub use format::{PixelFormat, Thumbnail};
pub use rgui_draw::{ImageView, ScaleFilter};

use std::{
    collections::{HashMap, VecDeque},
    io,
    ops::Range,
};
use worker::{Scheduler, ThumbOutcome};

/// State of a thumbnail request/render slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbnailState {
    Pending,
    Loading,
    Ready,
    Failed,
    Unsupported,
    Cancelled,
}

const MAX_FAILURE_RECORDS: usize = 4096;

#[derive(Clone, Copy, Debug, Default)]
pub struct ThumbnailMetrics {
    pub cache_bytes: usize,
    pub cache_budget: usize,
    pub cache_entries: usize,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub cache_evictions: u64,
    pub states: usize,
    pub failures: usize,
    pub desired: usize,
    pub queued: usize,
    pub temp_last: usize,
    pub temp_max: usize,
    pub worker_starts: u64,
    pub worker_exits: u64,
    pub worker_alive: bool,
    pub dropped_queued: u64,
    pub max_queue_seen: usize,
    pub disk_hits: u64,
    pub decoded: u64,
    pub last_decode_us: u64,
}

/// UI-facing owner of the thumbnail cache and scheduler. It never performs
/// file I/O or decoding on the calling (UI) thread.
pub struct ThumbnailManager {
    config: ThumbConfig,
    spec: ThumbSpec,
    cache: cache::ThumbCache,
    states: HashMap<ThumbKey, ThumbnailState>,
    failures: HashMap<ThumbKey, ThumbnailState>,
    failure_order: VecDeque<ThumbKey>,
    desired: HashMap<ThumbKey, i64>,
    generation: u64,
    scheduler: Scheduler,
}

impl ThumbnailManager {
    pub fn new(config: ThumbConfig, wake: std::os::unix::net::UnixStream) -> io::Result<Self> {
        let spec = config.spec();
        let scheduler = Scheduler::new(wake)?;
        Ok(Self {
            cache: cache::ThumbCache::new(spec.cache_bytes),
            config,
            spec,
            states: HashMap::new(),
            failures: HashMap::new(),
            failure_order: VecDeque::new(),
            desired: HashMap::new(),
            generation: 1,
            scheduler,
        })
    }

    pub fn config(&self) -> &ThumbConfig {
        &self.config
    }

    pub fn spec(&self) -> ThumbSpec {
        self.spec
    }

    pub fn enabled(&self) -> bool {
        self.spec.enabled()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn state(&self, key: &ThumbKey) -> Option<ThumbnailState> {
        self.states.get(key).copied()
    }

    /// Mutable cache lookup for the renderer. The returned pixel buffer is
    /// borrowed directly from the cache; no copy is made.
    pub fn get(&mut self, key: &ThumbKey) -> Option<&Thumbnail> {
        self.cache.get(key)
    }

    pub fn cache_contains(&self, key: &ThumbKey) -> bool {
        self.cache.contains(key)
    }

    /// Structural invalidation (directory, tab, zoom, view mode). Increments
    /// the generation so late results are discarded, cancels queued and active
    /// work, and forgets per-view states. The LRU cache is retained unless the
    /// caller explicitly resets it.
    pub fn invalidate(&mut self, clear_failures: bool) {
        self.generation = self.generation.wrapping_add(1).max(1);
        self.scheduler.cancel_all();
        self.states.clear();
        self.desired.clear();
        if clear_failures {
            self.failures.clear();
            self.failure_order.clear();
        }
    }

    /// Apply a new configuration immediately. Disabling drops the memory cache
    /// and all state; changing quality frees old-format entries and resizes the
    /// cache budget before any new requests are queued. Returns true when the
    /// visual configuration changed and the list should be repainted.
    pub fn set_config(&mut self, config: ThumbConfig) -> bool {
        let old_spec = self.spec;
        let old_quality = self.config.quality;
        let changed = config.quality != old_quality;
        let disk_changed = config.disk_cache != self.config.disk_cache
            || config.disk_cache_bytes != self.config.disk_cache_bytes;
        self.spec = config.spec();
        self.config = config;
        if !self.spec.enabled() {
            self.generation = self.generation.wrapping_add(1).max(1);
            self.scheduler.cancel_all();
            self.cache.set_budget(0);
            self.cache.clear_and_shrink();
            self.states.clear();
            self.failures.clear();
            self.failure_order.clear();
            self.desired.clear();
            return changed || old_spec.enabled();
        }
        if changed {
            self.generation = self.generation.wrapping_add(1).max(1);
            self.scheduler.cancel_all();
            self.cache.clear_and_shrink();
            self.cache.set_budget(self.spec.cache_bytes);
            self.states.clear();
            self.failures.clear();
            self.failure_order.clear();
            self.desired.clear();
        } else if disk_changed {
            // Cancel queued jobs so new disk settings apply; active cache
            // results remain valid in memory.
            self.generation = self.generation.wrapping_add(1).max(1);
            self.scheduler.cancel_all();
            self.states.clear();
            self.desired.clear();
        }
        changed
    }

    pub fn clear_failures(&mut self) {
        self.failures.clear();
        self.failure_order.clear();
    }

    fn record_failure(&mut self, key: ThumbKey, state: ThumbnailState) {
        if !self.failures.contains_key(&key) {
            self.failure_order.push_back(key.clone());
            while self.failure_order.len() > MAX_FAILURE_RECORDS {
                if let Some(oldest) = self.failure_order.pop_front() {
                    self.failures.remove(&oldest);
                }
            }
        }
        self.failures.insert(key, state);
    }

    /// Reconcile desired visible/prefetch keys. The scheduler only keeps jobs
    /// for keys in this set and never exceeds its bounded queue.
    pub fn update_desired(&mut self, desired: &[(ThumbKey, i64)]) -> Option<String> {
        if !self.spec.enabled() {
            self.states.clear();
            self.desired.clear();
            let _ = self.scheduler.sync_desired(
                self.generation,
                &[],
                self.spec,
                self.config.disk_cache,
                self.config.disk_cache_bytes_clamped(),
            );
            return None;
        }
        self.desired.clear();
        for (key, priority) in desired {
            self.desired.insert(key.clone(), *priority);
        }
        // Drop state records for keys that left the requested window.
        self.states
            .retain(|key, _| self.desired.contains_key(key));
        for (key, _) in desired {
            if self.cache.contains(key) {
                self.states.insert(key.clone(), ThumbnailState::Ready);
            } else if let Some(state) = self.failures.get(key) {
                self.states.insert(key.clone(), *state);
            } else if !matches!(
                self.states.get(key),
                Some(ThumbnailState::Pending | ThumbnailState::Loading)
            ) {
                self.states.insert(key.clone(), ThumbnailState::Pending);
            }
        }
        if let Some(active) = self.scheduler.active_key() {
            if self.desired.contains_key(&active) && !self.cache.contains(&active) {
                self.states.insert(active, ThumbnailState::Loading);
            }
        }
        // Cached and temporarily failed keys are handled locally and must not
        // be queued again after a result completes.
        let job_desired: Vec<(ThumbKey, i64)> = desired
            .iter()
            .filter(|(key, _)| !self.cache.contains(key) && !self.failures.contains_key(key))
            .cloned()
            .collect();
        match self.scheduler.sync_desired(
            self.generation,
            &job_desired,
            self.spec,
            self.config.disk_cache,
            self.config.disk_cache_bytes_clamped(),
        ) {
            Ok(_) => {
                // Reflect the job the single worker is about to process (or is
                // already processing) as Loading in the exposed state map.
                let loading = self.scheduler.active_key().or_else(|| {
                    job_desired
                        .iter()
                        .min_by_key(|(key, priority)| (*priority, key.stable_hash()))
                        .map(|(key, _)| key.clone())
                });
                if let Some(key) = loading {
                    if self.desired.contains_key(&key) && !self.cache.contains(&key) {
                        self.states.insert(key, ThumbnailState::Loading);
                    }
                }
                None
            }
            Err(error) => Some(error),
        }
    }

    /// Drain completed worker results. Returns keys whose visual state changed
    /// (ready or failed) so the caller can repaint only their cells. Stale
    /// results from older generations or no-longer-desired keys are dropped.
    pub fn handle_results(&mut self) -> Vec<ThumbKey> {
        let results = self.scheduler.drain_results();
        let mut changed = Vec::new();
        for result in results {
            if result.generation != self.generation || !self.desired.contains_key(&result.key) {
                continue;
            }
            match result.outcome {
                ThumbOutcome::Ready(thumbnail) => {
                    self.failures.remove(&result.key);
                    let inserted = self.cache.insert(result.key.clone(), thumbnail);
                    if inserted {
                        self.states.insert(result.key.clone(), ThumbnailState::Ready);
                        changed.push(result.key);
                    } else {
                        self.record_failure(result.key.clone(), ThumbnailState::Failed);
                        self.states.insert(result.key.clone(), ThumbnailState::Failed);
                        changed.push(result.key);
                    }
                }
                ThumbOutcome::Failed(_) => {
                    self.record_failure(result.key.clone(), ThumbnailState::Failed);
                    self.states.insert(result.key.clone(), ThumbnailState::Failed);
                    changed.push(result.key);
                }
                ThumbOutcome::Unsupported => {
                    self.record_failure(result.key.clone(), ThumbnailState::Unsupported);
                    self.states
                        .insert(result.key.clone(), ThumbnailState::Unsupported);
                    changed.push(result.key);
                }
                ThumbOutcome::Cancelled => {
                    if self.desired.contains_key(&result.key) {
                        self.states.insert(result.key.clone(), ThumbnailState::Pending);
                    } else {
                        self.states.remove(&result.key);
                    }
                }
            }
        }
        if let Some(active) = self.scheduler.active_key() {
            if self.desired.contains_key(&active) && !self.cache.contains(&active) {
                self.states.insert(active, ThumbnailState::Loading);
            }
        }
        self.scheduler.reap_finished();
        changed
    }

    /// Test/diagnostics helper: force the failure retry path.
    pub fn retry_key(&mut self, key: &ThumbKey) {
        self.failures.remove(key);
        self.states.remove(key);
    }

    pub fn worker_alive(&self) -> bool {
        self.scheduler.worker_alive()
    }

    pub fn metrics(&self) -> ThumbnailMetrics {
        let w = self.scheduler.metrics;
        ThumbnailMetrics {
            cache_bytes: self.cache.bytes(),
            cache_budget: self.cache.budget(),
            cache_entries: self.cache.len(),
            cache_hits: self.cache.hits(),
            cache_misses: self.cache.misses(),
            cache_evictions: self.cache.evictions(),
            states: self.states.len(),
            failures: self.failures.len(),
            desired: self.desired.len(),
            queued: self.scheduler.queue_len(),
            temp_last: w.last_temp_peak,
            temp_max: w.max_temp_peak,
            worker_starts: w.worker_starts,
            worker_exits: w.worker_exits,
            worker_alive: self.scheduler.worker_alive(),
            dropped_queued: w.dropped_queued,
            max_queue_seen: w.max_queue_seen,
            disk_hits: w.disk_hits,
            decoded: w.decoded,
            last_decode_us: w.last_decode_us,
        }
    }
}

/// Expand the visible range by a small prefetch region (rows above/below) and
/// clamp it to `count`. This is pure geometry: a 100,000-entry directory still
/// only yields the visible window plus a couple of rows.
pub fn prefetch_range(
    visible: Range<usize>,
    columns: usize,
    count: usize,
    extra_rows: usize,
) -> Range<usize> {
    if visible.is_empty() || columns == 0 || count == 0 {
        return 0..0;
    }
    let start = visible.start.saturating_sub(columns.saturating_mul(extra_rows)).min(count);
    let end = visible
        .end
        .saturating_add(columns.saturating_mul(extra_rows))
        .min(count);
    if end <= start {
        0..0
    } else {
        start..end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefetch_stays_small_in_100k_directory() {
        // 17 columns, visible range of 10 rows, prefetch one row above/below.
        let visible = 17 * 5000..17 * 5010;
        let range = prefetch_range(visible, 17, 100_000, 1);
        assert_eq!(range.len(), 12 * 17);
        assert_eq!(range.start, 17 * 4999);
        assert_eq!(range.end, 17 * 5011);
        assert!(range.len() < 300);
    }

    #[test]
    fn prefetch_clamps_edges_and_empty() {
        assert_eq!(prefetch_range(0..0, 10, 100, 1), 0..0);
        assert_eq!(prefetch_range(0..10, 10, 25, 1), 0..20);
        assert_eq!(prefetch_range(20..25, 10, 25, 1), 10..25);
    }

    #[test]
    fn disabled_config_has_no_cache_budget_or_queue_work() {
        let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut manager = ThumbnailManager::new(ThumbConfig::default(), a).unwrap();
        assert!(!manager.enabled());
        assert_eq!(manager.spec().cache_bytes, 0);
        let key = ThumbKey::new(
            std::path::PathBuf::from("/tmp/nope.png"),
            0,
            0,
            0,
            0,
            0,
            manager.spec(),
        );
        assert!(manager.update_desired(&[(key, 0)]).is_none());
        assert_eq!(manager.metrics().queued, 0);
        assert!(manager.metrics().cache_entries == 0);
        assert!(manager.metrics().worker_starts == 0);
    }
}
