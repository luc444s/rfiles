//! Window frame style preference (native OS titlebar vs custom borderless bar).
use std::{fs, io, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowBar {
    Native,
    Custom,
}

impl WindowBar {
    pub(crate) const ALL: [WindowBar; 2] = [WindowBar::Native, WindowBar::Custom];

    pub(crate) fn label(self) -> &'static str {
        match self {
            WindowBar::Native => "Native",
            WindowBar::Custom => "Custom",
        }
    }

    pub(crate) fn is_native(self) -> bool {
        matches!(self, WindowBar::Native)
    }

    fn default_for_platform() -> Self {
        if cfg!(windows) {
            WindowBar::Native
        } else {
            WindowBar::Custom
        }
    }

    fn preference_path() -> Option<PathBuf> {
        let config = crate::sys::config_home().filter(|path| path.is_absolute())?;
        Some(config.join("rfiles").join("window_bar"))
    }

    pub(crate) fn load_preference() -> Self {
        if !cfg!(windows) {
            return WindowBar::Custom;
        }
        let Some(path) = Self::preference_path() else {
            return Self::default_for_platform();
        };
        match fs::read_to_string(path).ok().as_deref().map(str::trim) {
            Some("native") => WindowBar::Native,
            Some("custom") => WindowBar::Custom,
            _ => Self::default_for_platform(),
        }
    }

    pub(crate) fn save_preference(self) -> io::Result<()> {
        let path = Self::preference_path().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "HOME/USERPROFILE or XDG_CONFIG_HOME is required",
            )
        })?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let value = match self {
            WindowBar::Native => "native\n",
            WindowBar::Custom => "custom\n",
        };
        let temporary = path.with_extension(format!("{}", std::process::id()));
        fs::write(&temporary, value)?;
        if let Err(error) = fs::rename(&temporary, &path) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        Ok(())
    }
}
