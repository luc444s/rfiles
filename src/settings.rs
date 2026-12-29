//! Real centered Settings modal: themes, view, thumbnails and default apps.
use crate::default_apps::{DefaultApps, CATEGORIES};
use crate::font::FontChoice;
use crate::gui::App;
use crate::rthumb::ThumbnailQuality;
use crate::state::{Files, Layout};
use crate::theme::Theme;
use crate::view::{self, ViewMode};
use rgui_core::Rect;

pub(crate) const THEME_ROWS: usize = 4;
pub(crate) const CONTENT_TOP: i32 = 62;
pub(crate) const CONTENT_BOTTOM: i32 = if cfg!(windows) { 1410 } else { 1510 };

#[derive(Clone, Default)]
pub(crate) struct SettingsModal {
    pub(crate) theme_scroll: usize,
    pub(crate) scroll: i32,
    pub(crate) font_dropdown_open: bool,
    pub(crate) font_search: String,
    pub(crate) icon_dropdown_open: bool,
    pub(crate) icon_list_offset: usize,
    pub(crate) icon_packs: std::sync::Arc<Vec<std::path::PathBuf>>,
}

pub(crate) const ICON_POPUP_ROWS: usize = 6;

pub(crate) fn icon_section_y(modal: Rect) -> i32 {
    modal.y + if cfg!(windows) { 1206 } else { 1306 }
}

pub(crate) fn icon_control_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + 20,
        icon_section_y(modal) + 30,
        modal.w.saturating_sub(40),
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

pub(crate) fn icon_popup_rect(
    layout: &Layout,
    modal: Rect,
    scroll: i32,
    option_count: usize,
) -> Rect {
    let control = icon_control_rect(modal);
    let anchor_y = control.y - scroll;
    let row_h = 28;
    let pad = 6;
    let rows = option_count.clamp(1, ICON_POPUP_ROWS);
    let height = pad * 2 + rows as i32 * row_h;
    let width = control.w as i32;
    let below = anchor_y + control.h as i32 + 4;
    let above = anchor_y - 4 - height;
    let max_y = (modal.y + modal.h as i32 - height - 10).min(layout.height - height - 10);
    let min_y = modal.y + 10;
    let y = if below <= max_y {
        below
    } else if above >= min_y {
        above
    } else {
        below.clamp(min_y, max_y.max(min_y))
    };
    Rect::new(control.x, y, width.max(0) as u32, height.max(0) as u32)
}

pub(crate) fn icon_popup_option_rect(popup: Rect, row: usize) -> Rect {
    Rect::new(
        popup.x + 6,
        popup.y + 6 + row as i32 * 28,
        popup.w.saturating_sub(12),
        26,
    )
}

pub(crate) fn modal_rect(layout: &Layout) -> Rect {
    let max_w = (layout.width - 24).max(1);
    let max_h = (layout.height - 24).max(1);
    let w = 520.min(max_w).max(1);
    let h = 720.min(max_h).max(1);
    Rect::new(
        (layout.width - w) / 2,
        (layout.height - h) / 2,
        w as u32,
        h as u32,
    )
}

pub(crate) fn content_top(modal: Rect) -> i32 {
    modal.y + CONTENT_TOP
}

pub(crate) fn content_bottom(_dropdown_open: bool) -> i32 {
    CONTENT_BOTTOM
}

pub(crate) fn max_scroll(modal: Rect, _dropdown_open: bool) -> i32 {
    let done = done_rect(modal);
    (modal.y + CONTENT_BOTTOM - (done.y - 12)).max(0)
}

pub(crate) fn close_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + modal.w as i32 - 38, modal.y + 10, 28, 28)
}

pub(crate) fn theme_list_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + 20, modal.y + 86, modal.w.saturating_sub(40), 152)
}

pub(crate) fn theme_row_rect(modal: Rect, row: usize) -> Rect {
    let list = theme_list_rect(modal);
    Rect::new(list.x, list.y + (row as i32) * 38, list.w, 34)
}

pub(crate) fn view_button_rect(modal: Rect, index: usize) -> Rect {
    let inner = modal.w.saturating_sub(40) as i32;
    let gap = 10;
    let width = ((inner - gap * 2) / 3).max(0);
    Rect::new(
        modal.x + 20 + (index as i32) * (width + gap),
        modal.y + 356,
        width as u32,
        32,
    )
}

#[cfg(test)]
mod vim_settings_tests {
    use super::*;

