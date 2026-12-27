//! Minimal Windows trash implementation compatible with rfiles Undo entries.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use super::{rename_no_replace, TrashEntry};
use super::uri::percent_encode;

pub(super) fn trash_with_data(
    paths: &[PathBuf],
    data: &Path,
) -> Result<(String, Vec<TrashEntry>), (PathBuf, String)> {
    let home_files = data.join("Trash/files");
    let home_info = data.join("Trash/info");
    let mut entries = Vec::with_capacity(paths.len());
    for path in paths {
        if fs::symlink_metadata(path).is_err() {
            return Err((path.clone(), "file no longer exists".into()));
        }
        let Some(name) = path.file_name() else {
            return Err((path.clone(), "invalid name".into()));
        };
        fs::create_dir_all(&home_files).map_err(|e| (home_files.clone(), e.to_string()))?;
        fs::create_dir_all(&home_info).map_err(|e| (home_info.clone(), e.to_string()))?;
        let encoded_path = percent_encode(crate::sys::os_bytes(path.as_os_str()));
        let now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let stamp = crate::format::modified(now);
        let deletion_date = format!("{}T00:00:00", stamp.as_str().replacen(' ', "T", 1));
        let content = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n");
        let mut counter = 0u32;
        loop {
            let mut candidate_name = name.to_os_string();
            if counter > 0 {
                candidate_name.push(format!(".{counter}"));
            }
            let candidate = home_files.join(&candidate_name);
            let info_path = home_info.join(format!(
                "{}.trashinfo",
                candidate.file_name().unwrap().to_string_lossy()
            ));
            if fs::symlink_metadata(&candidate).is_ok()
                || fs::symlink_metadata(&info_path).is_ok()
            {
                counter = counter.saturating_add(1);
                continue;
            }
            let mut file = match fs::OpenOptions::new().write(true).create_new(true).open(&info_path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    counter = counter.saturating_add(1);
                    continue;
                }
                Err(error) => return Err((info_path, error.to_string())),
            };
            if let Err(error) = file.write_all(content.as_bytes()) {
                let _ = fs::remove_file(&info_path);
                return Err((info_path, error.to_string()));
            }
            drop(file);
            match rename_no_replace(path, &candidate) {
                Ok(()) => {
                    entries.push(TrashEntry {
                        original: path.clone(),
                        trashed: candidate,
                        info: info_path,
                        info_content: content.clone(),
                    });
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let _ = fs::remove_file(&info_path);
                    counter = counter.saturating_add(1);
                }
                Err(error) => {
                    let _ = fs::remove_file(&info_path);
                    return Err((path.clone(), error.to_string()));
                }
            }
        }
    }
    Ok(("Moved to Trash".into(), entries))
}

pub(super) fn trash(paths: &[PathBuf]) -> Result<(String, Vec<TrashEntry>), (PathBuf, String)> {
    let data = crate::sys::data_home();
    trash_with_data(paths, &data)
}
