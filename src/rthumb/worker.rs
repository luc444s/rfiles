//! Single on-demand thumbnail worker with a bounded, reprioritised queue.
//!
//! No thread exists while thumbnails are disabled or idle. The worker is
//! created when work is queued and exits when the queue drains. Results wake
//! the UI through the existing rfiles UnixStream wake channel; there is no
//! polling loop, no thread-per-image and no async runtime.
use super::{
    cache::{DiskCache, ThumbKey},
    config::{ThumbConfig, ThumbSpec},
    decoder::{decode_file, DecodeError},
    format::Thumbnail,
};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::Instant,
};
use std::io::Write;

pub const MAX_QUEUED_REQUESTS: usize = 32;
const MAX_RESULT_WAIT: usize = 4096;

#[derive(Clone, Debug)]
pub struct Job {
    pub request_id: u64,
    pub generation: u64,
    pub key: ThumbKey,
    pub priority: i64,
    pub spec: ThumbSpec,
    pub disk_cache: bool,
    pub disk_cache_bytes: u64,
    pub cancel: Arc<AtomicBool>,
}

pub enum ThumbOutcome {
    Ready(Thumbnail),
    Failed(DecodeError),
    Unsupported,
    Cancelled,
}

pub struct ThumbResult {
    pub request_id: u64,
    pub generation: u64,
    pub key: ThumbKey,
    pub outcome: ThumbOutcome,
    pub temp_peak: usize,
    pub disk_hit: bool,
    pub decode_us: u64,
}

struct ActiveJob {
    request_id: u64,
    generation: u64,
    key: ThumbKey,
    cancel: Arc<AtomicBool>,
}

