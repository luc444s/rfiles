use super::*;
use super::permanent::trash_info_for;
use super::uri::percent_decode;

fn mount_point_for_trash(files_dir: &Path) -> Option<PathBuf> {
    let base = files_dir.parent()?;
    let name = base.file_name()?.to_str()?;
    if name == "Trash" {
        return None;
    }
    if name.starts_with(".Trash-") {
        return base.parent().map(Path::to_path_buf);
    }
    if base.parent().and_then(Path::file_name).is_some_and(|parent| parent == ".Trash") {
        return base.parent()?.parent().map(Path::to_path_buf);
    }
    None
}

fn original_path(files_dir: &Path, content: &str) -> Option<PathBuf> {
    let encoded = content
        .lines()
        .find_map(|line| line.strip_prefix("Path="))?
        .as_bytes();
    let decoded = percent_decode(encoded)?;
    if decoded.first() == Some(&b'/') {
        return Some(PathBuf::from(crate::sys::os_from_bytes(decoded)));
    }
    let mount = mount_point_for_trash(files_dir)?;
    let relative = PathBuf::from(crate::sys::os_from_bytes(decoded));
    Some(mount.join(relative))
}

pub(super) fn restore_from_trash(paths: &[PathBuf]) -> Result<String, (PathBuf, String)> {
    if paths.is_empty() {
        return Err((PathBuf::new(), "nothing selected".into()));
    }
    for path in paths {
        let info = trash_info_for(path)
            .ok_or_else(|| (path.clone(), "not a trash entry".into()))?;
        let content = fs::read_to_string(&info)
            .map_err(|error| (info.clone(), error.to_string()))?;
        let files_dir = path
            .parent()
            .ok_or_else(|| (path.clone(), "invalid trash entry".into()))?;
        let target = original_path(files_dir, &content)
            .ok_or_else(|| (info.clone(), "invalid trash info".into()))?;
        if let Some(parent) = target.parent() {
            if !parent.is_dir() {
                return Err((
                    parent.to_path_buf(),
                    "original folder no longer exists".into(),
                ));
            }
        }
        if fs::symlink_metadata(&target).is_ok() {
            return Err((target, "destination already exists".into()));
        }
        if fs::symlink_metadata(path).is_err() {
            return Err((path.clone(), "file no longer exists".into()));
        }
        match rename_no_replace(path, &target) {
            Ok(()) => {
                let _ = fs::remove_file(&info);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err((target, "destination already exists".into()));
            }
            Err(error) if crate::sys::is_cross_device(&error) => {
                return Err((
                    path.clone(),
                    "cross-filesystem restore is not supported; entry preserved".into(),
                ));
            }
            Err(error) => return Err((path.clone(), error.to_string())),
        }
    }
    Ok("Restored".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::uri::percent_encode;
    use std::fs;

    #[test]
    fn restores_from_home_trash_and_removes_info() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-restore-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let original = base.join("original folder").join("file name.txt");
        let files = base.join("Trash/files");
        let info = base.join("Trash/info");
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::create_dir_all(&files).unwrap();
        fs::create_dir_all(&info).unwrap();
        let trashed = files.join("file name.txt");
        fs::write(&trashed, b"hello").unwrap();
        let content = format!(
            "[Trash Info]\nPath={}\nDeletionDate=2026-01-01T00:00:00\n",
            percent_encode(original.as_os_str().as_encoded_bytes())
        );
        fs::write(info.join("file name.txt.trashinfo"), content).unwrap();
        assert_eq!(restore_from_trash(&[trashed.clone()]).unwrap(), "Restored");
        assert_eq!(fs::read(&original).unwrap(), b"hello");
        assert!(!trashed.exists());
        assert!(!info.join("file name.txt.trashinfo").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn refuses_restore_when_destination_exists() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-restore-conflict-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let original = base.join("original.txt");
        let files = base.join("Trash/files");
        let info = base.join("Trash/info");
        fs::create_dir_all(&files).unwrap();
        fs::create_dir_all(&info).unwrap();
        fs::write(&original, b"existing").unwrap();
        let trashed = files.join("original.txt");
        fs::write(&trashed, b"trashed").unwrap();
        let content = format!(
            "[Trash Info]\nPath={}\nDeletionDate=2026-01-01T00:00:00\n",
            percent_encode(original.as_os_str().as_encoded_bytes())
        );
        fs::write(info.join("original.txt.trashinfo"), content).unwrap();
        let error = restore_from_trash(&[trashed.clone()]).unwrap_err();
        assert_eq!(error.1, "destination already exists");
        assert!(trashed.exists());
        assert_eq!(fs::read(&original).unwrap(), b"existing");
        fs::remove_dir_all(base).unwrap();
    }
}
