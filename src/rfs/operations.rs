use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

use super::identity::snapshot_tree;

pub fn rename_no_replace(source: &Path, destination: &Path) -> io::Result<()> {
    super::platform::rename_no_replace(source, destination)
}

fn open_copy_source(src: &Path) -> io::Result<fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(src)
    }
    #[cfg(not(unix))]
    {
        fs::File::open(src)
    }
}

fn copy_permissions(meta: &fs::Metadata, dst: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dst, fs::Permissions::from_mode(meta.permissions().mode()))
    }
    #[cfg(not(unix))]
    {
        let _ = (meta, dst);
        Ok(())
    }
}

fn copy_file_exclusive(src: &Path, dst: &Path) -> io::Result<()> {
    let mut source = open_copy_source(src)?;
    let mut target = fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = source.read(&mut buffer)?;
        if read == 0 { break; }
        target.write_all(&buffer[..read])?;
    }
    Ok(())
}

fn copy_into_unpublished(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        let target = fs::read_link(src)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, dst)?;
        #[cfg(not(unix))]
        {
            let is_dir = fs::metadata(src).map(|m| m.is_dir()).unwrap_or(false);
            if is_dir {
                std::os::windows::fs::symlink_dir(target, dst)?;
            } else {
                std::os::windows::fs::symlink_file(target, dst)?;
            }
        }
    } else if meta.is_dir() {
        fs::create_dir(dst)?;
        for item in fs::read_dir(src)? {
            let item = item?;
            copy_into_unpublished(&item.path(), &dst.join(item.file_name()))?;
        }
        copy_permissions(&meta, dst)?;
    } else if meta.is_file() {
        copy_file_exclusive(src, dst)?;
        copy_permissions(&meta, dst)?;
    } else {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "unsupported file type"));
    }
    Ok(())
}

static STAGE_ID: AtomicU64 = AtomicU64::new(0);

/// Copy into a private-to-this-operation staging name, publish only on success.
/// On error the stage is retained (never delete an unverified pathname).
pub fn copy_one(src: &Path, dst: &Path) -> io::Result<()> {
    copy_one_with_hook(src, dst, || {})
}

fn copy_one_with_hook(src: &Path, dst: &Path, before_verification: impl FnOnce()) -> io::Result<()> {
    let parent = dst.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "destination has no parent"))?;
    // Early rejection only; rename_no_replace remains the authoritative check.
    match fs::symlink_metadata(dst) {
        Ok(_) => return Err(io::Error::new(io::ErrorKind::AlreadyExists, "destination already exists")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let before = snapshot_tree(src)?;
    let canonical_parent = fs::canonicalize(parent)?;
    if fs::symlink_metadata(src)?.is_dir() {
        let canonical_source = fs::canonicalize(src)?;
        if canonical_parent.starts_with(&canonical_source) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "cannot copy a folder into itself"));
        }
    }
    let stage = loop {
        let id = STAGE_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".rfiles-stage-{}-{id}", std::process::id()));
        match fs::symlink_metadata(&candidate) {
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        match copy_into_unpublished(src, &candidate) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(&candidate).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) => continue,
            Err(error) => return Err(io::Error::new(error.kind(), format!("{error}; staged data retained at {}", candidate.display()))),
            Ok(()) => break candidate,
        }
    };
    before_verification();
    let after = snapshot_tree(src).map_err(|error|
        io::Error::new(error.kind(), format!("{error}; staged data retained at {}", stage.display()))
    )?;
    if after != before {
        return Err(io::Error::new(io::ErrorKind::Other, format!("source changed while copying; staged data retained at {}", stage.display())));
    }
    rename_no_replace(&stage, dst).map_err(|error|
        io::Error::new(error.kind(), format!("{error}; staged data retained at {}", stage.display()))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_source_is_not_published() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-source-change-{}-{:?}", std::process::id(), std::thread::current().id()
        ));
        fs::create_dir(&base).unwrap();
        let source = base.join("source");
        let target = base.join("target");
        fs::write(&source, b"before").unwrap();
        let error = copy_one_with_hook(&source, &target, ||
            fs::write(&source, b"after-modification").unwrap()).unwrap_err();
        assert!(error.to_string().contains("source changed"));
        assert!(!target.exists());
        assert_eq!(fs::read(&source).unwrap(), b"after-modification");
        fs::remove_dir_all(base).unwrap();
    }
}
