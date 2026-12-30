#[cfg(not(windows))]
use crate::{
    gui::{App, ResizeMode},
    paint::Painter,
    state::{Files, Fonts, ACCENT, BORDER, FIELD, SELECT, TEXT},
};
#[cfg(not(windows))]
use rgui_core::Rect;
#[cfg(not(windows))]
use std::{fs, io, path::PathBuf};

#[cfg(not(windows))]
pub(crate) const ALL: [ResizeMode; 4] = [
    ResizeMode::None,
    ResizeMode::Deferred,
    ResizeMode::Throttled,
    ResizeMode::Live,
];

#[cfg(not(windows))]
fn key(mode: ResizeMode) -> &'static str {
    match mode {
        ResizeMode::None => "none",
        ResizeMode::Deferred => "deferred",
        ResizeMode::Throttled => "throttled",
        ResizeMode::Live => "live",
    }
}

#[cfg(not(windows))]
fn parse(value: &str) -> Option<ResizeMode> {
    ALL.into_iter().find(|mode| key(*mode) == value.trim())
}

#[cfg(not(windows))]
fn preference_path() -> Option<PathBuf> {
    crate::sys::config_home()
        .filter(|path| path.is_absolute())
        .map(|path| path.join("rfiles").join("resize_mode"))
}

#[cfg(not(windows))]
fn read(path: &std::path::Path) -> Option<ResizeMode> {
    fs::read_to_string(path)
        .ok()
        .and_then(|value| parse(&value))
}

#[cfg(not(windows))]
fn save(path: &std::path::Path, mode: ResizeMode) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, format!("{}\n", key(mode)))?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

/// rfiles selects a policy; rGUI owns all timing and resize coalescing.
#[cfg(not(windows))]
pub(crate) fn configured() -> ResizeMode {
    std::env::var("RFILES_RESIZE_MODE")
        .ok()
        .and_then(|value| parse(&value.to_ascii_lowercase()))
        .or_else(|| preference_path().and_then(|path| read(&path)))
        .unwrap_or(ResizeMode::Live)
}

#[cfg(not(windows))]
pub(crate) fn button_rect(modal: Rect, index: usize) -> Rect {
    crate::settings::window::resize_button_rect(modal, index)
}

#[cfg(not(windows))]
pub(crate) fn draw(p: &mut Painter<'_, '_>, modal: Rect, fonts: &Fonts, selected: ResizeMode) {
    p.fill(
        crate::settings::content_x(modal),
        crate::settings::window::resize_separator_y(modal),
        crate::settings::content_w(modal),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        crate::settings::content_x(modal) + 4,
        crate::settings::window::resize_label_y(modal),
        "WINDOW RESIZE",
        TEXT,
    );
    for (index, mode) in ALL.into_iter().enumerate() {
        let rect = button_rect(modal, index);
        let active = mode == selected;
        p.rounded(
            rect.x,
            rect.y,
            rect.w as i32,
            rect.h as i32,
            0,
            if active { SELECT } else { FIELD },
        );
        if active {
            p.rounded_border(
                rect.x,
                rect.y,
                rect.w as i32,
                rect.h as i32,
                0,
                1,
                ACCENT,
                SELECT,
            );
        }
        let label = match mode {
            ResizeMode::None => "None",
            ResizeMode::Deferred => "Deferred",
            ResizeMode::Throttled => "Throttled",
            ResizeMode::Live => "Live",
        };
        let width = p.text_width(&fonts.small, label);
        p.text(
            &fonts.small,
            rect.x + (rect.w as i32 - width) / 2,
            rect.y + 21,
            label,
            TEXT,
        );
    }
}

#[cfg(not(windows))]
impl Files {
    pub(crate) fn apply_resize_mode(&mut self, app: &mut App, mode: ResizeMode) {
        if self.resize_mode == mode {
            return;
        }
        self.resize_mode = mode;
        app.set_resize_mode(mode);
        if let Some(path) = preference_path() {
            if let Err(error) = save(&path, mode) {
                self.set_error(Some(format!("Could not save resize mode: {error}")));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
            }
        } else {
            self.set_error(Some("Could not find configuration directory".into()));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        }
        app.request_overlay_repaint();
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn preference_roundtrip_and_invalid_value() {
        let dir = std::env::temp_dir().join(format!("rfiles-resize-{}", std::process::id()));
        let path = dir.join("resize_mode");
        for mode in ALL {
            save(&path, mode).unwrap();
            assert_eq!(read(&path), Some(mode));
        }
        fs::write(&path, "invalid").unwrap();
        assert_eq!(read(&path), None);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
