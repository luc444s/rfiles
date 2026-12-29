use super::*;

pub(super) fn new_folder(dir: &Path, name: &str) -> Result<String, (PathBuf, String)> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err((dir.join(name), "invalid folder name".into()));
    }
    let target = dir.join(name);
    if target.exists() || fs::symlink_metadata(&target).is_ok() {
        return Err((target, "a file or folder with that name already exists".into()));
    }
    fs::create_dir(&target).map_err(|e| (target.clone(), e.to_string()))?;
    Ok(format!("Created folder {name}"))
}

pub(super) fn new_file(dir: &Path, name: &str) -> Result<String, (PathBuf, String)> {
    if name.is_empty() || name == "." || name == ".." || name.contains('\0') || name.ends_with('/') {
        return Err((dir.join(name), "invalid file name".into()));
    }
    let target = dir.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err((target, "a file or folder with that name already exists".into()));
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| (target.clone(), error.to_string()))?;
    Ok(format!("Created file {name}"))
}

pub(super) fn rename_path(from: &Path, to: &Path) -> Result<String, (PathBuf, String)> {
    match rename_no_replace(from, to) {
        Ok(()) => Ok("Renamed".into()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err((to.to_path_buf(), "destination already exists".into()))
        }
        Err(error) => Err((from.to_path_buf(), error.to_string())),
    }
}

// Serializes destructive tasks inside this process, without a resident thread.
// External processes and scheduling order remain outside this guarantee.
static OPERATION_LOCK: Mutex<()> = Mutex::new(());

#[allow(dead_code)]
pub fn spawn_task(
    sender: Sender<TaskResult>,
    wake: crate::wake::WakeWriter,
    id: u64,
    task: Task,
) {
    spawn_task_with_progress(sender, wake, id, task, None);
}

pub fn spawn_task_with_progress(
    sender: Sender<TaskResult>,
    wake: crate::wake::WakeWriter,
    id: u64,
    task: Task,
    progress: Option<Sender<TaskProgress>>,
) {
    std::thread::spawn(move || {
        let _serial = OPERATION_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (result, undo) = match task {
            Task::NewFolder { dir, name } => {
                let path = dir.join(&name);
                let result = new_folder(&dir, &name);
                let undo = result.as_ref().ok().map(|_| UndoOp::NewFolder { path });
                (result, undo)
            }
            Task::NewFile { dir, name } => {
                let path = dir.join(&name);
                let result = new_file(&dir, &name);
                let undo = result.as_ref().ok().map(|_| UndoOp::NewFile { path });
                (result, undo)
            }
            Task::Rename { from, to } => {
                let result = rename_path(&from, &to);
                let undo = result.as_ref().ok().map(|_| UndoOp::Rename {
                    from: from.clone(),
                    to: to.clone(),
                });
                (result, undo)
            }
            Task::Transfer { paths, dest, cut } => {
                let batch = transfer_batch(&paths, &dest, cut);
                let undo = (!batch.completed.is_empty()).then(|| {
                    let (pairs, expected): (Vec<_>, Vec<_>) = batch.completed.into_iter().unzip();
                    UndoOp::Transfer { pairs, cut, expected }
                });
                let result = batch.failed.into_iter().next().map_or_else(
                    || Ok(if cut { "Moved".into() } else { "Copied".into() }),
                    Err,
                );
                let result = if batch.cancelled {
                    Err((dest, "transfer cancelled".into()))
                } else { result };
                (result, undo)
            }
            Task::Trash { paths } => {
                let outcome = trash(&paths);
                let undo = outcome.as_ref().ok().map(|(_, entries)| UndoOp::Trash {
                    entries: entries.clone(),
                });
                (outcome.map(|(message, _)| message), undo)
            }
            Task::DeletePermanent { paths } => {
                (super::permanent::delete_permanent(&paths, id, progress.as_ref(), Some(&wake)), None)
            }
            Task::Restore { paths } => (restore_from_trash(&paths), None),
            Task::Compress { dir, names, archive } => {
                let result = compress(&dir, &names, &archive);
                let undo = result.as_ref().ok().and_then(|_| {
                    crate::rfs::identity::FileIdentity::at(&archive).ok()
                        .map(|identity| UndoOp::Compress {
                            dir: dir.clone(), names: names.clone(),
                            archive: archive.clone(), identity,
                        })
                });
                (result, undo)
            }
            Task::Remove { paths } => {
                let mut result = Ok("Moved".into());
                for path in &paths {
                    match fs::symlink_metadata(path) {
                        Ok(_) => {
                            if let Err(error) = remove_path(path) {
                                result = Err((path.clone(), error.to_string()));
                                break;
                            }
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => {
                            result = Err((path.clone(), error.to_string()));
                            break;
                        }
                    }
                }
                (result, None)
            }
            Task::Undo { op } => (op.undo(), None),
            Task::ForceUndo { op } => (op.undo_forced(), None),
            Task::Redo { op } => {
                let result = op.redo();
                let refreshed = result.as_ref().ok().and_then(|_| match &op {
                    UndoOp::Compress { archive, .. } => {
                        crate::rfs::identity::FileIdentity::at(archive).ok()
                            .map(|identity| {
                                let mut updated = op.clone();
                                if let UndoOp::Compress { identity: slot, .. } = &mut updated {
                                    *slot = identity;
                                }
                                updated
                            })
                    }
                    UndoOp::Transfer { pairs, cut: false, .. } => {
                        let expected: Vec<_> = pairs.iter()
                            .map(|(_, target)| snapshot_tree(target).unwrap_or_default())
                            .collect();
                        let mut updated = op.clone();
                        if let UndoOp::Transfer { expected: slot, .. } = &mut updated {
                            *slot = expected;
                        }
                        Some(updated)
                    }
                    _ => None,
                });
                (result, refreshed)
            }
        };
        let _ = sender.send(TaskResult { id, result, undo });
        use std::io::Write;
        let _ = (&wake).write(&[1]);
    });
}

pub fn spawn_properties(
    sender: Sender<PropertyResult>,
    wake: crate::wake::WakeWriter,
    id: u64,
    path: PathBuf,
) {
    std::thread::spawn(move || {
        let (title, lines, error) = properties(&path);
        let _ = sender.send(PropertyResult { id, title, lines, error });
        use std::io::Write;
        let _ = (&wake).write(&[1]);
    });
}
