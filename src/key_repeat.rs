//! Persistent key-repeat rate (actions per second while a key is held).
use std::{fs, io, path::PathBuf};

pub(crate) const MIN_RATE: u32 = 2;
pub(crate) const MAX_RATE: u32 = 60;
pub(crate) const DEFAULT_RATE: u32 = 15;
pub(crate) const REPEAT_DELAY_MS: u64 = 350;

pub(crate) fn clamp_rate(rate: u32) -> u32 {
    rate.clamp(MIN_RATE, MAX_RATE)
}

pub(crate) fn load_preference() -> u32 {
    preference_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse::<u32>().ok())
        .map(clamp_rate)
        .unwrap_or(DEFAULT_RATE)
}

pub(crate) fn save_preference(rate: u32) -> io::Result<()> {
    write_preference(&format!("{}\n", clamp_rate(rate)))
}

fn preference_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("rfiles").join("key_repeat"))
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
    fn repeat_rate_is_clamped() {
        assert_eq!(clamp_rate(0), MIN_RATE);
        assert_eq!(clamp_rate(UNKNOWN_RATE), MAX_RATE);
        assert_eq!(clamp_rate(DEFAULT_RATE), DEFAULT_RATE);
    }

    const UNKNOWN_RATE: u32 = 999;
}
