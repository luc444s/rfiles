use std::{ffi::OsString, fs, io, path::{Path, PathBuf}};

/// Object identity, not a content checksum. An inode can be reused after unlink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIdentity {
    pub device: u64,
    pub inode: u64,
    pub kind: u8,
    pub len: u64,
    pub mtime: i64,
    pub mtime_nsec: i64,
    pub ctime: i64,
    pub ctime_nsec: i64,
}

impl FileIdentity {
    pub fn at(path: &Path) -> io::Result<Self> {
        Ok(Self::from_metadata(&fs::symlink_metadata(path)?))
    }

    pub fn from_metadata(meta: &fs::Metadata) -> Self {
        let (device, inode, mtime, mtime_nsec) = crate::sys::metadata_identity(meta);
        let (ctime, ctime_nsec) = crate::sys::metadata_ctime(meta);
        Self {
            device,
            inode,
            kind: if meta.is_file() { 2 } else if meta.is_dir() { 1 } else { 3 },
            len: meta.len(),
            mtime,
            mtime_nsec,
            ctime,
            ctime_nsec,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileStamp {
    pub path: PathBuf,
    pub kind: u8,
    pub mode: u32,
    pub len: u64,
    pub mtime: i64,
    pub mtime_nsec: i64,
    pub ctime: i64,
    pub ctime_nsec: i64,
    pub dev: u64,
    pub ino: u64,
    pub symlink: Option<OsString>,
}

/// A metadata snapshot, not a cryptographic content verification.
pub(crate) fn snapshot_tree(root: &Path) -> io::Result<Vec<FileStamp>> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), PathBuf::new())];
    while let Some((path, relative)) = stack.pop() {
        let meta = fs::symlink_metadata(&path)?;
        let file_type = meta.file_type();
        let kind = if file_type.is_symlink() { 3 } else if file_type.is_dir() { 1 }
            else if file_type.is_file() { 2 } else { 4 };
        let symlink = if file_type.is_symlink() {
            Some(fs::read_link(&path)?.into_os_string())
        } else { None };
        let (dev, ino, mtime, mtime_nsec) = crate::sys::metadata_identity(&meta);
        let (ctime, ctime_nsec) = crate::sys::metadata_ctime(&meta);
        out.push(FileStamp {
            path: relative.clone(),
            kind,
            mode: crate::sys::mode_bits(&meta),
            len: meta.len(),
            mtime,
            mtime_nsec,
            ctime,
            ctime_nsec,
            dev,
            ino,
            symlink,
        });
        if file_type.is_dir() {
            let mut children = Vec::new();
            for child in fs::read_dir(&path)? {
                children.push(child?.file_name());
            }
            children.sort_by(|a, b| crate::sys::os_bytes(a).cmp(crate::sys::os_bytes(b)));
            for name in children.into_iter().rev() {
                stack.push((path.join(&name), relative.join(&name)));
            }
        }
    }
    out.sort_by(|a, b| crate::sys::os_bytes(a.path.as_os_str()).cmp(crate::sys::os_bytes(b.path.as_os_str())));
    Ok(out)
}

pub(crate) fn copy_matches_snapshot(target: &Path, expected: &[FileStamp]) -> bool {
    !expected.is_empty() && snapshot_tree(target).is_ok_and(|current| current == expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_replacement_not_content_equivalence() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-identity-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&base).unwrap();
        let path = base.join("item");
        fs::write(&path, b"same").unwrap();
        let first = FileIdentity::at(&path).unwrap();
        let replacement = base.join("replacement");
        fs::write(&replacement, b"same").unwrap();
        fs::rename(&replacement, &path).unwrap();
        assert_ne!(first, FileIdentity::at(&path).unwrap());
        fs::remove_dir_all(base).unwrap();
    }
}
