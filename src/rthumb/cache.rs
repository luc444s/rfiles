//! Bounded LRU memory cache, thumbnail identity keys, and optional on-disk cache.
use super::config::ThumbConfig;
use super::format::{PixelFormat, Thumbnail};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[cfg(unix)]
fn open_cache_read(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
fn open_cache_read(path: &Path) -> io::Result<std::fs::File> {
    OpenOptions::new().read(true).open(path)
}

#[cfg(unix)]
fn open_cache_write(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}

#[cfg(not(unix))]
fn open_cache_write(path: &Path) -> io::Result<std::fs::File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

const CACHE_ENTRY_OVERHEAD: usize = 96;
const CACHE_INDEX_OVERHEAD: usize = 64;

/// Stable identity of a requested thumbnail. It includes the raw original
/// path bytes (never a lossy display string), file identity, size, mtime,
/// resolution and pixel format.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    pub mtime_sec: i64,
    pub mtime_nsec: i64,
    pub max_dim: u32,
    pub format: PixelFormat,
}

impl ThumbKey {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        path: PathBuf,
        dev: u64,
        ino: u64,
        size: u64,
        mtime_sec: i64,
        mtime_nsec: i64,
        spec: super::config::ThumbSpec,
    ) -> Self {
        Self {
            path,
            dev,
            ino,
            size,
            mtime_sec,
            mtime_nsec,
            max_dim: spec.max_dim,
            format: spec.format,
        }
    }

    /// Metadata retained by one key (raw path bytes plus key struct).
    pub fn retained_bytes(&self) -> usize {
        self.path.as_os_str().as_encoded_bytes().len() + std::mem::size_of::<Self>()
    }

    pub fn stable_hash(&self) -> u64 {
        let mut h = Fnv::new(0xcbf29ce484222325);
        h.bytes(self.path.as_os_str().as_encoded_bytes());
        h.bytes(&[0xff]);
        h.u64(self.dev);
        h.u64(self.ino);
        h.u64(self.size);
        h.u64(self.mtime_sec as u64);
        h.u64(self.mtime_nsec as u64);
        h.u64(u64::from(self.max_dim));
        h.u64(self.format as u64 + 1);
        h.finish()
    }

    fn disk_name(&self) -> String {
        let mut a = Fnv::new(0x9e3779b97f4a7c15);
        a.bytes(self.path.as_os_str().as_encoded_bytes());
        a.u64(self.dev);
        a.u64(self.ino);
        a.u64(self.size);
        a.u64(self.mtime_sec as u64);
        a.u64(self.mtime_nsec as u64);
        a.u64(u64::from(self.max_dim));
        a.u64(self.format as u64 + 1);
        let mut b = Fnv::new(self.stable_hash() ^ 0xd6e8feb86659fd93);
        b.bytes(self.path.as_os_str().as_encoded_bytes());
        b.u64(self.size);
        b.u64(self.ino);
        format!("{:016x}{:016x}", a.finish(), b.finish())
    }
}

struct Fnv(u64);
impl Fnv {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }
    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }
    fn finish(self) -> u64 {
        self.0
    }
}

struct CacheEntry {
    key: ThumbKey,
    thumbnail: Thumbnail,
    last_used: u64,
    cost: usize,
}

/// Byte-bounded LRU cache. Cost includes pixel buffer capacity, metadata,
/// keys and index entries. It never retains a second pixel copy.
pub struct ThumbCache {
    entries: Vec<CacheEntry>,
    index: HashMap<ThumbKey, usize>,
    bytes: usize,
    budget: usize,
    tick: u64,
    evictions: u64,
    hits: u64,
    misses: u64,
}

