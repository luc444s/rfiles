//! Persistent last visited location for normal rfiles windows.
use std::{fs, io, path::PathBuf};

fn preference_path() -> Option<PathBuf> {
    Some(crate::sys::config_home()?.join("rfiles").join("last_location"))
}

pub(crate) fn load() -> Option<PathBuf> {
    let path = preference_path()?;
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let location = PathBuf::from(crate::sys::os_from_bytes(bytes));
    if crate::state::is_this_pc_path(&location) || location.is_dir() {
        Some(location)
    } else {
        None
    }
}

pub(crate) fn save(location: &std::path::Path) -> io::Result<()> {
    let path = preference_path().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "HOME or XDG_CONFIG_HOME is required",
        )
    })?;
    fs::create_dir_all(path.parent().unwrap())?;
    let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&temporary, location.as_os_str().as_encoded_bytes())?;
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}
