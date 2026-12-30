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

pub(crate) const THEME_ROWS: usize = 4;
pub(crate) const ICON_POPUP_ROWS: usize = 6;
pub(crate) const HEADER_H: i32 = 64;
pub(crate) const FOOTER_H: i32 = 58;
pub(crate) const NAV_W: i32 = 176;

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
            Self::Appearance => "Appearance",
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
    pub(crate) theme_scroll: usize,
    pub(crate) font_dropdown_open: bool,
    pub(crate) font_search: String,
    pub(crate) icon_dropdown_open: bool,
    pub(crate) icon_list_offset: usize,
    pub(crate) icon_packs: std::sync::Arc<Vec<std::path::PathBuf>>,
}

impl SettingsModal {
    pub(crate) fn scroll(&self) -> i32 {
        self.section_scroll[self.section.index()]
    }
    fn scroll_mut(&mut self) -> &mut i32 {
        &mut self.section_scroll[self.section.index()]
    }
    fn close_dropdowns(&mut self) {
        self.font_dropdown_open = false;
        self.font_search.clear();
        self.icon_dropdown_open = false;
    }
}

pub(crate) fn modal_rect(layout: &Layout) -> Rect {
    let max_w = (layout.width - 24).max(1);
    let max_h = (layout.height - 24).max(1);
    let w = 760.min(max_w).max(1);
    let h = 720.min(max_h).max(1);
    Rect::new(
        (layout.width - w) / 2,
        (layout.height - h) / 2,
        w as u32,
        h as u32,
    )
}

pub(crate) fn nav_item_rect(modal: Rect, index: usize) -> Rect {
    Rect::new(
        modal.x + 12,
        modal.y + HEADER_H + 8 + index as i32 * 40,
        (NAV_W - 24).max(0) as u32,
        34,
    )
}

pub(crate) fn close_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + modal.w as i32 - 38, modal.y + 10, 28, 28)
}

pub(crate) fn content_clip_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + NAV_W,
        modal.y + HEADER_H,
        (modal.w as i32 - NAV_W).max(0) as u32,
        (modal.h as i32 - HEADER_H - FOOTER_H).max(0) as u32,
    )
}

pub(crate) fn content_x(modal: Rect) -> i32 {
    modal.x + NAV_W + 20
}

pub(crate) fn content_y(modal: Rect) -> i32 {
    modal.y + HEADER_H + 8
}

pub(crate) fn content_w(modal: Rect) -> i32 {
    (modal.w as i32 - NAV_W - 40).max(1)
}

pub(crate) fn section_height(modal: Rect, section: SettingsSection) -> i32 {
    match section {
        SettingsSection::Appearance => appearance::CONTENT_HEIGHT,
        SettingsSection::View => view::CONTENT_HEIGHT,
        SettingsSection::Thumbnails => thumbnails::CONTENT_HEIGHT,
        SettingsSection::Apps => apps::content_height(),
        SettingsSection::Window => window::content_height(modal),
        SettingsSection::Update => updates::CONTENT_HEIGHT,
    }
}

pub(crate) fn max_scroll(modal: Rect, section: SettingsSection) -> i32 {
    (section_height(modal, section) - content_clip_rect(modal).h as i32).max(0)
}

pub(crate) fn default_button_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + 24, modal.y + modal.h as i32 - 46, 154, 30)
}

pub(crate) fn done_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + modal.w as i32 - 20 - 96,
        modal.y + modal.h as i32 - 46,
        96,
        30,
    )
}

pub(crate) fn icon_option_count(modal: &SettingsModal) -> usize {
    1 + modal.icon_packs.len()
}

pub(crate) fn icon_selected_index(modal: &SettingsModal) -> usize {
    let current = crate::external_icons::current();
    modal
        .icon_packs
        .iter()
        .position(|path| current.as_ref() == Some(&path.join("icons.rpack")))
        .map_or(0, |index| index + 1)
}

fn popup_y(modal: Rect, anchor: i32, height: i32) -> i32 {
    let min_y = modal.y + HEADER_H + 4;
    let max_y = (done_rect(modal).y - 12 - height).max(min_y);
    let below = anchor + 4;
    let above = anchor + 4 - height;
    if below <= max_y {
        below
    } else if above >= min_y {
        above
    } else {
        below.clamp(min_y, max_y)
    }
}

