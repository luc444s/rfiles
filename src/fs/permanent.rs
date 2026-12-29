use super::*;
use crate::wake::WakeWriter;
use std::{
    ffi::OsStr,
    io::Write as _,
    sync::mpsc::Sender,
};

pub(super) fn trash_info_for(path: &Path) -> Option<PathBuf> {
    if !is_in_trash(path) {
        return None;
    }
    let parent = path.parent()?;
    if parent.file_name() != Some(OsStr::new("files")) {
        return None;
    }
    let name = path.file_name()?;
    Some(
        parent
            .parent()?
            .join("info")
            .join(format!("{}.trashinfo", name.to_string_lossy())),
    )
}

pub fn is_in_trash(path: &Path) -> bool {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    if path.starts_with(data.join("Trash/files")) {
        return true;
    }
    let mut current = Some(path);
    while let Some(part) = current {
        if part.file_name() == Some(OsStr::new("files")) {
            if let Some(base) = part.parent() {
                let base_name = base.file_name();
                if base_name == Some(OsStr::new("Trash"))
                    || base_name
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with(".Trash"))
                    || base
                        .parent()
                        .and_then(Path::file_name)
                        .is_some_and(|name| name == ".Trash")
                {
                    return true;
                }
            }
        }
        current = part.parent();
    }
    false
}

fn count_tree(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() && !meta.file_type().is_symlink() {
        let mut total = 1u64;
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                total = total.saturating_add(count_tree(&entry.path()));
            }
        }
        total
    } else {
        1
    }
}

struct DeleteProgress<'a> {
    id: u64,
    sender: Option<&'a Sender<TaskProgress>>,
    wake: Option<&'a WakeWriter>,
    current: u64,
    total: u64,
    last_sent: u64,
}

impl DeleteProgress<'_> {
    fn send(&self) {
        if let Some(sender) = self.sender {
            let _ = sender.send(TaskProgress {
                id: self.id,
                current: self.current,
                total: self.total,
            });
            if let Some(wake) = self.wake {
                let mut target = wake;
                let _ = target.write(&[1]);
            }
        }
    }

    fn step(&mut self) {
        self.current = self.current.saturating_add(1);
        let stride = (self.total / 100).max(1);
        if self.current >= self.total || self.current.saturating_sub(self.last_sent) >= stride {
            self.last_sent = self.current;
            self.send();
        }
    }
}

fn delete_tree(path: &Path, progress: &mut DeleteProgress<'_>) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            delete_tree(&entry.path(), progress)?;
        }
        fs::remove_dir(path)?;
    } else {
        fs::remove_file(path)?;
    }
    progress.step();
    Ok(())
}

pub(super) fn delete_permanent(
    paths: &[PathBuf],
    id: u64,
    sender: Option<&Sender<TaskProgress>>,
    wake: Option<&WakeWriter>,
) -> Result<String, (PathBuf, String)> {
    let total = paths.iter().map(|path| count_tree(path)).sum::<u64>();
    let mut progress = DeleteProgress {
        id,
        sender,
        wake,
        current: 0,
        total,
        last_sent: 0,
    };
    progress.send();
    let mut deleted = 0u64;
    for path in paths {
        match fs::symlink_metadata(path) {
            Ok(_) => {
                let info = trash_info_for(path);
                delete_tree(path, &mut progress)
                    .map_err(|error| (path.clone(), error.to_string()))?;
                if let Some(info) = info {
                    match fs::remove_file(&info) {
                        Ok(()) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => return Err((info, error.to_string())),
                    }
                }
                deleted += 1;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err((path.clone(), error.to_string())),
        }
    }
    progress.current = progress.total;
    progress.send();
    if deleted == 0 {
        let path = paths.first().cloned().unwrap_or_default();
        return Err((path, "file no longer exists".into()));
    }
    Ok("Deleted permanently".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn permanent_delete_removes_trash_entry_and_info() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-permanent-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let files = base.join("Trash/files");
        let info = base.join("Trash/info");
        fs::create_dir_all(files.join("folder/nested")).unwrap();
        fs::create_dir_all(&info).unwrap();
        fs::write(files.join("folder/nested/file.txt"), b"data").unwrap();
        fs::write(info.join("folder.trashinfo"), b"info").unwrap();
        let entry = files.join("folder");
        assert!(is_in_trash(&entry));
        let (tx, rx) = std::sync::mpsc::channel();
        let result = delete_permanent(&[entry.clone()], 7, Some(&tx), None).unwrap();
        assert_eq!(result, "Deleted permanently");
        assert!(!entry.exists());
        assert!(!info.join("folder.trashinfo").exists());
        let updates: Vec<_> = rx.try_iter().collect();
        assert!(updates.iter().any(|p| p.id == 7 && p.total == 3));
        assert_eq!(updates.last().unwrap().current, updates.last().unwrap().total);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn permanent_delete_keeps_outside_info_and_reports_missing() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-permanent-missing-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let path = base.join("outside.txt");
        fs::write(&path, b"x").unwrap();
        assert!(!is_in_trash(&path));
        delete_permanent(std::slice::from_ref(&path), 1, None, None).unwrap();
        assert!(!path.exists());
        let missing = base.join("missing.txt");
        let error = delete_permanent(&[missing], 2, None, None).unwrap_err();
        assert!(error.1.contains("no longer exists"));
        fs::remove_dir_all(base).unwrap();
    }
}
