//! On-demand search worker: one short-lived thread per required recursive job,
//! cancelled cooperatively via an atomic flag. No resident daemon is created.

use super::{RecursiveCorpus, SearchEngine};
use std::{
    thread,
    io::Write,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc,
    },
    time::Instant,
};

pub struct JobResult {
    pub id: u64,
    pub root: PathBuf,
    pub query: String,
    pub corpus: Option<Arc<RecursiveCorpus>>,
    pub ranked: Option<Vec<super::Ranked>>,
    pub cancelled: bool,
    pub error: Option<String>,
    pub scan_us: u128,
    pub score_us: u128,
    pub incremental: bool,
}

fn finish(result: JobResult, sender: &Sender<JobResult>, wake: UnixStream) {
    let _ = sender.send(result);
    let mut wake = wake;
    let _ = wake.write(&[1]);
}

/// Scan the tree below `root`, then score it with `query`.
pub fn spawn_recursive_scan(
    sender: Sender<JobResult>,
    wake: UnixStream,
    id: u64,
    root: PathBuf,
    show_hidden: bool,
    query: String,
    cancelled: Arc<AtomicBool>,
) {
    spawn_worker(move || {
        let scan_started = Instant::now();
        let corpus = match RecursiveCorpus::scan(&root, show_hidden, &cancelled) {
            Ok(corpus) => Arc::new(corpus),
            Err(error) => {
                let is_cancel = error.kind() == std::io::ErrorKind::Interrupted;
                finish(
                    JobResult {
                        id,
                        root,
                        query,
                        corpus: None,
                        ranked: None,
                        cancelled: is_cancel || cancelled.load(Ordering::Relaxed),
                        error: (!is_cancel).then_some(error.to_string()),
                        scan_us: scan_started.elapsed().as_micros(),
                        score_us: 0,
                        incremental: false,
                    },
                    &sender,
                    wake,
                );
                return;
            }
        };
        let scan_us = scan_started.elapsed().as_micros();
        let score_started = Instant::now();
        let mut engine = SearchEngine::new();
        let completed = engine
            .search_recursive(&corpus, &query, None, &cancelled)
            .is_some()
            && !cancelled.load(Ordering::Relaxed);
        let ranked = completed.then(|| engine.take_ranked());
        finish(
            JobResult {
                id,
                root,
                query,
                corpus: Some(corpus),
                ranked,
                cancelled: cancelled.load(Ordering::Relaxed),
                error: None,
                scan_us,
                score_us: score_started.elapsed().as_micros(),
                incremental: false,
            },
            &sender,
            wake,
        );
    });
}

/// Filter an existing corpus. `seed` restricts scoring to a previous result
/// set when the new query extends the old query.
pub fn spawn_recursive_filter(
    sender: Sender<JobResult>,
    wake: UnixStream,
    id: u64,
    corpus: Arc<RecursiveCorpus>,
    query: String,
    seed: Option<Arc<Vec<super::Ranked>>>,
    cancelled: Arc<AtomicBool>,
) {
    spawn_worker(move || {
        let score_started = Instant::now();
        let incremental = seed.is_some();
        let mut engine = SearchEngine::new();
        let completed = engine
            .search_recursive(&corpus, &query, seed.as_deref().map(Vec::as_slice), &cancelled)
            .is_some()
            && !cancelled.load(Ordering::Relaxed);
        let ranked = completed.then(|| engine.take_ranked());
        finish(
            JobResult {
                id,
                root: corpus.root.clone(),
                query,
                corpus: None,
                ranked,
                cancelled: cancelled.load(Ordering::Relaxed),
                error: None,
                scan_us: 0,
                score_us: score_started.elapsed().as_micros(),
                incremental,
            },
            &sender,
            wake,
        );
    });
}

/// Recursive scans and fuzzy filtering are iterative, so a compact stack is
/// sufficient and avoids retaining a large default thread stack after the
/// short-lived worker exits.
fn spawn_worker(f: impl FnOnce() + Send + 'static) {
    const STACK_BYTES: usize = 512 * 1024;
    let _ = thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(f);
}