pub(crate) fn icon_popup_rect(
    _layout: &Layout,
    modal: Rect,
    scroll: i32,
    option_count: usize,
) -> Rect {
    let control = appearance::icon_control_rect(modal);
    let rows = option_count.clamp(1, ICON_POPUP_ROWS);
    let height = 12 + rows as i32 * 28;
    let anchor = control.y - scroll + control.h as i32;
    let y = popup_y(modal, anchor, height);
    Rect::new(control.x, y, control.w, height as u32)
}

pub(crate) fn icon_popup_option_rect(popup: Rect, row: usize) -> Rect {
    Rect::new(
        popup.x + 6,
        popup.y + 6 + row as i32 * 28,
        popup.w.saturating_sub(12),
        26,
    )
}

pub(crate) fn font_popup_rect(
    _layout: &Layout,
    modal: Rect,
    scroll: i32,
    option_count: usize,
) -> Rect {
    let control = appearance::font_control_rect(modal);
    let list_h = option_count.max(1) as i32 * 28;
    let height = 6 + 28 + 4 + list_h + 6;
    let anchor = control.y - scroll + control.h as i32 + 4;
    let y = popup_y(modal, anchor, height);
    Rect::new(control.x, y, control.w, height as u32)
}

pub(crate) fn font_popup_search_rect(popup: Rect) -> Rect {
    Rect::new(popup.x + 6, popup.y + 6, popup.w.saturating_sub(12), 28)
}

pub(crate) fn font_popup_option_rect(popup: Rect, index: usize) -> Rect {
    Rect::new(
        popup.x + 6,
        popup.y + 6 + 28 + 4 + index as i32 * 28,
        popup.w.saturating_sub(12),
        26,
    )
}

pub(crate) fn overlay_rect(layout: &Layout, settings: Option<&SettingsModal>) -> Option<Rect> {
    let settings = settings?;
    let modal = modal_rect(layout);
    if settings.font_dropdown_open {
        let popup = font_popup_rect(
            layout,
            modal,
            settings.section_scroll[SettingsSection::Appearance.index()],
            FontChoice::ALL.len(),
        );
        Some(modal.union(popup))
    } else if settings.icon_dropdown_open {
        let popup = icon_popup_rect(
            layout,
            modal,
            settings.section_scroll[SettingsSection::Appearance.index()],
            icon_option_count(settings),
        );
        Some(modal.union(popup))
    } else {
        Some(modal)
    }
}

pub(crate) fn filtered_fonts(search: &str) -> Vec<FontChoice> {
    let needle = search.trim().to_lowercase();
    FontChoice::ALL
        .into_iter()
        .filter(|choice| needle.is_empty() || choice.label().to_lowercase().contains(&needle))
        .collect()
}

impl Files {
    pub(crate) fn open_settings(&mut self, app: &mut App) {
        self.vim.cancel();
        self.vim.mode = crate::vim::Mode::Normal;
        self.vim.command = None;
        let current_index = (0..Theme::count())
            .find(|index| Theme::at(*index) == Some(self.theme))
            .unwrap_or(0);
        let theme_scroll = current_index.saturating_sub(THEME_ROWS - 1);
        self.default_apps = DefaultApps::load();
        let icon_packs = crate::icon_commands::installed().unwrap_or_default();
        self.settings = Some(SettingsModal {
            section: SettingsSection::Appearance,
            section_scroll: [0; 6],
            theme_scroll,
            font_dropdown_open: false,
            font_search: String::new(),
            icon_dropdown_open: false,
            icon_list_offset: 0,
            icon_packs: std::sync::Arc::new(icon_packs),
        });
        self.sync_overlay(app);
        app.request_repaint(self.layout.sidebar);
    }

    pub(crate) fn close_settings(&mut self, app: &mut App) {
        if self.settings.take().is_some() {
            self.overlay_rect = None;
            app.set_overlay(None);
            app.request_repaint(self.layout.sidebar);
        }
    }

    fn apply_theme(&mut self, app: &mut App, theme: Theme) {
        if theme == self.theme {
            return;
        }
        self.theme = theme;
        app.set_background(theme.palette().list);
        if let Err(error) = theme.save_preference() {
            self.error = Some(format!("Could not save theme: {error}"));
            self.set_notice(None);
        }
        for region in self.layout.regions() {
            app.request_repaint(region);
        }
        app.request_overlay_repaint();
    }

