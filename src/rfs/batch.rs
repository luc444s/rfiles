use std::{fs, path::{Path, PathBuf}};
use super::{identity::{FileStamp, snapshot_tree}, operations::{copy_one, rename_no_replace}};

/// A batch is not a transaction. Completed items remain completed on failure.
pub struct BatchResult<T> {
    pub completed: Vec<T>,
    pub failed: Vec<(PathBuf, String)>,
    pub cancelled: bool,
}

impl<T> BatchResult<T> {
    pub fn new() -> Self {
        Self { completed: Vec::new(), failed: Vec::new(), cancelled: false }
    }
}

pub(crate) fn transfer_batch(paths: &[PathBuf], dest: &Path, cut: bool)
    -> BatchResult<((PathBuf, PathBuf), Vec<FileStamp>)> {
    let mut batch = BatchResult::new();
    if paths.is_empty() {
        batch.failed.push((dest.to_path_buf(), "nothing selected".into()));
        return batch;
    }
    if !dest.is_dir() {
        batch.failed.push((dest.to_path_buf(), "destination is not a directory".into()));
        return batch;
    }
    for src in paths {
        let item = (|| -> Result<_, (PathBuf, String)> {
            let name = src.file_name().ok_or_else(|| (src.clone(), "invalid source name".into()))?;
            let target = dest.join(name);
            if cut {
                if fs::symlink_metadata(src).is_ok_and(|meta| meta.is_dir())
                    && fs::canonicalize(dest).is_ok_and(|parent| parent.starts_with(src))
                {
                    return Err((src.clone(), "cannot move a folder into itself".into()));
                }
                rename_no_replace(src, &target).map_err(|error| {
                    (src.clone(), if error.raw_os_error() == Some(libc::EXDEV) {
                        "cross-filesystem moves require verified staging; source preserved".into()
                    } else { error.to_string() })
                })?;
            } else {
                copy_one(src, &target).map_err(|error| (src.clone(), error.to_string()))?;
            }
            let snapshot = if cut { Ok(Vec::new()) } else { snapshot_tree(&target) };
            Ok(((src.clone(), target), snapshot))
        })();
        match item {
            Ok((pair, snapshot)) => {
                match snapshot {
                    Ok(expected) => batch.completed.push((pair, expected)),
                    Err(error) => {
                        batch.failed.push((pair.1.clone(),
                            format!("copy completed but could not verify Undo: {error}")));
                        batch.completed.push((pair, Vec::new()));
                        break;
                    }
                }
            }
            Err(error) => {
                batch.failed.push(error);
                break;
            }
        }
    }
    batch
}
