use std::{ffi::CString, io, os::unix::ffi::OsStrExt, path::Path};

/// Rename without replacing the destination. Unsupported filesystems fail closed.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let from = CString::new(from.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "source contains NUL"))?;
    let to = CString::new(to.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "destination contains NUL"))?;
    // SAFETY: CString owns both NUL-terminated buffers for the duration of the syscall.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if matches!(
        error.raw_os_error(),
        Some(libc::ENOSYS | libc::EINVAL | libc::EOPNOTSUPP)
    ) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "filesystem cannot guarantee rename without replacement",
        ));
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn concurrent_rename_preserves_loser_and_winner() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-rename-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&base).unwrap();
        let left = base.join("left");
        let right = base.join("right");
        let dest = base.join("dest");
        fs::write(&left, b"left").unwrap();
        fs::write(&right, b"right").unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let handles: Vec<_> = [left.clone(), right.clone()]
            .into_iter()
            .map(|source| {
                let dest = dest.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    rename_no_replace(&source, &dest)
                })
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            results.iter().filter(|r| r.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::AlreadyExists)).count(),
            1
        );
        let winner = fs::read(&dest).unwrap();
        assert!(winner == b"left" || winner == b"right");
        assert_eq!(fs::read(if winner == b"left" { right } else { left }).unwrap(),
            if winner == b"left" { b"right".as_slice() } else { b"left".as_slice() });
        fs::remove_dir_all(base).unwrap();
    }
}
