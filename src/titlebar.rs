//! Custom titlebar button configuration (ordered list of controls).
use crate::state::Layout;
use rgui_core::Rect;
use std::{fs, io, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TitlebarAction {
    Minimize,
    Maximize,
    Close,
}

impl TitlebarAction {
    pub(crate) const ALL: [TitlebarAction; 3] = [
        TitlebarAction::Minimize,
        TitlebarAction::Maximize,
        TitlebarAction::Close,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            TitlebarAction::Minimize => "Minimize",
            TitlebarAction::Maximize => "Maximize / Restore",
            TitlebarAction::Close => "Close",
        }
    }

    fn key(self) -> &'static str {
        match self {
            TitlebarAction::Minimize => "minimize",
            TitlebarAction::Maximize => "maximize",
            TitlebarAction::Close => "close",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TitlebarConfig {
    pub(crate) controls: Vec<TitlebarAction>,
}

impl Default for TitlebarConfig {
    fn default() -> Self {
        Self {
            controls: TitlebarAction::ALL.to_vec(),
        }
    }
}

impl TitlebarConfig {
    fn preference_path() -> Option<PathBuf> {
        let config = crate::sys::config_home().filter(|path| path.is_absolute())?;
        Some(config.join("rfiles").join("titlebar"))
    }

    pub(crate) fn load_preference() -> Self {
        let Some(path) = Self::preference_path() else {
            return Self::default();
        };
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut controls = Vec::new();
        for key in text.trim().split(',').map(str::trim).filter(|key| !key.is_empty()) {
            if let Some(action) = TitlebarAction::from_key(key) {
                if !controls.contains(&action) {
                    controls.push(action);
                }
            }
        }
        Self { controls }
    }

    pub(crate) fn save_preference(&self) -> io::Result<()> {
        let path = Self::preference_path().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "HOME/USERPROFILE or XDG_CONFIG_HOME is required",
            )
        })?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let value = self
            .controls
            .iter()
            .map(|action| action.key())
            .collect::<Vec<_>>()
            .join(",");
        let temporary = path.with_extension(format!("{}", std::process::id()));
        fs::write(&temporary, format!("{value}\n"))?;
        if let Err(error) = fs::rename(&temporary, &path) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn position(&self, action: TitlebarAction) -> Option<usize> {
        self.controls.iter().position(|item| *item == action)
    }

    pub(crate) fn enabled(&self, action: TitlebarAction) -> bool {
        self.position(action).is_some()
    }

    pub(crate) fn toggle(&mut self, action: TitlebarAction) -> bool {
        if let Some(position) = self.position(action) {
            self.controls.remove(position);
        } else {
            self.controls.push(action);
        }
        true
    }

    pub(crate) fn move_left(&mut self, action: TitlebarAction) -> bool {
        let Some(position) = self.position(action) else {
            return false;
        };
        if position == 0 {
            return false;
        }
        self.controls.swap(position, position - 1);
        true
    }

    pub(crate) fn move_right(&mut self, action: TitlebarAction) -> bool {
        let Some(position) = self.position(action) else {
            return false;
        };
        if position + 1 >= self.controls.len() {
            return false;
        }
        self.controls.swap(position, position + 1);
        true
    }

    pub(crate) fn control_rect(&self, layout: &Layout, action: TitlebarAction) -> Rect {
        let Some(position) = self.position(action) else {
            return Rect::new(0, 0, 0, 0);
        };
        let slot_from_right = self.controls.len() - 1 - position;
        Rect::new(
            (layout.width - 38 - slot_from_right as i32 * 30).max(0),
            layout.top.y + 3,
            28,
            29,
        )
    }

    pub(crate) fn controls_left(&self, layout: &Layout) -> i32 {
        let count = self.controls.len() as i32;
        if count == 0 {
            (layout.width - 40).max(0)
        } else {
            (layout.width - 38 - (count - 1) * 30 - 4).max(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_and_reorder_titlebar_controls() {
        let mut config = TitlebarConfig::default();
        assert!(config.enabled(TitlebarAction::Close));
        config.toggle(TitlebarAction::Maximize);
        assert!(!config.enabled(TitlebarAction::Maximize));
        assert!(config.move_left(TitlebarAction::Close));
        assert_eq!(
            config.controls,
            vec![TitlebarAction::Close, TitlebarAction::Minimize]
        );
        config.toggle(TitlebarAction::Maximize);
        assert_eq!(
            config.controls,
            vec![
                TitlebarAction::Close,
                TitlebarAction::Minimize,
                TitlebarAction::Maximize
            ]
        );
    }
}
