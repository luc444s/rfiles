//! Conservative Linux archive removal for Undo. The source and quarantine
//! directories are held open so renaming a parent pathname cannot redirect
//! the move or unlink. The quarantine is mode 0700.
use std::{
    ffi::CString,
    fs::{self, File},
    io,
    os::{fd::{AsRawFd, FromRawFd}, unix::{ffi::OsStrExt, fs::OpenOptionsExt}},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};
use super::identity::FileIdentity;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn name(path: &Path) -> io::Result<CString> {
    CString::new(path.file_name().ok_or_else(||
        io::Error::new(io::ErrorKind::InvalidInput, "missing file name")
    )?.as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in file name"))
}

fn open_at(dir: &File, name: &CString, flags: i32) -> io::Result<File> {
    // SAFETY: name is NUL-terminated and dir stays open through the syscall.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags | libc::O_CLOEXEC, 0) };
    if fd < 0 { Err(io::Error::last_os_error()) }
    else {
        // SAFETY: openat returned a fresh owned descriptor.
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

fn rename_between(from: &File, source: &CString, to: &File, target: &CString) -> io::Result<()> {
    // SAFETY: both directory FDs and CString buffers are live for the call.
    if unsafe { libc::renameat2(from.as_raw_fd(), source.as_ptr(), to.as_raw_fd(),
        target.as_ptr(), libc::RENAME_NOREPLACE) } == 0 { Ok(()) }
    else { Err(io::Error::last_os_error()) }
}

pub fn remove_archive_verified(path: &Path, expected: FileIdentity) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing parent"))?;
    let dir = fs::OpenOptions::new().read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(parent)?;
    let original = name(path)?;
    let source = open_at(&dir, &original, libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK)?;
    if FileIdentity::from_metadata(&source.metadata()?) != expected || expected.kind != 2 {
        return Err(io::Error::new(io::ErrorKind::Other, "archive changed; refusing to delete"));
    }
    let quarantine_name = loop {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = CString::new(format!(".rfiles-undo-{}-{id}", std::process::id())).unwrap();
        // SAFETY: directory FD and CString are live; mkdirat creates 0700 from inception.
        if unsafe { libc::mkdirat(dir.as_raw_fd(), candidate.as_ptr(), 0o700) } == 0 {
            break candidate;
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::AlreadyExists { return Err(error); }
    };
    let quarantine = open_at(&dir, &quarantine_name, libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW)?;
    let target = CString::new("archive").unwrap();
    if let Err(error) = rename_between(&dir, &original, &quarantine, &target) {
        // SAFETY: we created this empty directory and still hold its parent FD.
        let _ = unsafe { libc::unlinkat(dir.as_raw_fd(), quarantine_name.as_ptr(), libc::AT_REMOVEDIR) };
        return Err(error);
    }
    let actual = open_at(&quarantine, &target, libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .and_then(|file| file.metadata()).map(|meta| FileIdentity::from_metadata(&meta));
    // A rename may update ctime; compare stable identity, size and mtime.
    let matches = actual.is_ok_and(|now|
        now.device == expected.device && now.inode == expected.inode &&
        now.kind == expected.kind && now.len == expected.len &&
        now.mtime == expected.mtime && now.mtime_nsec == expected.mtime_nsec);
    if !matches {
        let restore = rename_between(&quarantine, &target, &dir, &original);
        if restore.is_ok() {
            // SAFETY: quarantine is empty after restoring the object.
            let _ = unsafe { libc::unlinkat(dir.as_raw_fd(), quarantine_name.as_ptr(), libc::AT_REMOVEDIR) };
        }
        return Err(io::Error::new(io::ErrorKind::Other,
            format!("archive changed during Undo; retained at {} ({restore:?})",
                parent.join(quarantine_name.to_string_lossy().as_ref()).display())));
    }
    // SAFETY: target lives in the private directory FD we created, not a
    // pathname resolved anew through a replaceable parent.
    if unsafe { libc::unlinkat(quarantine.as_raw_fd(), target.as_ptr(), 0) } != 0 {
        return Err(io::Error::new(io::ErrorKind::Other,
            format!("could not remove archive; retained in {}: {}",
                parent.join(quarantine_name.to_string_lossy().as_ref()).display(),
                io::Error::last_os_error())));
    }
    // SAFETY: archive was removed; best-effort deletion of our empty directory.
    let _ = unsafe { libc::unlinkat(dir.as_raw_fd(), quarantine_name.as_ptr(), libc::AT_REMOVEDIR) };
    Ok(())
}