    #[test]
    fn vim_control_does_not_overlap_view_or_thumbnail_controls() {
        let modal = modal_rect(&Layout::new(760, 720, 0));
        let list = view_button_rect(modal, 0);
        let grid = view_button_rect(modal, 1);
        let vim = view_button_rect(modal, 2);
        assert!(list.x + (list.w as i32) < grid.x);
        assert!(grid.x + (grid.w as i32) < vim.x);
        assert!(vim.x + vim.w as i32 <= modal.x + modal.w as i32 - 20);
        assert!(vim.y + (vim.h as i32) < thumb_button_rect(modal, 0).y);
    }

    #[test]
    fn icon_pack_dropdown_fits_inside_modal() {
        let layout = Layout::new(760, 720, 0);
        let modal = modal_rect(&layout);
        let section = icon_section_y(modal);
        #[cfg(not(windows))]
        assert!(
            section
                > crate::resize_mode::button_rect(modal, 0).y
                    + crate::resize_mode::button_rect(modal, 0).h as i32
        );
        let control = icon_control_rect(modal);
        assert!(control.y + control.h as i32 <= modal.y + CONTENT_BOTTOM);
        let popup = icon_popup_rect(&layout, modal, 850, 12);
        assert!(popup.y >= modal.y);
        assert!(popup.y + popup.h as i32 <= modal.y + modal.h as i32);
    }
}

pub(crate) fn thumb_button_rect(modal: Rect, index: usize) -> Rect {
    let inner = modal.w.saturating_sub(40) as i32;
    let gap = 8;
    let width = ((inner - gap * 3) / 4).max(0);
    Rect::new(
        modal.x + 20 + (index as i32) * (width + gap),
        modal.y + 424,
        width as u32,
        32,
    )
}

pub(crate) fn disk_toggle_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + 20, modal.y + 466, 160, 28)
}

pub(crate) fn disk_minus_rect(modal: Rect) -> Rect {
    let right = modal.x + modal.w as i32 - 20;
    Rect::new(right - 158, modal.y + 466, 28, 28)
}

pub(crate) fn disk_value_rect(modal: Rect) -> Rect {
    let minus = disk_minus_rect(modal);
    Rect::new(minus.x + 36, modal.y + 466, 86, 28)
}

pub(crate) fn disk_plus_rect(modal: Rect) -> Rect {
    let value = disk_value_rect(modal);
    Rect::new(value.x + 94, modal.y + 466, 28, 28)
}

pub(crate) fn app_row_rect(modal: Rect, index: usize) -> Rect {
    Rect::new(
        modal.x + 20,
        modal.y + 532 + index as i32 * 28,
        modal.w.saturating_sub(40),
        26,
    )
}

pub(crate) fn scroll_minus_rect(modal: Rect) -> Rect {
    let right = modal.x + modal.w as i32 - 20;
    Rect::new(right - 158, modal.y + 840, 28, 28)
}

pub(crate) fn scroll_value_rect(modal: Rect) -> Rect {
    let minus = scroll_minus_rect(modal);
    Rect::new(minus.x + 36, modal.y + 840, 86, 28)
}

pub(crate) fn scroll_plus_rect(modal: Rect) -> Rect {
    let value = scroll_value_rect(modal);
    Rect::new(value.x + 94, modal.y + 840, 28, 28)
}

pub(crate) fn repeat_minus_rect(modal: Rect) -> Rect {
    let right = modal.x + modal.w as i32 - 20;
    Rect::new(right - 158, modal.y + 908, 28, 28)
}

pub(crate) fn repeat_value_rect(modal: Rect) -> Rect {
    let minus = repeat_minus_rect(modal);
    Rect::new(minus.x + 36, modal.y + 908, 86, 28)
}

pub(crate) fn repeat_plus_rect(modal: Rect) -> Rect {
    let value = repeat_value_rect(modal);
    Rect::new(value.x + 94, modal.y + 908, 28, 28)
}

pub(crate) fn window_bar_button_rect(modal: Rect, index: usize) -> Rect {
    let inner = modal.w.saturating_sub(40) as i32;
    let gap = 10;
    let width = ((inner - gap) / 2).max(0);
    Rect::new(
        modal.x + 20 + (index as i32) * (width + gap),
        modal.y + 980,
        width as u32,
        32,
    )
}

pub(crate) fn titlebar_row_rect(modal: Rect, index: usize) -> Rect {
    Rect::new(
        modal.x + 20,
        modal.y + 1064 + index as i32 * 36,
        modal.w.saturating_sub(40),
        30,
    )
}

pub(crate) fn titlebar_toggle_rect(modal: Rect, index: usize) -> Rect {
    let row = titlebar_row_rect(modal, index);
    Rect::new(row.x + row.w as i32 - 12 - 76, row.y + 4, 76, 22)
}

