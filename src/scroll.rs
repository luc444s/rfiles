//! Persistent scroll speed (logical pixels moved per wheel notch).
use std::{fs, io, path::PathBuf};

pub(crate) const MIN_SPEED: u32 = 8;
pub(crate) const MAX_SPEED: u32 = 96;
pub(crate) const STEP: u32 = 4;
pub(crate) const DEFAULT_SPEED: u32 = 24;

pub(crate) fn clamp_speed(speed: u32) -> u32 {
    speed.clamp(MIN_SPEED, MAX_SPEED)
}

pub(crate) fn load_preference() -> u32 {
    preference_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse::<u32>().ok())
        .map(clamp_speed)
        .unwrap_or(DEFAULT_SPEED)
}

pub(crate) fn save_preference(speed: u32) -> io::Result<()> {
    write_preference(&format!("{}\n", clamp_speed(speed)))
}

fn preference_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("rfiles").join("scroll_speed"))
}

fn write_preference(value: &str) -> io::Result<()> {
    let path = preference_path().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "HOME or XDG_CONFIG_HOME is required",
        )
    })?;
    fs::create_dir_all(path.parent().unwrap())?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, value)?;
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
    fn scroll_speed_is_clamped() {
        assert_eq!(clamp_speed(0), MIN_SPEED);
        assert_eq!(clamp_speed(999), MAX_SPEED);
        assert_eq!(clamp_speed(DEFAULT_SPEED), DEFAULT_SPEED);
    }
}