    pub(crate) fn apply_font_choice(&mut self, app: &mut App, choice: FontChoice) {
        if choice == self.font_choice {
            return;
        }
        let Some(fonts) = crate::font::load_fonts(choice, self.scale) else {
            self.error = Some("Could not load selected font".into());
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return;
        };
        self.fonts = fonts;
        self.font_choice = choice;
        if let Err(error) = choice.save_preference() {
            self.error = Some(format!("Could not save font: {error}"));
            self.set_notice(None);
        }
        for region in self.layout.regions() {
            app.request_repaint(region);
        }
        app.request_overlay_repaint();
        app.request_repaint(self.layout.status);
    }

    fn adjust_notice_timeout(&mut self, app: &mut App, delta: i32) {
        let next = (self.notice_timeout as i32 + delta).clamp(
            crate::view::MIN_NOTICE_TIMEOUT as i32,
            crate::view::MAX_NOTICE_TIMEOUT as i32,
        ) as u32;
        if next == self.notice_timeout {
            return;
        }
        self.notice_timeout = next;
        if let Err(error) = crate::view::save_notice_timeout_preference(next) {
            self.error = Some(format!("Could not save notification timeout: {error}"));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        } else if self.notice.is_some() {
            self.notice_deadline =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(next as u64));
        }
        app.request_overlay_repaint();
    }
    fn adjust_key_repeat(&mut self, app: &mut App, delta: i32) {
        let next = (self.key_repeat_rate as i32 + delta).clamp(
            crate::key_repeat::MIN_RATE as i32,
            crate::key_repeat::MAX_RATE as i32,
        ) as u32;
        if next == self.key_repeat_rate {
            return;
        }
        self.key_repeat_rate = next;
        if let Err(error) = crate::key_repeat::save_preference(next) {
            self.error = Some(format!("Could not save key repeat rate: {error}"));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        }
        app.request_overlay_repaint();
    }

    fn apply_window_bar(&mut self, app: &mut App, bar: crate::window_bar::WindowBar) {
        if bar == self.window_bar {
            return;
        }
        self.window_bar = bar;
        if let Err(error) = bar.save_preference() {
            self.error = Some(format!("Could not save window bar: {error}"));
            self.set_notice(None);
        }
        #[cfg(windows)]
        app.set_borderless(!bar.is_native());
        #[cfg(not(windows))]
        {
            self.error = None;
            self.set_notice(Some("Restart rfiles to apply the selected window bar".into()));
        }
        self.update_move_zone(app);
        for region in self.layout.regions() {
            app.request_repaint(region);
        }
        app.request_overlay_repaint();
        app.request_repaint(self.layout.status);
    }

    fn commit_titlebar(&mut self, app: &mut App) {
        if let Err(error) = self.titlebar.save_preference() {
            self.error = Some(format!("Could not save titlebar controls: {error}"));
            self.set_notice(None);
        }
        self.update_move_zone(app);
        app.request_repaint(self.layout.top);
        app.request_overlay_repaint();
    }

    fn adjust_scroll_speed(&mut self, app: &mut App, delta: i32) {
        let next = (self.scroll_speed as i32 + delta).clamp(
            crate::scroll::MIN_SPEED as i32,
            crate::scroll::MAX_SPEED as i32,
        ) as u32;
        if next == self.scroll_speed {
            return;
        }
        self.scroll_speed = next;
        if let Err(error) = crate::scroll::save_preference(next) {
            self.error = Some(format!("Could not save scroll speed: {error}"));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        }
        app.request_overlay_repaint();
    }

    fn set_as_default(&mut self, app: &mut App) {
        match crate::defaults::set_as_default() {
            Ok(()) => {
                self.error = None;
                self.set_notice(Some("rfiles set as default file picker and manager".into()));
            }
            Err(error) => {
                self.error = Some(format!("Set as default: {error}"));
                self.set_notice(None);
            }
        }
        app.request_repaint(self.layout.status);
        app.request_overlay_repaint();
    }

    pub(crate) fn apply_view_mode(&mut self, app: &mut App, mode: ViewMode) {
        if mode == self.view_mode {
            return;
        }
        self.view_mode = mode;
        if let Err(error) = mode.save_preference() {
            self.error = Some(format!("Could not save view mode: {error}"));
            self.set_notice(None);
        }
        if let Err(error) = crate::view::save_zoom_preference(self.grid_zoom) {
            self.error = Some(format!("Could not save icon size: {error}"));
            self.set_notice(None);
        }
        self.last_click = None;
        self.scroll = 0;
        self.clamp_scroll();
        self.invalidate_thumbnails(false);
        self.sync_thumbnails(app);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
        app.request_overlay_repaint();
    }

    pub(crate) fn handle_settings_click(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(modal) = self.settings.clone() else {
            return;
        };
        let rect = modal_rect(&self.layout);
        if !rect.contains(x, y) || close_rect(rect).contains(x, y) || done_rect(rect).contains(x, y)
        {
            self.close_settings(app);
            return;
        }
        #[cfg(not(windows))]
        if default_button_rect(rect).contains(x, y) {
            self.set_as_default(app);
            return;
        }
        for (index, section) in SettingsSection::ALL.into_iter().enumerate() {
            if nav_item_rect(rect, index).contains(x, y) {
                if section != modal.section {
                    if let Some(current) = self.settings.as_mut() {
                        current.section = section;
                        current.close_dropdowns();
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                    if section == SettingsSection::Update {
                        self.trigger_update_check(app);
                    }
                }
                return;
            }
        }
        let scroll = modal.scroll();
        let content_y = y + scroll as f64;
        let hit = |r: Rect| r.contains(x, content_y);
        if modal.font_dropdown_open {
            let popup = font_popup_rect(
                &self.layout,
                rect,
                modal.section_scroll[SettingsSection::Appearance.index()],
                FontChoice::ALL.len(),
            );
            if font_popup_search_rect(popup).contains(x, y) {
                return;
            }
            for (index, choice) in filtered_fonts(&modal.font_search).into_iter().enumerate() {
                if font_popup_option_rect(popup, index).contains(x, y) {
                    self.apply_font_choice(app, choice);
                    if let Some(current) = self.settings.as_mut() {
                        current.font_dropdown_open = false;
                        current.font_search.clear();
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                    return;
                }
            }
            if font_control_rect(rect).contains(x, content_y) {
                if let Some(current) = self.settings.as_mut() {
                    current.font_dropdown_open = false;
                    current.font_search.clear();
                }
                self.sync_overlay(app);
                app.request_overlay_repaint();
                return;
            }
            if let Some(current) = self.settings.as_mut() {
                current.font_dropdown_open = false;
                current.font_search.clear();
            }
            self.sync_overlay(app);
            app.request_overlay_repaint();
            return;
        }
        if modal.icon_dropdown_open {
            let total = icon_option_count(&modal);
            let visible = total.min(ICON_POPUP_ROWS);
            let popup = icon_popup_rect(
                &self.layout,
                rect,
                modal.section_scroll[SettingsSection::Appearance.index()],
                total,
            );
            for row in 0..visible {
                if icon_popup_option_rect(popup, row).contains(x, y) {
                    let choice = modal.icon_list_offset + row;
                    let result = if choice == 0 {
                        crate::external_icons::reset_native()
                            .map(|()| "Icon pack: Native".to_owned())
                    } else {
                        let name = modal.icon_packs[choice - 1]
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        crate::external_icons::select_installed(&name)
                            .map(|()| format!("Icon pack: {name}"))
                    };
                    match result {
                        Ok(message) => self.status_notice(app, &message),
                        Err(error) => self.status_notice(app, &format!("icons: {error}")),
                    }
                    if let Some(current) = self.settings.as_mut() {
                        current.icon_dropdown_open = false;
                    }
                    self.sync_overlay(app);
                    app.request_repaint(self.layout.list);
                    app.request_repaint(self.layout.sidebar);
                    app.request_overlay_repaint();
                    return;
                }
            }
            if let Some(current) = self.settings.as_mut() {
                current.icon_dropdown_open = false;
            }
            self.sync_overlay(app);
            app.request_overlay_repaint();
            return;
        }
        match modal.section {
            SettingsSection::Appearance => {
                if theme_list_rect(rect).contains(x, content_y) {
                    if let Some(row) = (0..THEME_ROWS).find(|row| hit(theme_row_rect(rect, *row))) {
                        if let Some(theme) = Theme::at(modal.theme_scroll + row) {
                            self.apply_theme(app, theme);
                        }
                    }
                    return;
                }
                if hit(font_control_rect(rect)) {
                    if let Some(current) = self.settings.as_mut() {
                        current.font_dropdown_open = true;
                        current.font_search.clear();
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                } else if hit(icon_control_rect(rect)) {
                    if let Some(current) = self.settings.as_mut() {
                        current.icon_dropdown_open = true;
                        let total = 1 + current.icon_packs.len();
                        let max_offset = total.saturating_sub(ICON_POPUP_ROWS);
                        let selected = icon_selected_index(current);
                        current.icon_list_offset =
                            selected.saturating_sub(ICON_POPUP_ROWS / 2).min(max_offset);
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                }
            }
            SettingsSection::View => {
                for index in 0..2 {
                    if hit(view_button_rect(rect, index)) {
                        let mode = if index == 0 {
                            ViewMode::List
                        } else {
                            ViewMode::Grid
                        };
                        self.apply_view_mode(app, mode);
                        return;
                    }
                }
                if hit(view_button_rect(rect, 2)) {
                    let enabled = !self.vim.enabled;
                    match crate::vim::config::save(enabled) {
                        Ok(()) => {
                            self.vim.enabled = enabled;
                            self.vim.mode = crate::vim::Mode::Normal;
                            self.vim.command = None;
                            self.vim.cancel();
                            self.error = None;
                            self.set_notice(Some(if enabled {
                                "Vim hybrid enabled".into()
                            } else {
                                "Vim disabled".into()
                            }));
                            app.request_repaint(self.layout.status);
                        }
                        Err(error) => {
                            self.error = Some(format!("Could not save Vim mode: {error}"));
                            self.set_notice(None);
                            app.request_repaint(self.layout.status);
                        }
                    }
                    app.request_overlay_repaint();
                } else if hit(view::hidden_row_rect(rect)) {
                    let show = !self.show_hidden;
                    self.apply_show_hidden(app, show);
                } else if hit(scroll_minus_rect(rect)) {
                    self.adjust_scroll_speed(app, -(crate::scroll::STEP as i32));
                } else if hit(scroll_plus_rect(rect)) {
                    self.adjust_scroll_speed(app, crate::scroll::STEP as i32);
                } else if hit(repeat_minus_rect(rect)) {
                    self.adjust_key_repeat(app, -1);
                } else if hit(repeat_plus_rect(rect)) {
                    self.adjust_key_repeat(app, 1);
                } else if hit(notice_minus_rect(rect)) {
                    self.adjust_notice_timeout(app, -1);
                } else if hit(notice_plus_rect(rect)) {
                    self.adjust_notice_timeout(app, 1);
                }
            }
            SettingsSection::Thumbnails => {
                for (index, quality) in ThumbnailQuality::ALL.into_iter().enumerate() {
                    if hit(thumb_button_rect(rect, index)) {
                        self.cycle_thumbnail_quality(app, quality);
                        return;
                    }
                }
                if hit(disk_toggle_rect(rect)) {
                    self.toggle_thumbnail_disk_cache(app);
                } else if hit(disk_minus_rect(rect)) {
                    self.adjust_thumbnail_disk_bytes(app, false);
                } else if hit(disk_plus_rect(rect)) {
                    self.adjust_thumbnail_disk_bytes(app, true);
                }
            }
            SettingsSection::Apps => {
                for index in 0..CATEGORIES.len() {
                    if hit(app_row_rect(rect, index)) {
                        match self.default_apps.cycle(index) {
                            Ok(name) => {
                                self.error = None;
                                self.set_notice(Some(format!("Default app: {name}")));
                            }
                            Err(error) => {
                                self.error = Some(error);
                                self.set_notice(None);
                            }
                        }
                        app.request_repaint(self.layout.status);
                        app.request_overlay_repaint();
                        return;
                    }
                }
                if hit(app_row_rect(rect, CATEGORIES.len())) {
                    match self.default_apps.cycle_terminal() {
                        Ok(name) => {
                            self.error = None;
                            self.set_notice(Some(format!("Terminal: {name}")));
                        }
                        Err(error) => {
                            self.error = Some(error);
                            self.set_notice(None);
                        }
                    }
                    app.request_repaint(self.layout.status);
                    app.request_overlay_repaint();
                }
            }
            SettingsSection::Update => {
                if hit(updates::update_button_rect(rect)) {
                    if matches!(&self.update_status, crate::update::UpdateStatus::Available { .. }) {
                        self.trigger_update_now(app);
                    } else {
                        self.trigger_update_check(app);
                    }
                }
            }
            SettingsSection::Window => {
                for (index, bar) in crate::window_bar::WindowBar::ALL.into_iter().enumerate() {
                    if hit(window_bar_button_rect(rect, index)) {
                        self.apply_window_bar(app, bar);
                        return;
                    }
                }
                #[cfg(not(windows))]
                for (index, mode) in crate::resize_mode::ALL.into_iter().enumerate() {
                    if hit(crate::resize_mode::button_rect(rect, index)) {
                        self.apply_resize_mode(app, mode);
                        return;
                    }
                }
                for (index, action) in crate::titlebar::TitlebarAction::ALL.into_iter().enumerate()
                {
                    if hit(titlebar_toggle_rect(rect, index)) {
                        self.titlebar.toggle(action);
                        self.commit_titlebar(app);
                        return;
                    }
                    if hit(titlebar_left_rect(rect, index)) {
                        if self.titlebar.move_left(action) {
                            self.commit_titlebar(app);
                        }
                        return;
                    }
                    if hit(titlebar_right_rect(rect, index)) {
                        if self.titlebar.move_right(action) {
                            self.commit_titlebar(app);
                        }
                        return;
                    }
                }
            }
        }
    }

    pub(crate) fn handle_settings_key(
        &mut self,
        app: &mut App,
        code: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) {
        let Some(modal) = self.settings.clone() else {
            return;
        };
        if modal.font_dropdown_open {
            match code {
                1 => {
                    if let Some(current) = self.settings.as_mut() {
                        current.font_dropdown_open = false;
                        current.font_search.clear();
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                }
                28 | 96 => {
                    if let Some(choice) = filtered_fonts(&modal.font_search).into_iter().next() {
                        self.apply_font_choice(app, choice);
                    }
                    if let Some(current) = self.settings.as_mut() {
                        current.font_dropdown_open = false;
                        current.font_search.clear();
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                }
                14 => {
                    if let Some(current) = self.settings.as_mut() {
                        current.font_search.pop();
                    }
                    app.request_overlay_repaint();
                }
                22 if ctrl => {
                    if let Some(current) = self.settings.as_mut() {
                        current.font_search.clear();
                    }
                    app.request_overlay_repaint();
                }
                _ if !ctrl && !alt => {
                    if let Some(ch) = self.text_char(code, shift) {
                        if let Some(current) = self.settings.as_mut() {
                            current.font_search.push(ch);
                        }
                        app.request_overlay_repaint();
                    }
                }
                _ => {}
            }
            return;
        }
        if modal.icon_dropdown_open {
            match code {
                1 | 28 | 96 => {
                    if let Some(current) = self.settings.as_mut() {
                        current.icon_dropdown_open = false;
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                }
                103 | 108 => {
                    let total = icon_option_count(&modal);
                    let max_offset = total.saturating_sub(ICON_POPUP_ROWS);
                    let next = if code == 103 {
                        modal.icon_list_offset.saturating_sub(1)
                    } else {
                        (modal.icon_list_offset + 1).min(max_offset)
                    };
                    if let Some(current) = self.settings.as_mut() {
                        current.icon_list_offset = next;
                    }
                    app.request_overlay_repaint();
                }
                _ => {}
            }
            return;
        }
        if code == 1 || code == 28 || code == 96 {
            self.close_settings(app);
            return;
        }
        let rect = modal_rect(&self.layout);
        let max_page = max_scroll(rect, modal.section);
        if code == 104 || code == 109 {
            let delta = if code == 104 { -80 } else { 80 };
            let next = (modal.scroll() + delta).clamp(0, max_page);
            if next != modal.scroll() {
                if let Some(current) = self.settings.as_mut() {
                    *current.scroll_mut() = next;
                }
                app.request_overlay_repaint();
            }
            return;
        }
        if modal.section == SettingsSection::Appearance {
            let max_theme = Theme::count().saturating_sub(THEME_ROWS);
            let next = match code {
                103 => modal.theme_scroll.saturating_sub(1),
                108 => modal.theme_scroll.saturating_add(1).min(max_theme),
                _ => return,
            };
            if next != modal.theme_scroll {
                if let Some(current) = self.settings.as_mut() {
                    current.theme_scroll = next;
                }
                app.request_overlay_repaint();
            }
        }
    }

    pub(crate) fn handle_settings_scroll(
        &mut self,
        app: &mut App,
        x: f64,
        y: f64,
        dy: f64,
    ) -> bool {
        let Some(modal) = self.settings.clone() else {
            return false;
        };
        let rect = modal_rect(&self.layout);
        if !rect.contains(x, y) {
            return true;
        }
        let appearance_scroll = modal.section_scroll[SettingsSection::Appearance.index()];
        if modal.icon_dropdown_open {
            let total = icon_option_count(&modal);
            let popup = icon_popup_rect(&self.layout, rect, appearance_scroll, total);
            if popup.contains(x, y) {
                let max_offset = total.saturating_sub(ICON_POPUP_ROWS);
                let next = if dy > 0.0 {
                    (modal.icon_list_offset + 1).min(max_offset)
                } else if dy < 0.0 {
                    modal.icon_list_offset.saturating_sub(1)
                } else {
                    modal.icon_list_offset
                };
                if next != modal.icon_list_offset {
                    if let Some(current) = self.settings.as_mut() {
                        current.icon_list_offset = next;
                    }
                    app.request_overlay_repaint();
                }
                return true;
            }
        }
        if modal.section == SettingsSection::Appearance {
            let theme_max = Theme::count().saturating_sub(THEME_ROWS);
            if theme_max > 0 && theme_list_rect(rect).contains(x, y + appearance_scroll as f64) {
                let next = if dy > 0.0 {
                    modal.theme_scroll.saturating_add(1).min(theme_max)
                } else if dy < 0.0 {
                    modal.theme_scroll.saturating_sub(1)
                } else {
                    modal.theme_scroll
                };
                if next != modal.theme_scroll {
                    if let Some(current) = self.settings.as_mut() {
                        current.theme_scroll = next;
                    }
                    app.request_overlay_repaint();
                }
                return true;
            }
        }
        let delta = (dy * self.scroll_speed as f64).round() as i32;
        self.scroll_settings_by(app, delta);
        true
    }

    pub(crate) fn scroll_settings_by(&mut self, app: &mut App, delta: i32) {
        let Some(modal) = self.settings.clone() else {
            return;
        };
        let rect = modal_rect(&self.layout);
        let max_page = max_scroll(rect, modal.section);
        let next = (modal.scroll() + delta).clamp(0, max_page);
        if next != modal.scroll() {
            if let Some(current) = self.settings.as_mut() {
                *current.scroll_mut() = next;
            }
            app.request_overlay_repaint();
        }
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn controls_stay_inside_the_right_content_column() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        let clip = content_clip_rect(modal);
        let list = view_button_rect(modal, 0);
        let grid = view_button_rect(modal, 1);
        let vim = view_button_rect(modal, 2);
        assert!(list.x + (list.w as i32) < grid.x);
        assert!(grid.x + (grid.w as i32) < vim.x);
        assert!(vim.x + vim.w as i32 <= clip.x + clip.w as i32);
        assert!(clip.x > modal.x && clip.y > modal.y);
    }

    #[test]
    fn sections_have_navigation_and_independent_scroll() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        for (index, section) in SettingsSection::ALL.into_iter().enumerate() {
            let nav = nav_item_rect(modal, index);
            assert!(nav.x >= modal.x);
            assert!(nav.y + nav.h as i32 <= modal.y + modal.h as i32);
            assert_eq!(SettingsSection::ALL[index], section);
        }
        assert_eq!(SettingsSection::default(), SettingsSection::Appearance);
    }

    #[test]
    fn update_section_controls_fit_inside_modal() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        let status = updates::update_status_rect(modal);
        let button = updates::update_button_rect(modal);
        let clip = content_clip_rect(modal);
        assert!(status.x >= clip.x && status.x + status.w as i32 <= clip.x + clip.w as i32);
        assert!(status.y >= clip.y && status.y + status.h as i32 <= done_rect(modal).y);
        assert!(button.y > status.y + status.h as i32);
        assert!(button.y + button.h as i32 <= done_rect(modal).y);
    }

    #[test]
    fn icon_pack_dropdown_fits_inside_modal() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        let control = icon_control_rect(modal);
        assert!(control.y + control.h as i32 <= modal.y + modal.h as i32);
        let popup = icon_popup_rect(&layout, modal, 0, 12);
        assert!(popup.y >= modal.y);
        assert!(popup.y + popup.h as i32 <= done_rect(modal).y);
    }
}
