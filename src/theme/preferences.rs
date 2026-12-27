use super::Theme;
use std::{fs, io, path::PathBuf};

fn preference_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("rfiles").join("theme"))
}

pub(super) fn load() -> Theme {
    preference_path()
        .and_then(|path| load_from(&path))
        .unwrap_or(Theme::Porcelain)
}

pub(super) fn save(theme: Theme) -> io::Result<()> {
    let path = preference_path().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "HOME or XDG_CONFIG_HOME is required",
        )
    })?;
    save_to(&path, theme)
}

fn load_from(path: &std::path::Path) -> Option<Theme> {
    fs::read_to_string(path)
        .ok()
        .and_then(|name| Theme::by_name(name.trim_end_matches('\n')))
}

fn save_to(path: &std::path::Path, theme: Theme) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    // A process-specific temporary file avoids partially written preferences.
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, format!("{}\n", theme.label()))?;
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_restore_theme_by_name() {
        let dir = std::env::temp_dir().join(format!("rfiles-theme-test-{}", std::process::id()));
        let path = dir.join("theme");
        for theme in Theme::ALL {
            save_to(&path, theme).unwrap();
            assert_eq!(load_from(&path), Some(theme));
        }
        fs::write(&path, "no longer available\n").unwrap();
        assert_eq!(load_from(&path), None);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
