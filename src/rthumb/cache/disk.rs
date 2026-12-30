use crate::rthumb::config::ThumbConfig;
use super::disk_fs::{
    cache_base, check_chain_existing, collect_files, ensure_chain, open_cache_read,
    open_cache_write, DISK_HEADER, DISK_MAGIC, TEMP_COUNTER,
};
use crate::rthumb::format::{PixelFormat, Thumbnail};
use super::key::ThumbKey;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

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
    pub(super) fn with_root(root: PathBuf, max_bytes: u64) -> Self {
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
