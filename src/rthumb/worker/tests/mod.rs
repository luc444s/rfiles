use super::*;
use crate::rthumb::{
    cache::ThumbKey,
    config::{ThumbConfig, ThumbnailQuality},
    ThumbnailManager,
};
use std::{fs, path::PathBuf, time::{Duration, Instant}};

mod manager;
mod queue;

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
