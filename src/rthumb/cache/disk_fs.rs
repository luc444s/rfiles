use std::{
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::atomic::AtomicU64,
};

#[cfg(unix)]
pub(super) fn open_cache_read(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
pub(super) fn open_cache_read(path: &Path) -> io::Result<std::fs::File> {
    OpenOptions::new().read(true).open(path)
}

#[cfg(unix)]
pub(super) fn open_cache_write(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}

#[cfg(not(unix))]
pub(super) fn open_cache_write(path: &Path) -> io::Result<std::fs::File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

// ---------------- Optional persistent disk cache ----------------

pub(super) const DISK_MAGIC: &[u8; 8] = b"RFTH1\0\0\0";
pub(super) const DISK_HEADER: usize = 8 + 4 + 4 + 1 + 3;

pub(super) static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) fn cache_base() -> Option<PathBuf> {
    crate::sys::cache_home().filter(|path| path.is_absolute())
}

/// Create a directory component without ever following an existing symlink.
pub(super) fn ensure_component_no_symlink(parent: &Path, name: &str) -> io::Result<PathBuf> {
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
pub(super) fn ensure_chain(base: &Path, names: &[&str]) -> io::Result<PathBuf> {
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
pub(super) fn check_chain_existing(base: &Path, names: &[&str]) -> Option<PathBuf> {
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

pub(super) fn collect_files(dir: &Path, out: &mut Vec<(PathBuf, i128, u64)>) {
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