pub(crate) fn titlebar_left_rect(modal: Rect, index: usize) -> Rect {
    let toggle = titlebar_toggle_rect(modal, index);
    Rect::new(toggle.x - 70, toggle.y, 30, 22)
}

pub(crate) fn titlebar_right_rect(modal: Rect, index: usize) -> Rect {
    let toggle = titlebar_toggle_rect(modal, index);
    Rect::new(toggle.x - 36, toggle.y, 30, 22)
}

pub(crate) fn font_control_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + 20, modal.y + 278, modal.w.saturating_sub(40), 32)
}

pub(crate) fn font_popup_rect(
    layout: &Layout,
    modal: Rect,
    scroll: i32,
    option_count: usize,
) -> Rect {
    let control = font_control_rect(modal);
    let anchor_y = control.y - scroll;
    let row_h = 28;
    let pad = 6;
    let search_h = 28;
    let list_h = option_count.max(1) as i32 * row_h;
    let height = pad + search_h + 4 + list_h + pad;
    let width = control.w as i32;
    let below = anchor_y + control.h as i32 + 4;
    let above = anchor_y - 4 - height;
    let y = if below + height <= layout.height - 8 {
        below
    } else if above >= 8 {
        above
    } else {
        below.min(layout.height - height - 8).max(8)
    };
    Rect::new(control.x, y, width.max(0) as u32, height.max(0) as u32)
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
        let popup = font_popup_rect(layout, modal, settings.scroll, FontChoice::ALL.len());
        Some(modal.union(popup))
    } else if settings.icon_dropdown_open {
        let popup = icon_popup_rect(layout, modal, settings.scroll, icon_option_count(settings));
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

pub(crate) fn default_button_rect(modal: Rect) -> Rect {
    Rect::new(modal.x + 20, modal.y + modal.h as i32 - 18 - 30, 154, 30)
}

pub(crate) fn done_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + modal.w as i32 - 20 - 96,
        modal.y + modal.h as i32 - 18 - 30,
        96,
        30,
    )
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
            theme_scroll,
            scroll: 0,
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
            self.notice = None;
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
            self.notice = None;
            app.request_repaint(self.layout.status);
            return;
        };
        self.fonts = fonts;
        self.font_choice = choice;
        if let Err(error) = choice.save_preference() {
            self.error = Some(format!("Could not save font: {error}"));
            self.notice = None;
        }
        for region in self.layout.regions() {
            app.request_repaint(region);
        }
        app.request_overlay_repaint();
        app.request_repaint(self.layout.status);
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
            self.notice = None;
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
            self.notice = None;
        }
        #[cfg(windows)]
        app.set_borderless(!bar.is_native());
        #[cfg(not(windows))]
        {
            self.error = None;
            self.notice = Some("Restart rfiles to apply the selected window bar".into());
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
            self.notice = None;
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
            self.notice = None;
            app.request_repaint(self.layout.status);
        }
        app.request_overlay_repaint();
    }

    fn set_as_default(&mut self, app: &mut App) {
        match crate::defaults::set_as_default() {
            Ok(()) => {
                self.error = None;
                self.notice = Some("rfiles set as default file picker and manager".into());
            }
            Err(error) => {
                self.error = Some(format!("Set as default: {error}"));
                self.notice = None;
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
            self.notice = None;
        }
        if let Err(error) = view::save_zoom_preference(self.grid_zoom) {
            self.error = Some(format!("Could not save icon size: {error}"));
            self.notice = None;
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
        #[cfg(not(windows))]
        if rect.contains(x, y) && default_button_rect(rect).contains(x, y) {
            self.set_as_default(app);
            return;
        }
        if !rect.contains(x, y) || close_rect(rect).contains(x, y) || done_rect(rect).contains(x, y)
        {
            self.close_settings(app);
            return;
        }
        let content_y = y + modal.scroll as f64;
        let hit = |r: Rect| r.contains(x, content_y);
        if modal.font_dropdown_open {
            let popup = font_popup_rect(
                &self.layout,
                rect,
                modal.scroll,
                crate::font::FontChoice::ALL.len(),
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
            if hit(font_control_rect(rect)) {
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
            let popup = icon_popup_rect(&self.layout, rect, modal.scroll, total);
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
        if theme_list_rect(rect).contains(x, content_y) {
            if let Some(row) = (0..THEME_ROWS).find(|row| hit(theme_row_rect(rect, *row))) {
                if let Some(theme) = Theme::at(modal.theme_scroll + row) {
                    self.apply_theme(app, theme);
                }
            }
            return;
        }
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
                    self.notice = Some(if enabled {
                        "Vim hybrid enabled".into()
                    } else {
                        "Vim disabled".into()
                    });
                    app.request_repaint(self.layout.status);
                }
                Err(error) => {
                    self.error = Some(format!("Could not save Vim mode: {error}"));
                    self.notice = None;
                    app.request_repaint(self.layout.status);
                }
            }
            app.request_overlay_repaint();
            return;
        }
        for (index, quality) in ThumbnailQuality::ALL.into_iter().enumerate() {
            if hit(thumb_button_rect(rect, index)) {
                self.cycle_thumbnail_quality(app, quality);
                return;
            }
        }
        if hit(disk_toggle_rect(rect)) {
            self.toggle_thumbnail_disk_cache(app);
            return;
        }
        if hit(disk_minus_rect(rect)) {
            self.adjust_thumbnail_disk_bytes(app, false);
            return;
        }
        if hit(disk_plus_rect(rect)) {
            self.adjust_thumbnail_disk_bytes(app, true);
            return;
        }
        for index in 0..CATEGORIES.len() {
            if hit(app_row_rect(rect, index)) {
                match self.default_apps.cycle(index) {
                    Ok(name) => {
                        self.error = None;
                        self.notice = Some(format!("Default app: {name}"));
                    }
                    Err(error) => {
                        self.error = Some(error);
                        self.notice = None;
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
                    self.notice = Some(format!("Terminal: {name}"));
                }
                Err(error) => {
                    self.error = Some(error);
                    self.notice = None;
                }
            }
            app.request_repaint(self.layout.status);
            app.request_overlay_repaint();
            return;
        }
        if hit(scroll_minus_rect(rect)) {
            self.adjust_scroll_speed(app, -(crate::scroll::STEP as i32));
            return;
        }
        if hit(scroll_plus_rect(rect)) {
            self.adjust_scroll_speed(app, crate::scroll::STEP as i32);
            return;
        }
        if hit(repeat_minus_rect(rect)) {
            self.adjust_key_repeat(app, -1);
            return;
        }
        if hit(repeat_plus_rect(rect)) {
            self.adjust_key_repeat(app, 1);
            return;
        }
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
        for (index, action) in crate::titlebar::TitlebarAction::ALL.into_iter().enumerate() {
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
        if hit(font_control_rect(rect)) {
            if let Some(current) = self.settings.as_mut() {
                current.font_dropdown_open = true;
                current.font_search.clear();
            }
            self.sync_overlay(app);
            app.request_overlay_repaint();
            return;
        }
        if hit(icon_control_rect(rect)) {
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
        let max_page = max_scroll(rect, false);
        if code == 104 || code == 109 {
            let delta = if code == 104 { -80 } else { 80 };
            let next = (modal.scroll + delta).clamp(0, max_page);
            if next != modal.scroll {
                if let Some(current) = self.settings.as_mut() {
                    current.scroll = next;
                }
                app.request_overlay_repaint();
            }
            return;
        }
        let max_scroll = Theme::count().saturating_sub(THEME_ROWS);
        let next = match code {
            103 => modal.theme_scroll.saturating_sub(1),
            108 => modal.theme_scroll.saturating_add(1).min(max_scroll),
            _ => return,
        };
        if next != modal.theme_scroll {
            if let Some(current) = self.settings.as_mut() {
                current.theme_scroll = next;
            }
            app.request_overlay_repaint();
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
        if modal.icon_dropdown_open {
            let total = icon_option_count(&modal);
            let popup = icon_popup_rect(&self.layout, rect, modal.scroll, total);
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
        let theme_max = Theme::count().saturating_sub(THEME_ROWS);
        if theme_max > 0 && theme_list_rect(rect).contains(x, y + modal.scroll as f64) {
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
        let max_page = max_scroll(rect, modal.font_dropdown_open);
        if max_page > 0 {
            let delta = (dy * self.scroll_speed as f64).round() as i32;
            self.scroll_settings_by(app, delta);
        }
        true
    }

    pub(crate) fn scroll_settings_by(&mut self, app: &mut App, delta: i32) {
        let Some(modal) = self.settings.clone() else {
            return;
        };
        let rect = modal_rect(&self.layout);
        let max_page = max_scroll(rect, modal.font_dropdown_open);
        let next = (modal.scroll + delta).clamp(0, max_page);
        if next != modal.scroll {
            if let Some(current) = self.settings.as_mut() {
                current.scroll = next;
            }
            app.request_overlay_repaint();
        }
    }
}
