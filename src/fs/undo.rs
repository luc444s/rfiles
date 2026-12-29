use super::*;

pub(super) fn remove_path(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn move_path_exact(from: &Path, to: &Path) -> Result<(), (PathBuf, String)> {
    if fs::symlink_metadata(from).is_err() {
        return Err((from.to_path_buf(), "source no longer exists".into()));
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err((to.to_path_buf(), "destination already exists".into()));
    }
    if let Some(parent) = to.parent() {
        if !parent.is_dir() {
            return Err((parent.to_path_buf(), "destination folder no longer exists".into()));
        }
    }
    match rename_no_replace(from, to) {
        Ok(()) => Ok(()),
        Err(error) if crate::sys::is_cross_device(&error) => Err((
            from.to_path_buf(),
            "cross-filesystem moves require verified staging; source preserved".into(),
        )),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err((to.to_path_buf(), "destination already exists".into()))
        }
        Err(error) => Err((from.to_path_buf(), error.to_string())),
    }
}

impl UndoOp {
    pub fn undo(&self) -> Result<String, (PathBuf, String)> {
        self.undo_impl(false)
    }

    /// Undo after explicit confirmation of deletion of an edited copy.
    pub fn undo_forced(&self) -> Result<String, (PathBuf, String)> {
        self.undo_impl(true)
    }

    fn undo_impl(&self, force_copy_delete: bool) -> Result<String, (PathBuf, String)> {
        match self {
            UndoOp::NewFolder { path } => {
                if fs::symlink_metadata(path).is_err() {
                    return Err((path.clone(), "folder no longer exists".into()));
                }
                if fs::read_dir(path)
                    .map(|mut entries| entries.next().is_some())
                    .unwrap_or(false)
                {
                    return Err((path.clone(), "folder is not empty".into()));
                }
                fs::remove_dir(path).map_err(|error| (path.clone(), error.to_string()))?;
                Ok("Undid New Folder".into())
            }
            UndoOp::NewFile { path } => {
                let meta = fs::symlink_metadata(path)
                    .map_err(|_| (path.clone(), "file no longer exists".into()))?;
                if !meta.is_file() || meta.len() != 0 {
                    return Err((path.clone(), "file is not empty".into()));
                }
                fs::remove_file(path).map_err(|error| (path.clone(), error.to_string()))?;
                Ok("Undid New File".into())
            }
            UndoOp::Rename { from, to } => {
                rename_path(to, from)?;
                Ok("Undid Rename".into())
            }
            UndoOp::Transfer { pairs, cut, expected } => {
                if *cut {
                    for (source, target) in pairs.iter().rev() {
                        move_path_exact(target, source)?;
                    }
                    Ok("Undid Move".into())
                } else {
                    for (index, (_, target)) in pairs.iter().enumerate().rev() {
                        match fs::symlink_metadata(target) {
                            Ok(_) => {
                                if !force_copy_delete {
                                    let snapshot = expected.get(index).map_or(&[][..], Vec::as_slice);
                                    if !copy_matches_snapshot(target, snapshot) {
                                        return Err((
                                            target.clone(),
                                            format!("{CONFIRM_DELETE_PREFIX}{}", target.display()),
                                        ));
                                    }
                                }
                                remove_path(target)
                                    .map_err(|error| (target.clone(), error.to_string()))?;
                            }
                            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                            Err(error) => return Err((target.clone(), error.to_string())),
                        }
                    }
                    Ok("Undid Copy".into())
                }
            }
            UndoOp::Trash { entries } => {
                for entry in entries.iter().rev() {
                    move_path_exact(&entry.trashed, &entry.original)?;
                    let _ = fs::remove_file(&entry.info);
                }
                Ok("Undid Move to Trash".into())
            }
            UndoOp::Compress { archive, identity, .. } => {
                crate::rfs::history::remove_archive_verified(archive, *identity)
                    .map_err(|error| (archive.clone(), error.to_string()))?;
                Ok("Undid Compress".into())
            }
        }
    }

    pub fn redo(&self) -> Result<String, (PathBuf, String)> {
        match self {
            UndoOp::NewFolder { path } => {
                if fs::symlink_metadata(path).is_ok() {
                    return Err((path.clone(), "destination already exists".into()));
                }
                fs::create_dir(path).map_err(|error| (path.clone(), error.to_string()))?;
                Ok("Redid New Folder".into())
            }
            UndoOp::NewFile { path } => {
                if fs::symlink_metadata(path).is_ok() {
                    return Err((path.clone(), "destination already exists".into()));
                }
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|error| (path.clone(), error.to_string()))?;
                Ok("Redid New File".into())
            }
            UndoOp::Rename { from, to } => {
                rename_path(from, to)?;
                Ok("Redid Rename".into())
            }
            UndoOp::Transfer { pairs, cut, .. } => {
                if *cut {
                    for (source, target) in pairs {
                        move_path_exact(source, target)?;
                    }
                    Ok("Redid Move".into())
                } else {
                    for (source, target) in pairs {
                        if fs::symlink_metadata(target).is_ok() {
                            return Err((target.clone(), "destination already exists".into()));
                        }
                        copy_one(source, target)
                            .map_err(|error| (source.clone(), error.to_string()))?;
                    }
                    Ok("Redid Copy".into())
                }
            }
            UndoOp::Trash { entries } => {
                for entry in entries {
                    if fs::symlink_metadata(&entry.original).is_err() {
                        return Err((entry.original.clone(), "file no longer exists".into()));
                    }
                    if fs::symlink_metadata(&entry.trashed).is_ok() {
                        return Err((entry.trashed.clone(), "trash target already exists".into()));
                    }
                    if let Some(parent) = entry.trashed.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|error| (parent.to_path_buf(), error.to_string()))?;
                    }
                    if let Some(parent) = entry.info.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|error| (parent.to_path_buf(), error.to_string()))?;
                    }
                    fs::write(&entry.info, entry.info_content.as_bytes())
                        .map_err(|error| (entry.info.clone(), error.to_string()))?;
                    if let Err(error) = move_path_exact(&entry.original, &entry.trashed) {
                        let _ = fs::remove_file(&entry.info);
                        return Err(error);
                    }
                }
                Ok("Redid Move to Trash".into())
            }
            UndoOp::Compress { dir, names, archive, .. } => {
                compress(dir, names, archive)?;
                Ok("Redid Compress".into())
            }
        }
    }
}

pub(super) fn compress(dir: &Path, names: &[OsString], archive: &Path)
    -> Result<String, (PathBuf, String)> {
    if names.is_empty() {
        return Err((archive.to_path_buf(), "nothing selected".into()));
    }
    let output_file = fs::OpenOptions::new().write(true).create_new(true).open(archive)
        .map_err(|e| (archive.to_path_buf(), e.to_string()))?;
    let output = Command::new("tar")
        .current_dir(dir)
        .arg("-czf")
        .arg("-")
        .arg("--")
        .args(names)
        .stdin(Stdio::null())
        .stdout(Stdio::from(output_file))
        .output()
        .map_err(|e| (archive.to_path_buf(), format!("cannot run tar: {e}")))?;
    if !output.status.success() {
        return Err((
            archive.to_path_buf(),
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    Ok(format!(
        "Created {}",
        archive.file_name().unwrap_or_default().to_string_lossy()
    ))
}
