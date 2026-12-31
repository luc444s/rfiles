//! Centered Settings modal with section navigation and independent scroll.
use crate::default_apps::{DefaultApps, CATEGORIES};
use crate::font::FontChoice;
use crate::gui::App;
use crate::rthumb::ThumbnailQuality;
use crate::state::{Files, Layout};
use crate::theme::Theme;
use crate::view::ViewMode;
use rgui_core::Rect;

pub(crate) mod appearance;
pub(crate) mod colors;
pub(crate) mod icons;
pub(crate) mod apps;
pub(crate) mod thumbnails;
pub(crate) mod view;
pub(crate) mod window;
pub(crate) mod updates;
pub(crate) use appearance::*;
pub(crate) use apps::*;
pub(crate) use thumbnails::*;
pub(crate) use view::*;
pub(crate) use window::*;

mod actions;
mod click;
mod geometry;
mod keys;
#[cfg(test)]
mod tests;
pub(crate) use geometry::*;

pub(crate) const ICON_POPUP_ROWS: usize = 6;
pub(crate) const HEADER_H: i32 = 64;
pub(crate) const FOOTER_H: i32 = 58;
pub(crate) const NAV_W: i32 = 176;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ThemeTab {
    #[default]
    Themes,
    Colors,
    Icons,
}

impl ThemeTab {
    pub(crate) const ALL: [Self; 3] = [Self::Themes, Self::Colors, Self::Icons];
    pub(crate) fn index(self) -> usize { self as usize }
    pub(crate) fn label(self) -> &'static str {
        match self { Self::Themes => "Themes", Self::Colors => "Colors", Self::Icons => "Icons" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum SettingsSection {
    #[default]
    Appearance,
    View,
    Thumbnails,
    Apps,
    Window,
    Update,
}

impl SettingsSection {
    pub(crate) const ALL: [Self; 6] = [
        Self::Appearance,
        Self::View,
        Self::Thumbnails,
        Self::Apps,
        Self::Window,
        Self::Update,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Themes",
            Self::View => "View",
            Self::Thumbnails => "Thumbnails",
            Self::Apps => "Apps",
            Self::Window => "Window",
            Self::Update => "Update",
        }
    }

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Default)]
pub(crate) struct SettingsModal {
    pub(crate) section: SettingsSection,
    pub(crate) section_scroll: [i32; 6],
    pub(crate) theme_dropdown_open: bool,
    pub(crate) theme_list_offset: usize,
    pub(crate) font_dropdown_open: bool,
    pub(crate) font_search: String,
    pub(crate) icon_dropdown_open: bool,
    pub(crate) icon_list_offset: usize,
    pub(crate) icon_packs: std::sync::Arc<Vec<std::path::PathBuf>>,
    pub(crate) theme_tab: ThemeTab,
    pub(crate) theme_tab_scroll: [i32; 3],
    pub(crate) color_role: usize,
    pub(crate) color_before: Option<rgui_core::Color>,
    pub(crate) color_hex: String,
    pub(crate) color_hex_focus: bool,
    pub(crate) color_hue: f32,
    pub(crate) color_keyboard_control: usize,
    pub(crate) color_drag: u8,
    pub(crate) color_json_mode: bool,
    pub(crate) color_json_text: String,
    pub(crate) color_json_cursor: usize,
    pub(crate) color_json_scroll: usize,
    pub(crate) color_json_focus: bool,
    pub(crate) color_json_error: String,
    pub(crate) color_json_anchor: Option<usize>,
    pub(crate) color_json_dragging: bool,
    pub(crate) color_json_scroll_dragging: bool,
    pub(crate) color_json_menu: Option<(i32, i32)>,
    pub(crate) icon_role: usize,
    pub(crate) icon_editor: bool,
    pub(crate) icon_dialog: Option<IconDialog>,
    pub(crate) icon_color: Option<IconColorDialog>,
}

#[derive(Clone)]
pub(crate) struct IconColorDialog {
    pub(crate) mode: u8,
    pub(crate) hex: String,
    pub(crate) source: String,
    pub(crate) target: String,
    pub(crate) error: String,
    pub(crate) focus: u8,
}

#[derive(Clone, Default)]
pub(crate) struct IconDialog {
    pub(crate) path: String,
    pub(crate) pack: String,
    pub(crate) role: usize,
    pub(crate) tint: bool,
    pub(crate) created_pack: bool,
    pub(crate) created_name: String,
}

impl SettingsModal {
    pub(crate) fn scroll(&self) -> i32 {
        if self.section == SettingsSection::Appearance {
            self.theme_tab_scroll[self.theme_tab.index()]
        } else {
            self.section_scroll[self.section.index()]
        }
    }
    fn scroll_mut(&mut self) -> &mut i32 {
        if self.section == SettingsSection::Appearance {
            &mut self.theme_tab_scroll[self.theme_tab.index()]
        } else {
            &mut self.section_scroll[self.section.index()]
        }
    }
    fn close_dropdowns(&mut self) {
        self.theme_dropdown_open = false;
        self.font_dropdown_open = false;
        self.font_search.clear();
        self.icon_dropdown_open = false;
    }
}
