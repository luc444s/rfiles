//! Conservative archive deletion for Undo on Windows.
use std::{fs, io, path::Path};
use super::identity::FileIdentity;

pub fn remove_archive_verified(path: &Path, expected: FileIdentity) -> io::Result<()> {
    if expected.kind != 2 {
        return Err(io::Error::new(io::ErrorKind::Other, "archive identity is not a file"));
    }
    let actual = FileIdentity::at(path)?;
    if actual != expected {
        return Err(io::Error::new(io::ErrorKind::Other, "archive changed; refusing to delete"));
    }
    fs::remove_file(path)
}
