use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    os::unix::{ffi::{OsStrExt, OsStringExt}, fs::{MetadataExt, PermissionsExt}},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use super::{rename_no_replace, TrashEntry};
use super::uri::percent_encode;

fn unescape_mount_point(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let code = &bytes[i + 1..i + 4];
            let value = match code {
                b"040" => Some(b' '),
                b"011" => Some(b'\t'),
                b"012" => Some(b'\n'),
                b"134" => Some(b'\\'),
                _ => None,
            };
            if let Some(value) = value {
                out.push(value);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn mount_point_for(path: &Path) -> PathBuf {
    let resolved = path
        .parent()
        .and_then(|parent| fs::canonicalize(parent).ok())
        .and_then(|parent| path.file_name().map(|name| parent.join(name)))
        .unwrap_or_else(|| path.to_path_buf());
    let mut best = PathBuf::from("/");
    if let Ok(info) = fs::read("/proc/self/mountinfo") {
        let info = String::from_utf8_lossy(&info);
        for line in info.lines() {
            let mut fields = line.split_whitespace();
            let Some(_id) = fields.next() else { continue };
            let Some(_parent) = fields.next() else { continue };
            let Some(_dev) = fields.next() else { continue };
            let Some(_root) = fields.next() else { continue };
            let Some(mount) = fields.next() else { continue };
            let bytes = unescape_mount_point(mount.as_bytes());
            let candidate = PathBuf::from(OsString::from_vec(bytes));
            if resolved.starts_with(&candidate)
                && candidate.as_os_str().as_bytes().len() >= best.as_os_str().as_bytes().len()
            {
                best = candidate;
            }
        }
    }
    best
}

fn volume_trash_dir(path: &Path, uid: u32) -> io::Result<(PathBuf, Option<PathBuf>)> {
    let topdir = mount_point_for(path);
    let root_trash = topdir.join(".Trash");
    let shared = fs::symlink_metadata(&root_trash)
        .map(|meta| {
            meta.is_dir()
                && !meta.file_type().is_symlink()
                && meta.uid() == uid
                && meta.permissions().mode() & 0o1000 != 0
        })
        .unwrap_or(false);
    let base = if shared {
        root_trash.join(uid.to_string())
    } else {
        topdir.join(format!(".Trash-{uid}"))
    };
    let files = base.join("files");
    let info = base.join("info");
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    Ok((base, Some(topdir)))
}

pub(super) fn trash_with_data(
    paths: &[PathBuf],
    data: &Path,
) -> Result<(String, Vec<TrashEntry>), (PathBuf, String)> {
    // SAFETY: geteuid has no pointer arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    let home_files = data.join("Trash/files");
    let home_info = data.join("Trash/info");
    let mut entries = Vec::with_capacity(paths.len());
    for path in paths {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(_) => return Err((path.clone(), "file no longer exists".into())),
        };
        let Some(name) = path.file_name() else {
            return Err((path.clone(), "invalid name".into()));
        };
        fs::create_dir_all(&home_files).map_err(|e| (home_files.clone(), e.to_string()))?;
        fs::create_dir_all(&home_info).map_err(|e| (home_info.clone(), e.to_string()))?;
        let home_device = fs::symlink_metadata(&home_files)
            .map_err(|e| (home_files.clone(), e.to_string()))?
            .dev();
        let (files, info, relative_path) = if meta.dev() == home_device {
            (home_files.clone(), home_info.clone(), false)
        } else {
            let (base, _) = volume_trash_dir(path, uid)
                .map_err(|e| (path.clone(), e.to_string()))?;
            (base.join("files"), base.join("info"), true)
        };
        let encoded_path = if relative_path {
            percent_encode(path.strip_prefix(&mount_point_for(path)).unwrap_or(path).as_os_str().as_bytes())
        } else {
            percent_encode(path.as_os_str().as_bytes())
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs()).unwrap_or(0);
        let stamp = crate::format::modified(now);
        let deletion_date = format!("{}T00:00:00", stamp.as_str().replacen(' ', "T", 1));
        let content = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n");
        let mut counter = 0u32;
        loop {
            let mut candidate_name = name.to_os_string();
            if counter > 0 { candidate_name.push(format!(".{counter}")); }
            let candidate = files.join(&candidate_name);
            let info_path = info.join(format!(
                "{}.trashinfo", candidate.file_name().unwrap().to_string_lossy()
            ));
            if fs::symlink_metadata(&candidate).is_ok()
                || fs::symlink_metadata(&info_path).is_ok()
            {
                counter = counter.checked_add(1).ok_or_else(|| {
                    (path.clone(), "too many trash name collisions".to_string())
                })?;
                continue;
            }
            let mut file = match fs::OpenOptions::new().write(true).create_new(true).open(&info_path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    counter = counter.checked_add(1).ok_or_else(|| {
                        (path.clone(), "too many trash name collisions".to_string())
                    })?;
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
                        original: path.clone(), trashed: candidate,
                        info: info_path, info_content: content.clone(),
                    });
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let _ = fs::remove_file(&info_path);
                    counter = counter.checked_add(1).ok_or_else(|| {
                        (path.clone(), "too many trash name collisions".to_string())
                    })?;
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
    let home = std::env::var_os("HOME")
        .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"));
    trash_with_data(paths, &data)
}
