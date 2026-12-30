//! Selectable compiled UI fonts and their persistence.
use crate::state::Fonts;
use rgui_draw::font::Font;
use std::{
    fs, io,
    path::PathBuf,
};

const QUICKSAND: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rfiles-quicksand.rfont"));
const INTER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rfiles-inter.rfont"));
const INTER_LIGHT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rfiles-inter-light.rfont"));
const DEJAVU_SANS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rfiles-dejavu-sans.rfont"));
const DEJAVU_SERIF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rfiles-dejavu-serif.rfont"));
const DEJAVU_MONO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rfiles-dejavu-mono.rfont"));

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FontChoice {
    Quicksand,
    #[default]
    Inter,
    InterLight,
    DejaVuSans,
    DejaVuSerif,
    DejaVuMono,
}

impl FontChoice {
    pub(crate) const ALL: [Self; 6] = [
        Self::Inter,
        Self::InterLight,
        Self::Quicksand,
        Self::DejaVuSans,
        Self::DejaVuSerif,
        Self::DejaVuMono,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Quicksand => "Quicksand",
            Self::Inter => "Inter Regular",
            Self::InterLight => "Inter Light",
            Self::DejaVuSans => "DejaVu Sans",
            Self::DejaVuSerif => "DejaVu Serif",
            Self::DejaVuMono => "DejaVu Mono",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        if name == "Inter" {
            return Some(Self::Inter);
        }
        Self::ALL.into_iter().find(|choice| choice.label() == name)
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Quicksand => QUICKSAND,
            Self::Inter => INTER,
            Self::InterLight => INTER_LIGHT,
            Self::DejaVuSans => DEJAVU_SANS,
            Self::DejaVuSerif => DEJAVU_SERIF,
            Self::DejaVuMono => DEJAVU_MONO,
        }
    }

    pub(crate) fn load_preference() -> Self {
        preference_path()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|name| Self::from_name(name.trim()))
            .unwrap_or_default()
    }

    pub(crate) fn save_preference(self) -> io::Result<()> {
        write_preference(&format!("{}\n", self.label()))
    }
}

pub(crate) fn load_fonts(choice: FontChoice, scale: u32) -> Option<Fonts> {
    let font = Font::from_bytes(choice.bytes()).ok()?;
    let mono = Font::from_bytes(DEJAVU_MONO).ok()?;
    Some(Fonts {
        small: font.strike((12 * scale) as u16)?,
        body: font.strike((14 * scale) as u16)?,
        title: font.strike((16 * scale) as u16)?,
        status: font.strike((13 * scale) as u16)?,
        mono: mono.strike((14 * scale) as u16)?,
    })
}

fn preference_path() -> Option<PathBuf> {
    let config = crate::sys::config_home().filter(|path| path.is_absolute())?;
    Some(config.join("rfiles").join("font"))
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
    fn saved_font_names_resolve() {
        for choice in FontChoice::ALL {
            assert_eq!(FontChoice::from_name(choice.label()), Some(choice));
            assert!(load_fonts(choice, 1).is_some());
            assert!(load_fonts(choice, 2).is_some());
        }
        assert_eq!(FontChoice::from_name("Missing"), None);
    }
}