struct Inner {
    queue: VecDeque<Job>,
    active: Option<ActiveJob>,
    alive: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    sender: Sender<ThumbResult>,
    wake: std::os::unix::net::UnixStream,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WorkerMetrics {
    pub worker_starts: u64,
    pub worker_exits: u64,
    pub dropped_queued: u64,
    pub max_queue_seen: usize,
    pub max_result_backlog: usize,
    pub last_temp_peak: usize,
    pub max_temp_peak: usize,
    pub disk_hits: u64,
    pub decoded: u64,
    pub last_decode_us: u64,
}

pub struct Scheduler {
    shared: Arc<Shared>,
    receiver: Receiver<ThumbResult>,
    thread: Option<JoinHandle<()>>,
    request_seq: u64,
    pub metrics: WorkerMetrics,
}

impl Scheduler {
    pub fn new(wake: std::os::unix::net::UnixStream) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let worker_wake = wake.try_clone()?;
        // Never block a worker on the wake pipe if the UI is busy painting;
        // pending bytes already wake the main loop and it drains them.
        worker_wake.set_nonblocking(true)?;
        Ok(Self {
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    queue: VecDeque::new(),
                    active: None,
                    alive: false,
                }),
                sender: sender.clone(),
                wake: worker_wake,
            }),
            receiver,
            thread: None,
            request_seq: 0,
            metrics: WorkerMetrics::default(),
        })
    }

    pub fn queue_len(&self) -> usize {
        self.shared
            .inner
            .lock()
            .map(|inner| inner.queue.len() + usize::from(inner.active.is_some()))
            .unwrap_or(0)
    }

    pub fn active_key(&self) -> Option<ThumbKey> {
        self.shared
            .inner
            .lock()
            .ok()
            .and_then(|inner| inner.active.as_ref().map(|a| a.key.clone()))
    }

    pub fn active_request(&self) -> Option<(u64, u64)> {
        self.shared.inner.lock().ok().and_then(|inner| {
            inner
                .active
                .as_ref()
                .map(|a| (a.key.stable_hash(), a.request_id))
        })
    }

    pub fn worker_alive(&self) -> bool {
        self.shared
            .inner
            .lock()
            .map(|inner| inner.alive)
            .unwrap_or(false)
    }

    /// Cancel every queued job and flag the active one. The worker drops its
    /// result if it returns and exits after the active decode completes.
    pub fn cancel_all(&mut self) {
        if let Ok(mut inner) = self.shared.inner.lock() {
            let dropped = inner.queue.len();
            self.metrics.dropped_queued += dropped as u64;
            for job in inner.queue.drain(..) {
                job.cancel.store(true, Ordering::Relaxed);
            }
            if let Some(active) = inner.active.take() {
                active.cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Reconcile queue with the current desired set, discard obsolete jobs and
    /// cancel obsolete work. At most 32 jobs (including the active one) are
    /// retained. Returns false only if the worker thread could not be spawned.
    pub fn sync_desired(
        &mut self,
        generation: u64,
        desired: &[(ThumbKey, i64)],
        spec: ThumbSpec,
        disk_cache: bool,
        disk_cache_bytes: u64,
    ) -> Result<bool, String> {
        self.reap_dead();
        if !spec.enabled() || desired.is_empty() {
            // Nothing wanted: discard every queued job and cancel the active
            // one so an idle worker exits promptly.
            if let Ok(mut inner) = self.shared.inner.lock() {
                if !inner.queue.is_empty() {
                    let dropped = inner.queue.len();
                    self.metrics.dropped_queued += dropped as u64;
                    for job in inner.queue.drain(..) {
                        job.cancel.store(true, Ordering::Relaxed);
                    }
                }
                if let Some(active) = inner.active.as_ref() {
                    active.cancel.store(true, Ordering::Relaxed);
                }
            }
            return Ok(true);
        }
        let desired_map: std::collections::HashMap<&ThumbKey, i64> =
            desired.iter().map(|(k, p)| (k, *p)).collect();
        let mut spawn = false;
        if let Ok(mut inner) = self.shared.inner.lock() {
            // Drop queued jobs no longer desired or from old generations.
            let before = inner.queue.len();
            inner.queue.retain(|job| {
                job.generation == generation && desired_map.contains_key(&job.key)
            });
            let dropped = before.saturating_sub(inner.queue.len()) as u64;
            self.metrics.dropped_queued += dropped;
            // Reprioritise retained jobs.
            for job in inner.queue.iter_mut() {
                if let Some(priority) = desired_map.get(&job.key) {
                    job.priority = *priority;
                }
            }
            // Cancel obsolete active work.
            if let Some(active) = inner.active.as_ref() {
                if active.generation != generation || !desired_map.contains_key(&active.key) {
                    active.cancel.store(true, Ordering::Relaxed);
                }
            }
            // Sort ascending priority (lower value = closer/higher priority).
            inner
                .queue
                .make_contiguous()
                .sort_by_key(|job| (job.priority, job.request_id));
            // Keys already queued or active are not duplicated.
            let mut present: std::collections::HashSet<ThumbKey> =
                std::collections::HashSet::new();
            for job in &inner.queue {
                present.insert(job.key.clone());
            }
            if let Some(active) = &inner.active {
                present.insert(active.key.clone());
            }
            let mut ordered: Vec<&(ThumbKey, i64)> = desired.iter().collect();
            ordered.sort_by_key(|(key, priority)| (*priority, key.stable_hash()));
            let limit = MAX_QUEUED_REQUESTS
                .saturating_sub(usize::from(inner.active.is_some()))
                .max(1);
            for (key, priority) in ordered {
                if inner.queue.len() >= limit {
                    break;
                }
                if present.contains(key) {
                    continue;
                }
                self.request_seq = self.request_seq.wrapping_add(1).max(1);
                let request_id = self.request_seq;
                let cancel = Arc::new(AtomicBool::new(false));
                present.insert(key.clone());
                inner.queue.push_back(Job {
                    request_id,
                    generation,
                    key: key.clone(),
                    priority: *priority,
                    spec,
                    disk_cache,
                    disk_cache_bytes,
                    cancel,
                });
            }
            self.metrics.max_queue_seen = self
                .metrics
                .max_queue_seen
                .max(inner.queue.len() + usize::from(inner.active.is_some()));
        }
        let need_spawn = {
            let inner = self.shared.inner.lock().map_err(|_| "thumbnail lock poisoned")?;
            !inner.queue.is_empty() && !inner.alive
        };
        if need_spawn {
            // Reap a just-exited worker before replacing the handle, so thread
            // counts cannot grow across rapid directory/zoom/config changes.
            self.reap_dead();
            let mut inner = self.shared.inner.lock().map_err(|_| "thumbnail lock poisoned")?;
            if inner.alive {
                return Ok(true);
            }
            inner.alive = true;
            drop(inner);
            let shared = self.shared.clone();
            match std::thread::Builder::new()
                .name("rthumb".into())
                .stack_size(512 * 1024)
                .spawn(move || worker_loop(shared))
            {
                Ok(handle) => {
                    self.thread = Some(handle);
                    self.metrics.worker_starts += 1;
                    spawn = true;
                }
                Err(error) => {
                    if let Ok(mut inner) = self.shared.inner.lock() {
                        inner.alive = false;
                        let dropped = inner.queue.len();
                        self.metrics.dropped_queued += dropped as u64;
                        inner.queue.clear();
                    }
                    return Err(format!("could not start thumbnail worker: {error}"));
                }
            }
        }
        let _ = spawn;
        Ok(true)
    }

    fn reap_dead(&mut self) {
        let dead = self
            .shared
            .inner
            .lock()
            .map(|inner| !inner.alive)
            .unwrap_or(false);
        if dead {
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
                self.metrics.worker_exits += 1;
            }
        }
    }

    pub fn reap_finished(&mut self) {
        if self
            .thread
            .as_ref()
            .is_some_and(|handle| handle.is_finished())
        {
            self.reap_dead();
        }
    }

    /// Drain completed results without blocking. Result backlog is bounded by
    /// draining on every wake; if a producer outpaces the UI, excess results
    /// are discarded here (never unbounded).
    pub fn drain_results(&mut self) -> Vec<ThumbResult> {
        let mut results = Vec::new();
        while let Ok(result) = self.receiver.try_recv() {
            results.push(result);
            if results.len() >= MAX_RESULT_WAIT {
                break;
            }
        }
        self.metrics.max_result_backlog = self.metrics.max_result_backlog.max(results.len());
        for result in &results {
            self.metrics.last_temp_peak = result.temp_peak;
            self.metrics.max_temp_peak = self.metrics.max_temp_peak.max(result.temp_peak);
            if result.disk_hit {
                self.metrics.disk_hits += 1;
            }
            if result.decode_us > 0 {
                self.metrics.decoded += 1;
                self.metrics.last_decode_us = result.decode_us;
            }
        }
        results
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.cancel_all();
        // Request exit by emptying; a blocked decode cannot be interrupted
        // here, so do not hang the UI on shutdown. The thread is detached if
        // still finishing and exits as soon as the current call returns.
        if let Some(handle) = self.thread.take() {
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

fn lock_inner(shared: &Shared) -> std::sync::MutexGuard<'_, Inner> {
    shared
        .inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn worker_loop(shared: Arc<Shared>) {
    let mut disk: Option<(bool, u64, DiskCache)> = None;
    loop {
        let job = {
            let mut inner = lock_inner(&shared);
            match inner.queue.pop_front() {
                Some(job) => {
                    inner.active = Some(ActiveJob {
                        request_id: job.request_id,
                        generation: job.generation,
                        key: job.key.clone(),
                        cancel: job.cancel.clone(),
                    });
                    job
                }
                None => {
                    inner.alive = false;
                    drop(inner);
                    let mut wake = &shared.wake;
                    let _ = wake.write(&[1]);
                    return;
                }
            }
        };
        let result = if job.cancel.load(Ordering::Relaxed) {
            None
        } else {
            Some(process_job(&job, &mut disk))
        };
        if let Ok(mut inner) = shared.inner.lock() {
            inner.active = None;
        }
        if let Some((outcome, temp_peak, disk_hit, decode_us)) = result {
            let outcome = if job.cancel.load(Ordering::Relaxed) {
                ThumbOutcome::Cancelled
            } else {
                outcome
            };
            let _ = shared.sender.send(ThumbResult {
                request_id: job.request_id,
                generation: job.generation,
                key: job.key,
                outcome,
                temp_peak,
                disk_hit,
                decode_us,
            });
        }
        let mut wake = &shared.wake;
        let _ = wake.write(&[1]);
    }
}

fn process_job(
    job: &Job,
    disk_state: &mut Option<(bool, u64, DiskCache)>,
) -> (ThumbOutcome, usize, bool, u64) {
    if job.cancel.load(Ordering::Relaxed) {
        return (ThumbOutcome::Cancelled, 0, false, 0);
    }
    // Preflight identity before trusting a disk-cache entry or decoding.
    match std::fs::metadata(&job.key.path) {
        Ok(meta) => {
            use std::os::unix::fs::MetadataExt;
            if !meta.is_file()
                || meta.dev() != job.key.dev
                || meta.ino() != job.key.ino
                || meta.len() != job.key.size
                || meta.mtime() != job.key.mtime_sec
                || meta.mtime_nsec() != job.key.mtime_nsec
            {
                return (ThumbOutcome::Failed(DecodeError::Changed), 0, false, 0);
            }
        }
        Err(_) => {
            return (ThumbOutcome::Failed(DecodeError::Io), 0, false, 0);
        }
    }
    // The optional persistent cache is read/written exclusively here, in the
    // worker thread. Rebuild only when its configuration changes.
    let config_key = (job.disk_cache, job.disk_cache_bytes);
    if disk_state
        .as_ref()
        .is_none_or(|(enabled, bytes, _)| (*enabled, *bytes) != config_key)
    {
        let config = ThumbConfig {
            quality: Default::default(),
            disk_cache: job.disk_cache,
            disk_cache_bytes: job.disk_cache_bytes,
        };
        *disk_state = Some((config_key.0, config_key.1, DiskCache::from_config(&config)));
    }
    let disk = &mut disk_state.as_mut().unwrap().2;
    if disk.enabled() {
        if job.cancel.load(Ordering::Relaxed) {
            return (ThumbOutcome::Cancelled, 0, false, 0);
        }
        if let Some(thumbnail) = disk.read(&job.key) {
            return (ThumbOutcome::Ready(thumbnail), 0, true, 0);
        }
    }
    let started = Instant::now();
    let outcome = decode_file(&job.key.path, &job.key, job.spec, &job.cancel);
    let decode_us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
    let (outcome, temp_peak) = match outcome {
        Ok(result) => {
            if job.cancel.load(Ordering::Relaxed) {
                return (ThumbOutcome::Cancelled, result.temp_peak, false, decode_us);
            }
            if disk.enabled() {
                // Disk failures are non-fatal for the in-memory thumbnail.
                let _ = disk.write(&job.key, &result.thumbnail);
            }
            (ThumbOutcome::Ready(result.thumbnail), result.temp_peak)
        }
        Err(DecodeError::Cancelled) => (ThumbOutcome::Cancelled, 0),
        Err(DecodeError::Unsupported) => (ThumbOutcome::Unsupported, 0),
        Err(error) => (ThumbOutcome::Failed(error), 0),
    };
    (outcome, temp_peak, false, decode_us)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rthumb::{
        cache::ThumbKey,
        config::ThumbnailQuality,
        ThumbnailManager,
    };
    use std::{fs, path::PathBuf, time::{Duration, Instant}};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rfiles-rthumb-worker-{tag}-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("t").len()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn key_for(path: PathBuf, spec: ThumbSpec) -> ThumbKey {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::metadata(&path).unwrap();
        ThumbKey::new(
            path,
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            spec,
        )
    }

    fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        condition()
    }

    #[test]
    fn worker_is_lazy_bounded_prioritised_and_exits_when_queue_drains() {
        let dir = temp_dir("lazy");
        let source = include_bytes!("../../tests/fixtures/alpha.png");
        let mut paths = Vec::new();
        for i in 0..100 {
            let path = dir.join(format!("img-{i:03}.png"));
            fs::write(&path, source).unwrap();
            paths.push(path);
        }
        let (wake_a, _wake_b) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut scheduler = Scheduler::new(wake_a).unwrap();
        assert!(!scheduler.worker_alive());
        assert_eq!(scheduler.metrics.worker_starts, 0);
        let spec = ThumbnailQuality::Economy.spec();
        let keys: Vec<(ThumbKey, i64)> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| (key_for(p.clone(), spec), i as i64))
            .collect();
        // Desired 100 keys; queue must stay <= 32 and prioritise the front.
        scheduler
            .sync_desired(1, &keys, spec, false, 0)
            .unwrap();
        assert!(scheduler.queue_len() <= MAX_QUEUED_REQUESTS);
        assert!(scheduler.worker_alive());
        assert_eq!(scheduler.metrics.worker_starts, 1);
        let mut ready = 0usize;
        let mut completed = std::collections::HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while ready < keys.len() && Instant::now() < deadline {
            for result in scheduler.drain_results() {
                if matches!(result.outcome, ThumbOutcome::Ready(_)) {
                    completed.insert(result.key.clone());
                }
            }
            ready = completed.len();
            if ready < keys.len() {
                // Reconcile pending keys only, as the UI manager does.
                let remaining: Vec<_> = keys
                    .iter()
                    .filter(|(key, _)| !completed.contains(key))
                    .cloned()
                    .collect();
                scheduler
                    .sync_desired(1, &remaining, spec, false, 0)
                    .unwrap();
                assert!(scheduler.queue_len() <= MAX_QUEUED_REQUESTS);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert_eq!(ready, keys.len());
        assert!(scheduler.metrics.worker_starts <= keys.len() as u64 + 1);
        assert!(scheduler.metrics.max_queue_seen <= MAX_QUEUED_REQUESTS);
        // Queue empty -> worker exits on its own.
        assert!(
            wait_until(Duration::from_secs(3), || !scheduler.worker_alive()),
            "worker did not exit after queue emptied"
        );
        scheduler.reap_finished();
        std::thread::sleep(Duration::from_millis(5));
        scheduler.reap_finished();
        assert_eq!(scheduler.metrics.worker_exits, scheduler.metrics.worker_starts);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancellation_and_obsolete_generation_results_are_discarded() {
        let dir = temp_dir("cancel");
        let source = include_bytes!("../../tests/fixtures/large.png");
        let mut paths = Vec::new();
        for i in 0..40 {
            let path = dir.join(format!("big-{i:02}.png"));
            fs::write(&path, source).unwrap();
            paths.push(path);
        }
        let (wake_a, _wake_b) = std::os::unix::net::UnixStream::pair().unwrap();
        let config = ThumbConfig {
            quality: ThumbnailQuality::Balanced,
            disk_cache: false,
            disk_cache_bytes: 1024,
        };
        let mut manager = ThumbnailManager::new(config, wake_a).unwrap();
        let spec = manager.spec();
        let keys: Vec<(ThumbKey, i64)> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| (key_for(p.clone(), spec), i as i64))
            .collect();
        manager.update_desired(&keys);
        assert!(manager.metrics().queued <= 32);
        // Immediately invalidate (e.g. directory/tab change). Generation bumps
        // and queued/active work is cancelled.
        manager.invalidate(true);
        let generation = manager.generation();
        // Even if a result arrives for the old generation it must be ignored.
        std::thread::sleep(Duration::from_millis(20));
        let _ = manager.handle_results();
        assert_eq!(manager.metrics().cache_entries, 0);
        assert_eq!(manager.generation(), generation);
        assert!(manager.metrics().desired == 0);
        // Re-request only the first image in the new generation and wait.
        let new_keys = vec![keys[0].clone()];
        manager.update_desired(&new_keys);
        let ok = wait_until(Duration::from_secs(5), || {
            manager.handle_results();
            manager.cache_contains(&new_keys[0].0)
        });
        assert!(ok, "new generation request did not complete");
        assert_eq!(manager.metrics().cache_entries, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mode_switching_releases_cache_memory_and_respects_budgets() {
        let dir = temp_dir("modes");
        let source = include_bytes!("../../tests/fixtures/sample.jpg");
        let mut keys_by_mode = Vec::new();
        for i in 0..8 {
            let path = dir.join(format!("p-{i}.jpg"));
            fs::write(&path, source).unwrap();
            keys_by_mode.push(path);
        }
        let (wake_a, _wake_b) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut manager = ThumbnailManager::new(ThumbConfig::default(), wake_a).unwrap();
        for quality in [
            ThumbnailQuality::Economy,
            ThumbnailQuality::Balanced,
            ThumbnailQuality::HighQuality,
            ThumbnailQuality::Disabled,
            ThumbnailQuality::Economy,
            ThumbnailQuality::Disabled,
        ] {
            let mut config = manager.config().clone();
            config.quality = quality;
            let changed = manager.set_config(config);
            if quality == ThumbnailQuality::Disabled {
                assert!(changed || !manager.enabled());
                assert!(!manager.enabled());
                assert_eq!(manager.metrics().cache_bytes, 0);
                assert_eq!(manager.metrics().cache_entries, 0);
                assert_eq!(manager.metrics().queued, 0);
                continue;
            }
            let spec = manager.spec();
            assert_eq!(spec.cache_bytes, quality.spec().cache_bytes);
            let desired: Vec<_> = keys_by_mode
                .iter()
                .enumerate()
                .map(|(i, p)| (key_for(p.clone(), spec), i as i64))
                .collect();
            manager.update_desired(&desired);
            let ok = wait_until(Duration::from_secs(5), || {
                manager.handle_results();
                manager.metrics().cache_entries >= 4
            });
            assert!(ok, "no thumbnails decoded in {quality:?}");
            let m = manager.metrics();
            assert!(m.cache_bytes <= spec.cache_bytes);
            assert!(m.temp_max <= spec.temp_decode_bytes);
            assert!(m.queued <= 32);
            // Change quality directly without disabling: old cache must be freed.
            let mut next = manager.config().clone();
            next.quality = ThumbnailQuality::Disabled;
            manager.set_config(next);
            assert_eq!(manager.metrics().cache_bytes, 0);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn enable_disable_cycles_leave_no_thread_or_cache_growth() {
        let dir = temp_dir("cycles");
        let source = include_bytes!("../../tests/fixtures/alpha.png");
        let path = dir.join("one.png");
        fs::write(&path, source).unwrap();
        let (wake_a, _wake_b) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut manager = ThumbnailManager::new(ThumbConfig::default(), wake_a).unwrap();
        for _ in 0..100 {
            let mut config = manager.config().clone();
            config.quality = ThumbnailQuality::Economy;
            manager.set_config(config);
            let spec = manager.spec();
            let key = key_for(path.clone(), spec);
            manager.update_desired(&[(key.clone(), 0)]);
            let _ = wait_until(Duration::from_secs(2), || {
                manager.handle_results();
                manager.cache_contains(&key) || manager.metrics().failures > 0
            });
            let mut config = manager.config().clone();
            config.quality = ThumbnailQuality::Disabled;
            manager.set_config(config);
            assert_eq!(manager.metrics().cache_bytes, 0);
            assert_eq!(manager.metrics().queued, 0);
        }
        // Give any finishing worker a moment to be reaped.
        let _ = wait_until(Duration::from_secs(2), || {
            !manager.worker_alive()
        });
        assert!(!manager.worker_alive());
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn failures_are_recorded_without_infinite_retries_and_can_retry() {
        let dir = temp_dir("failures");
        let corrupt = dir.join("broken.png");
        fs::write(&corrupt, include_bytes!("../../tests/fixtures/corrupt.png")).unwrap();
        let unsupported = dir.join("not-image.png");
        fs::write(&unsupported, b"hello world not an image").unwrap();
        let bomb = dir.join("bomb.png");
        fs::write(&bomb, include_bytes!("../../tests/fixtures/bomb.png")).unwrap();
        let (wake_a, _wake_b) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut config = ThumbConfig::default();
        config.quality = ThumbnailQuality::Economy;
        let mut manager = ThumbnailManager::new(config, wake_a).unwrap();
        let spec = manager.spec();
        let k_corrupt = key_for(corrupt.clone(), spec);
        let k_unsupported = key_for(unsupported.clone(), spec);
        let k_bomb = key_for(bomb.clone(), spec);
        let desired = vec![
            (k_corrupt.clone(), 0),
            (k_unsupported.clone(), 1),
            (k_bomb.clone(), 2),
        ];
        manager.update_desired(&desired);
        let ok = wait_until(Duration::from_secs(3), || {
            manager.handle_results();
            manager.metrics().failures == 3 && !manager.worker_alive()
        });
        assert!(ok, "expected three recorded failures");
        assert_eq!(manager.metrics().cache_entries, 0);
        assert_eq!(manager.state(&k_corrupt), Some(crate::rthumb::ThumbnailState::Failed));
        assert_eq!(manager.state(&k_unsupported), Some(crate::rthumb::ThumbnailState::Unsupported));
        assert_eq!(manager.state(&k_bomb), Some(crate::rthumb::ThumbnailState::Failed));

        let decoded_before = manager.metrics().decoded;
        // Repeated sync/result cycles must not re-decode failed keys.
        for _ in 0..10 {
            manager.update_desired(&desired);
            manager.handle_results();
        }
        std::thread::sleep(Duration::from_millis(20));
        manager.handle_results();
        assert_eq!(manager.metrics().decoded, decoded_before);
        assert_eq!(manager.metrics().queued, 0);
        assert_eq!(manager.metrics().failures, 3);

        // Explicit retry (user refresh) clears the temporary failure record.
        manager.retry_key(&k_corrupt);
        manager.update_desired(&desired);
        let ok = wait_until(Duration::from_secs(2), || {
            manager.handle_results();
            manager.metrics().decoded > decoded_before
        });
        assert!(ok, "retry should attempt decoding again");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rapid_scroll_tabs_zoom_and_mode_changes_stay_bounded() {
        let dir = temp_dir("scroll");
        let source = include_bytes!("../../tests/fixtures/alpha.png");
        let mut paths = Vec::new();
        for i in 0..160 {
            let path = dir.join(format!("s-{i:03}.png"));
            fs::write(&path, source).unwrap();
            paths.push(path);
        }
        let (wake_a, _wake_b) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut config = ThumbConfig::default();
        config.quality = ThumbnailQuality::Economy;
        let mut manager = ThumbnailManager::new(config, wake_a).unwrap();
        let spec = manager.spec();
        let keys: Vec<ThumbKey> = paths.iter().map(|p| key_for(p.clone(), spec)).collect();
        for step in 0..400usize {
            // Simulate 30-entry visible windows scrolling rapidly.
            let start = (step * 7) % (keys.len() - 30);
            let desired: Vec<(ThumbKey, i64)> = keys[start..start + 30]
                .iter()
                .enumerate()
                .map(|(i, key)| (key.clone(), i as i64))
                .collect();
            manager.update_desired(&desired);
            if step % 17 == 0 {
                manager.handle_results();
            }
            if step % 23 == 0 {
                // Zoom/tab resize: generation invalidation must discard old work.
                manager.invalidate(false);
            }
            if step % 41 == 0 {
                // Rapid mode switching including disable.
                let mut c = manager.config().clone();
                c.quality = if c.quality == ThumbnailQuality::Economy {
                    ThumbnailQuality::Disabled
                } else {
                    ThumbnailQuality::Economy
                };
                manager.set_config(c);
                if !manager.enabled() {
                    assert_eq!(manager.metrics().cache_bytes, 0);
                    assert_eq!(manager.metrics().queued, 0);
                    let mut c = manager.config().clone();
                    c.quality = ThumbnailQuality::Economy;
                    manager.set_config(c);
                }
            }
            assert!(manager.metrics().queued <= 32);
            assert!(manager.metrics().cache_bytes <= manager.spec().cache_bytes);
        }
        // Settle on the final window; ensure no accumulation or leaked worker.
        let desired: Vec<(ThumbKey, i64)> = keys[40..70]
            .iter()
            .enumerate()
            .map(|(i, key)| (key.clone(), i as i64))
            .collect();
        manager.invalidate(false);
        manager.update_desired(&desired);
        let ok = wait_until(Duration::from_secs(5), || {
            manager.handle_results();
            manager.metrics().cache_entries >= 30
        });
        assert!(ok, "final window did not settle metrics={:?} enabled={}", manager.metrics(), manager.enabled());
        let ok = wait_until(Duration::from_secs(3), || !manager.worker_alive());
        assert!(ok, "worker should exit after queue drains");
        manager.handle_results();
        let m = manager.metrics();
        assert!(m.queued <= 32);
        assert!(m.cache_bytes <= spec.cache_bytes);
        assert!(m.states <= 30 + 4, "stale states accumulated: {}", m.states);
        let _ = fs::remove_dir_all(&dir);
    }

}
