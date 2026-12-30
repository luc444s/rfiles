//! Single on-demand thumbnail worker with a bounded, reprioritised queue.
//!
//! No thread exists while thumbnails are disabled or idle. The worker is
//! created when work is queued and exits when the queue drains. Results wake
//! the UI through the existing rfiles UnixStream wake channel; there is no
//! polling loop, no thread-per-image and no async runtime.

mod queue;
mod run;
#[cfg(test)]
mod tests;

use super::{
    cache::ThumbKey,
    config::ThumbSpec,
    decoder::DecodeError,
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
};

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
    wake: crate::wake::WakeWriter,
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
    pub fn new(wake: crate::wake::WakeWriter) -> std::io::Result<Self> {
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