impl ThumbCache {
    pub fn new(budget: usize) -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
            bytes: 0,
            budget,
            tick: 0,
            evictions: 0,
            hits: 0,
            misses: 0,
        }
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }

    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
        if budget == 0 {
            self.clear_and_shrink();
            return;
        }
        self.evict_to_budget();
        self.shrink_spare_capacity();
    }

    fn evict_to_budget(&mut self) {
        while self.bytes > self.budget {
            let Some((index, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_used)
            else {
                self.bytes = 0;
                break;
            };
            self.remove_at(index);
            self.evictions += 1;
        }
    }

    fn shrink_spare_capacity(&mut self) {
        if self.entries.is_empty() {
            self.entries = Vec::new();
            self.index = HashMap::new();
            self.bytes = 0;
            return;
        }
        if self.entries.capacity() > self.entries.len().saturating_mul(2) {
            self.entries.shrink_to_fit();
        }
        if self.index.capacity() > self.index.len().saturating_mul(2) {
            self.index.shrink_to_fit();
        }
    }

    fn remove_at(&mut self, index: usize) {
        let removed = self.entries.swap_remove(index);
        self.bytes = self.bytes.saturating_sub(removed.cost);
        self.index.remove(&removed.key);
        if index < self.entries.len() {
            let moved_key = self.entries[index].key.clone();
            self.index.insert(moved_key, index);
        }
    }

    pub fn contains(&self, key: &ThumbKey) -> bool {
        self.index.contains_key(key)
    }

    /// Returns a borrowed thumbnail and refreshes its LRU position. No pixel
    /// data is cloned; the renderer reads directly from the cache entry.
    pub fn get(&mut self, key: &ThumbKey) -> Option<&Thumbnail> {
        let Some(&index) = self.index.get(key) else {
            self.misses += 1;
            return None;
        };
        self.hits += 1;
        self.tick = self.tick.wrapping_add(1);
        self.entries[index].last_used = self.tick;
        Some(&self.entries[index].thumbnail)
    }

    /// Insert moving ownership of `thumbnail` into the cache. Returns false if
    /// the single entry exceeds the whole budget (the thumbnail is dropped).
    pub fn insert(&mut self, key: ThumbKey, thumbnail: Thumbnail) -> bool {
        if self.budget == 0 {
            return false;
        }
        let cost = thumbnail
            .retained_bytes()
            .saturating_add(key.retained_bytes())
            .saturating_add(CACHE_ENTRY_OVERHEAD)
            .saturating_add(CACHE_INDEX_OVERHEAD);
        if cost > self.budget {
            return false;
        }
        if let Some(&index) = self.index.get(&key) {
            let old = self.entries[index].cost;
            self.bytes = self.bytes.saturating_sub(old);
            self.entries[index].cost = cost;
            self.entries[index].thumbnail = thumbnail;
            self.tick = self.tick.wrapping_add(1);
            self.entries[index].last_used = self.tick;
            self.bytes = self.bytes.saturating_add(cost);
            self.evict_to_budget();
            return self.index.contains_key(&key);
        }
        while self.bytes.saturating_add(cost) > self.budget {
            let Some((index, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_used)
            else {
                break;
            };
            self.remove_at(index);
            self.evictions += 1;
        }
        self.tick = self.tick.wrapping_add(1);
        let index = self.entries.len();
        self.index.insert(key.clone(), index);
        self.entries.push(CacheEntry {
            key,
            thumbnail,
            last_used: self.tick,
            cost,
        });
        self.bytes = self.bytes.saturating_add(cost);
        true
    }

    /// Drop every entry and release backing allocations when thumbnails are
    /// disabled or the quality mode changes.
    pub fn clear_and_shrink(&mut self) {
        self.entries = Vec::new();
        self.index = HashMap::new();
        self.bytes = 0;
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
        self.bytes = 0;
        self.shrink_spare_capacity();
    }
}

// ---------------- Optional persistent disk cache ----------------

const DISK_MAGIC: &[u8; 8] = b"RFTH1\0\0\0";
const DISK_HEADER: usize = 8 + 4 + 4 + 1 + 3;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Safe optional disk cache. Disabled by default; all I/O runs in the
/// thumbnail worker, never on the UI thread. It writes only regular files in
/// non-symlink directories and publishes via atomic rename of a fresh temp file.
pub struct DiskCache {
    root: Option<PathBuf>,
    max_bytes: u64,
    used: Option<u64>,
    writes: u64,
    hits: u64,
}

impl DiskCache {
    pub fn from_config(config: &ThumbConfig) -> Self {
        let root = if config.disk_cache {
            cache_base().map(|base| base.join("rfiles").join("thumbnails"))
        } else {
            None
        };
        Self {
            root,
            max_bytes: config.disk_cache_bytes_clamped(),
            used: None,
            writes: 0,
            hits: 0,
        }
    }

    #[cfg(test)]
    fn with_root(root: PathBuf, max_bytes: u64) -> Self {
        Self {
            root: Some(root),
            max_bytes,
            used: None,
            writes: 0,
            hits: 0,
        }
    }

    pub fn enabled(&self) -> bool {
        self.root.is_some() && self.max_bytes > 0
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    pub fn writes(&self) -> u64 {
        self.writes
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    fn base(&self) -> Option<&Path> {
        let root = self.root.as_ref()?;
        root.parent()?.parent()
    }

    fn existing_entry_path(&self, key: &ThumbKey) -> Option<PathBuf> {
        let base = self.base()?;
        let name = key.disk_name();
        let sub = &name[..2];
        let dir = check_chain_existing(base, &["rfiles", "thumbnails", sub])?;
        Some(dir.join(format!("{name}.rtn")))
    }

    pub fn read(&mut self, key: &ThumbKey) -> Option<Thumbnail> {
        let path = self.existing_entry_path(key)?;
        // Reject symlinks before opening; O_NOFOLLOW closes the race.
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return None;
        }
        if meta.len() > 512 * 1024 || meta.len() < DISK_HEADER as u64 {
            return None;
        }
        let mut file = open_cache_read(&path).ok()?;
        let mut header = [0u8; DISK_HEADER];
        file.read_exact(&mut header).ok()?;
        if &header[..8] != DISK_MAGIC {
            return None;
        }
        let width = u32::from_le_bytes(header[8..12].try_into().ok()?);
        let height = u32::from_le_bytes(header[12..16].try_into().ok()?);
        let format = match header[16] {
            0 => PixelFormat::Rgb565,
            1 => PixelFormat::Rgba8888,
            _ => return None,
        };
        if format != key.format
            || width == 0
            || height == 0
            || width > key.max_dim
            || height > key.max_dim
        {
            return None;
        }
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(format.bytes_per_pixel())?;
        if meta.len() != (DISK_HEADER + bytes) as u64 {
            return None;
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(bytes).ok()?;
        pixels.resize(bytes, 0);
        file.read_exact(&mut pixels).ok()?;
        let thumb = Thumbnail::from_pixels(width, height, format, pixels)?;
        self.hits += 1;
        Some(thumb)
    }

    pub fn write(&mut self, key: &ThumbKey, thumbnail: &Thumbnail) -> io::Result<()> {
        if self.root.is_none() {
            return Ok(());
        }
        let base = self
            .base()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "cache root"))?
            .to_path_buf();
        let name = key.disk_name();
        let sub = &name[..2];
        let dir = ensure_chain(&base, &["rfiles", "thumbnails", sub])?;
        let path = dir.join(format!("{name}.rtn"));
        let size = (DISK_HEADER + thumbnail.pixels().len()) as u64;
        if size > self.max_bytes {
            return Ok(());
        }
        self.make_room(size)?;
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".tmp-{}-{}", std::process::id(), counter));
        let result = (|| -> io::Result<()> {
            let mut file = open_cache_write(&tmp)?;
            if !file.metadata()?.is_file() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
            }
            let mut header = [0u8; DISK_HEADER];
            header[..8].copy_from_slice(DISK_MAGIC);
            header[8..12].copy_from_slice(&thumbnail.width().to_le_bytes());
            header[12..16].copy_from_slice(&thumbnail.height().to_le_bytes());
            header[16] = match thumbnail.format() {
                PixelFormat::Rgb565 => 0,
                PixelFormat::Rgba8888 => 1,
            };
            file.write_all(&header)?;
            file.write_all(thumbnail.pixels())?;
            file.flush()?;
            // Atomic publication: rename replaces the directory entry, never
            // follows a symlink target.
            fs::rename(&tmp, &path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
            return result;
        }
        self.writes += 1;
        if let Some(used) = self.used.as_mut() {
            *used = used.saturating_add(size);
        }
        self.evict_if_needed();
        Ok(())
    }

    fn make_room(&mut self, incoming: u64) -> io::Result<()> {
        if self.used.is_none() {
            self.rescan();
        }
        if self.used.unwrap_or(0).saturating_add(incoming) <= self.max_bytes {
            return Ok(());
        }
        let target = self
            .max_bytes
            .saturating_sub(incoming + self.max_bytes / 10);
        let mut files = Vec::new();
        if let Some(root) = &self.root {
            collect_files(root, &mut files);
        }
        files.sort_by_key(|file| file.1);
        let mut total = self.used.unwrap_or(0);
        for (path, _mtime_ns, size) in files {
            if total <= target {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
        self.used = Some(total);
        Ok(())
    }

    fn evict_if_needed(&mut self) {
        if self.used.unwrap_or(0) <= self.max_bytes {
            return;
        }
        let _ = self.make_room(0);
    }

    fn rescan(&mut self) {
        let mut files = Vec::new();
        if let Some(root) = &self.root {
            collect_files(root, &mut files);
        }
        self.used = Some(files.iter().map(|f| f.2).sum());
    }
}

fn cache_base() -> Option<PathBuf> {
    crate::sys::cache_home().filter(|path| path.is_absolute())
}

/// Create a directory component without ever following an existing symlink.
fn ensure_component_no_symlink(parent: &Path, name: &str) -> io::Result<PathBuf> {
    let dir = parent.join(name);
    match fs::symlink_metadata(&dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "cache directory is a symlink or not a directory",
                ));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(&dir)?;
            let meta = fs::symlink_metadata(&dir)?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "cache directory unsafe",
                ));
            }
        }
        Err(error) => return Err(error),
    }
    Ok(dir)
}

