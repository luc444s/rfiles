use crate::rthumb::cache::ThumbKey;
use super::{
    try_zeroed, Budget, DecodeError, MAX_INPUT_BYTES,
};
use std::{
    fs::File,
    io::Read,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Jpeg,
    Png,
    Gif,
    Bmp,
    WebP,
}

pub(super) fn sniff(data: &[u8]) -> Option<Kind> {
    if data.len() >= 3 && data[0] == 0xff && data[1] == 0xd8 && data[2] == 0xff {
        Some(Kind::Jpeg)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Kind::Png)
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some(Kind::Gif)
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some(Kind::WebP)
    } else if data.starts_with(b"BM") {
        Some(Kind::Bmp)
    } else {
        None
    }
}

#[cfg(unix)]
fn open_verified(path: &Path) -> std::io::Result<File> {
    use std::ffi::CString;
    use std::os::fd::FromRawFd;
    use std::os::unix::ffi::OsStrExt;
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "NUL in path"))?;
    // SAFETY: c_path is NUL-terminated; open returns an owned descriptor.
    let fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: fd ownership is transferred exactly once.
    Ok(unsafe { File::from_raw_fd(fd) })
}

#[cfg(not(unix))]
fn open_verified(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

pub(super) fn read_verified_file(
    path: &Path,
    key: &ThumbKey,
    budget: &mut Budget,
    cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, DecodeError> {
    let mut file = open_verified(path).map_err(|_| DecodeError::Io)?;
    let meta = file.metadata().map_err(|_| DecodeError::Io)?;
    if !meta.is_file() {
        return Err(DecodeError::Unsupported);
    }
    let (dev, ino, mtime, mtime_nsec) = crate::sys::metadata_identity(&meta);
    if dev != key.dev
        || ino != key.ino
        || meta.len() != key.size
        || mtime != key.mtime_sec
        || mtime_nsec != key.mtime_nsec
    {
        return Err(DecodeError::Changed);
    }
    if meta.len() > MAX_INPUT_BYTES as u64 {
        return Err(DecodeError::TooLarge);
    }
    let len = usize::try_from(meta.len()).map_err(|_| DecodeError::TooLarge)?;
    if len == 0 {
        return Err(DecodeError::Corrupt);
    }
    budget.charge(len)?;
    let mut data = try_zeroed(len)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(DecodeError::Cancelled);
    }
    file.read_exact(&mut data).map_err(|_| DecodeError::Changed)?;
    Ok(data)
}
