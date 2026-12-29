//! Same small per-setting file format as the existing rfiles preferences.
use std::{fs, io, path::PathBuf};

fn path() -> Option<PathBuf> {
    Some(crate::sys::config_home()?.join("rfiles").join("vim"))
}

pub(crate) fn load() -> bool {
    path()
        .is_some_and(|path| load_from(&path))
}

pub(crate) fn save(enabled: bool) -> io::Result<()> {
    let path = path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No config home"))?;
    save_to(&path, enabled)
}

fn load_from(path: &std::path::Path) -> bool {
    fs::read_to_string(path)
        .ok()
        .is_some_and(|value| matches!(value.trim(), "hybrid" | "1"))
}

fn save_to(path: &std::path::Path, enabled: bool) -> io::Result<()> {
    fs::create_dir_all(path.parent().expect("vim preference has a parent"))?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, if enabled { "hybrid\n" } else { "off\n" })?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(temp);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_roundtrip() {
        let base = std::env::temp_dir().join(format!("rfiles-vim-pref-{}", std::process::id()));
        let path = base.join("vim");
        save_to(&path, true).unwrap();
        assert!(load_from(&path));
        save_to(&path, false).unwrap();
        assert!(!load_from(&path));
        fs::remove_file(path).unwrap();
        fs::remove_dir(base).unwrap();
    }
}