/// Create `base/names...` checking every component for symlinks. If `base`
/// itself does not exist yet it is created and verified as a real directory.
fn ensure_chain(base: &Path, names: &[&str]) -> io::Result<PathBuf> {
    match fs::symlink_metadata(base) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "unsafe cache base"));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(base)?;
            let meta = fs::symlink_metadata(base)?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "unsafe cache base"));
            }
        }
        Err(error) => return Err(error),
    }
    let mut current = base.to_path_buf();
    for name in names {
        current = ensure_component_no_symlink(&current, name)?;
    }
    Ok(current)
}

/// Validate an existing `base/names...` chain without creating anything.
fn check_chain_existing(base: &Path, names: &[&str]) -> Option<PathBuf> {
    let meta = fs::symlink_metadata(base).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return None;
    }
    let mut current = base.to_path_buf();
    for name in names {
        current.push(name);
        let meta = fs::symlink_metadata(&current).ok()?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return None;
        }
    }
    Some(current)
}

fn collect_files(dir: &Path, out: &mut Vec<(PathBuf, i128, u64)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files(&path, out);
        } else if meta.is_file() {
            let mtime_ns = crate::sys::modified_ns(&meta);
            out.push((path, mtime_ns, meta.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rthumb::config::{ThumbnailQuality, ThumbSpec};

    fn spec() -> ThumbSpec {
        ThumbnailQuality::Economy.spec()
    }

    fn key(index: u64) -> ThumbKey {
        ThumbKey::new(
            PathBuf::from(format!("/tmp/image-{index}.png")),
            1,
            index,
            100,
            2,
            3,
            spec(),
        )
    }

    fn make_thumb(value: u8) -> Thumbnail {
        let pixels = vec![value; 32 * 32 * 2];
        Thumbnail::from_pixels(32, 32, PixelFormat::Rgb565, pixels).unwrap()
    }

    #[test]
    fn lru_evicts_by_accounted_bytes_not_count() {
        let small = 32 * 32 * 2;
        let budget = small * 4 + 900;
        let mut cache = ThumbCache::new(budget);
        for i in 0..8 {
            assert!(cache.insert(key(i), make_thumb(i as u8)));
            assert!(cache.bytes() <= budget);
        }
        assert!(cache.len() < 8);
        assert!(cache.evictions() > 0);
        let first = key(0);
        if cache.get(&first).is_some() {
            cache.insert(key(99), make_thumb(1));
            assert!(cache.get(&first).is_some());
        }
        assert!(cache.bytes() <= cache.budget());
    }

    #[test]
    fn oversized_entry_is_rejected_and_budget_shrink_releases_memory() {
        let mut cache = ThumbCache::new(1 * 1024 * 1024);
        for i in 0..50 {
            cache.insert(key(i), make_thumb(i as u8));
        }
        assert!(cache.bytes() > 0);
        cache.set_budget(128 * 1024);
        assert!(cache.bytes() <= 128 * 1024);
        cache.set_budget(0);
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
        assert_eq!(cache.entries.capacity(), 0);
        assert!(!cache.insert(key(1), make_thumb(1)));
    }

    #[test]
    fn key_hash_changes_with_identity_and_config() {
        let base = key(1);
        let mut changed = base.clone();
        changed.mtime_nsec += 1;
        assert_ne!(base.stable_hash(), changed.stable_hash());
        let mut resized = base.clone();
        resized.max_dim = 128;
        assert_ne!(base.stable_hash(), resized.stable_hash());
        let mut other_format = base.clone();
        other_format.format = PixelFormat::Rgba8888;
        assert_ne!(base.stable_hash(), other_format.stable_hash());
        use std::os::unix::ffi::OsStringExt;
        let raw = ThumbKey::new(
            PathBuf::from(std::ffi::OsString::from_vec(vec![b'/', 0xff, 0xfe])),
            0,
            0,
            1,
            0,
            0,
            spec(),
        );
        assert!(raw.path.as_os_str().as_encoded_bytes().contains(&0xff));
        let mut uniq = raw.clone();
        uniq.path = PathBuf::from(std::ffi::OsString::from_vec(vec![b'/', 0xfe, 0xfe]));
        assert_ne!(raw.stable_hash(), uniq.stable_hash());
    }

    #[test]
    fn disk_cache_roundtrip_eviction_and_symlink_safety() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-rthumb-disk-test-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("rfiles").join("thumbnails");
        let mut cache = DiskCache::with_root(root.clone(), 16 * 1024);
        assert!(cache.enabled());

        let k = key(7);
        let t = make_thumb(42);
        cache.write(&k, &t).unwrap();
        let loaded = cache.read(&k).expect("disk cache hit");
        assert_eq!(loaded.pixels(), t.pixels());
        assert_eq!(loaded.width(), t.width());
        assert_eq!(cache.writes(), 1);
        assert_eq!(cache.hits(), 1);

        let name = k.disk_name();
        let path = root.join(&name[..2]).join(format!("{name}.rtn"));
        fs::write(&path, b"bad").unwrap();
        assert!(cache.read(&k).is_none());

        for i in 0..20 {
            cache.write(&key(100 + i), &make_thumb(i as u8)).unwrap();
        }
        let mut files = Vec::new();
        collect_files(&root, &mut files);
        let total: u64 = files.iter().map(|f| f.2).sum();
        assert!(total <= 16 * 1024);
        assert!(cache.writes() > 1);

        let other = base.join("other");
        fs::create_dir_all(&other).unwrap();
        let link_base = base.join("linkbase");
        fs::create_dir_all(&link_base).unwrap();
        std::os::unix::fs::symlink(&other, link_base.join("rfiles")).unwrap();
        let mut unsafe_cache =
            DiskCache::with_root(link_base.join("rfiles").join("thumbnails"), 16 * 1024);
        assert!(unsafe_cache.write(&key(8), &make_thumb(1)).is_err());
        assert!(fs::read_dir(&other).unwrap().next().is_none());

        let disabled = DiskCache::with_root(root, 0);
        assert!(!disabled.enabled());
        let _ = fs::remove_dir_all(&base);
    }
}
