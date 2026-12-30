use super::*;
use crate::rthumb::cache::DiskCache;
use crate::rthumb::config::ThumbConfig;
use crate::rthumb::decoder::decode_file;
use std::{
    io::Write,
    time::Instant,
};

fn lock_inner(shared: &Shared) -> std::sync::MutexGuard<'_, Inner> {
    shared
        .inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn worker_loop(shared: Arc<Shared>) {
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
            let (dev, ino, mtime, mtime_nsec) = crate::sys::metadata_identity(&meta);
            if !meta.is_file()
                || dev != job.key.dev
                || ino != job.key.ino
                || meta.len() != job.key.size
                || mtime != job.key.mtime_sec
                || mtime_nsec != job.key.mtime_nsec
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
