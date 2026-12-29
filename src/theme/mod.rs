mod catppuccin;
mod dark;
mod nord;
mod porcelain;
mod preferences;

use crate::state::*;
use rgui_core::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Theme {
    Porcelain,
    Dark,
    Catppuccin,
    Nord,
    Custom(usize),
}

impl Theme {
    pub(crate) const ALL: [Self; 4] = [Self::Porcelain, Self::Dark, Self::Catppuccin, Self::Nord];

    pub(crate) fn count() -> usize {
        Self::ALL.len() + CUSTOM_THEMES.len()
    }

    pub(crate) fn load_preference() -> Self {
        preferences::load()
    }

    pub(crate) fn save_preference(self) -> std::io::Result<()> {
        preferences::save(self)
    }

    fn by_name(name: &str) -> Option<Self> {
        (0..Self::count())
            .filter_map(Self::at)
            .find(|theme| theme.label() == name)
    }

    pub(crate) fn at(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied().or_else(|| {
            (index - Self::ALL.len() < CUSTOM_THEMES.len())
                .then_some(Self::Custom(index - Self::ALL.len()))
        })
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Porcelain => "Porcelain",
            Self::Dark => "Dark",
            Self::Catppuccin => "Catppuccin",
            Self::Nord => "Nord",
            Self::Custom(index) => CUSTOM_THEMES[index].0,
        }
    }

    pub(crate) fn palette(self) -> Palette {
        match self {
            Self::Porcelain => porcelain::PALETTE,
            Self::Dark => dark::PALETTE,
            Self::Catppuccin => catppuccin::PALETTE,
            Self::Nord => nord::PALETTE,
            Self::Custom(index) => CUSTOM_THEMES[index].1,
        }
    }
}

pub(super) const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::rgb(r, g, b)
}

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub(crate) top: Color,
    pub(crate) side: Color,
    pub(crate) list: Color,
    pub(crate) status: Color,
    pub(crate) border: Color,
    pub(crate) text: Color,
    pub(crate) muted: Color,
    pub(crate) faint: Color,
    pub(crate) accent: Color,
    pub(crate) select: Color,
    pub(crate) field: Color,
    pub(crate) folder: Color,
    pub(crate) folder_tab: Color,
    pub(crate) paper: Color,
    pub(crate) paper_edge: Color,
    pub(crate) close_bg: Color,
    pub(crate) close_ink: Color,
    pub(crate) surface: Color,
    pub(crate) modal: Color,
    pub(crate) header: Color,
    pub(crate) cursor: Color,
    pub(crate) error: Color,
    pub(crate) on_accent: Color,
}

include!(concat!(env!("OUT_DIR"), "/rfiles_themes.rs"));

impl Palette {
    // Map the legacy light UI roles to a selected compile-time palette.
    pub(crate) fn resolve(self, color: Color) -> Color {
        match color {
            c if c == TOP_BG => self.top,
            c if c == SIDE_BG => self.side,
            c if c == LIST_BG => self.list,
            c if c == STATUS_BG => self.status,
            c if c == BORDER => self.border,
            c if c == TEXT => self.text,
            c if c == MUTED => self.muted,
            c if c == FAINT => self.faint,
            c if c == ACCENT => self.accent,
            c if c == SELECT => self.select,
            c if c == FIELD => self.field,
            c if c == FOLDER => self.folder,
            c if c == FOLDER_TAB => self.folder_tab,
            c if c == PAPER => self.paper,
            c if c == PAPER_EDGE => self.paper_edge,
            c if c == CLOSE_BG => self.close_bg,
            c if c == CLOSE_INK => self.close_ink,
            c if c == Color::rgb(252, 252, 253) => self.surface,
            c if c == Color::rgb(250, 251, 252) => self.header,
            c if c == Color::rgb(244, 247, 252) => self.cursor,
            c if c == Color::rgb(225, 228, 235) || c == Color::rgb(235, 237, 241) => self.border,
            c if c == Color::rgb(170, 52, 52) || c == Color::rgb(210, 86, 86) => self.error,
            c if c == Color::rgb(100, 164, 238) => self.accent,
            c if c == Color::rgb(133, 145, 163) => self.muted,
            c if c == Color::rgb(226, 231, 238) => self.paper,
            _ => color,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_themes_have_distinct_text_and_selection() {
        for index in 0..Theme::count() {
            let theme = Theme::at(index).unwrap();
            let p = theme.palette();
            assert_ne!(p.text, p.list);
            assert_ne!(p.text, p.select);
            assert_ne!(p.select, p.list);
            assert_ne!(p.accent, p.side);
            assert!(
                p.modal.r as u32 + p.modal.g as u32 + p.modal.b as u32
                    > p.surface.r as u32 + p.surface.g as u32 + p.surface.b as u32
            );
        }
        assert!(Theme::at(Theme::count()).is_none());
        assert_eq!(Theme::Porcelain.palette().list, Color::rgb(250, 250, 249));
    }

    #[test]
    fn semantic_colors_follow_each_compiled_palette() {
        for index in 0..Theme::count() {
            let palette = Theme::at(index).unwrap().palette();
            assert_eq!(palette.resolve(LIST_BG), palette.list);
            assert_eq!(palette.resolve(TEXT), palette.text);
            assert_eq!(palette.resolve(SELECT), palette.select);
            assert_eq!(palette.resolve(ACCENT), palette.accent);
            assert_eq!(palette.resolve(Color::rgb(252, 252, 253)), palette.surface);
        }
    }

    #[test]
    fn saved_names_resolve_to_builtins_or_fallback() {
        for theme in Theme::ALL {
            assert_eq!(Theme::by_name(theme.label()), Some(theme));
        }
        assert_eq!(Theme::by_name("Removed theme"), None);
    }
}
