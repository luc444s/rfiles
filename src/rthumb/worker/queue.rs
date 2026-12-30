use self::run::worker_loop;
use super::*;

impl Scheduler {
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
