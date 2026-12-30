use super::*;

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

    pub(super) fn apply_theme(&mut self, app: &mut App, theme: Theme) {
        if theme == self.theme {
            return;
        }
        self.theme = theme;
        app.set_background(theme.palette().list);
        if let Err(error) = theme.save_preference() {
            self.set_error(Some(format!("Could not save theme: {error}")));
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
            self.set_error(Some("Could not load selected font".into()));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return;
        };
        self.fonts = fonts;
        self.font_choice = choice;
        if let Err(error) = choice.save_preference() {
            self.set_error(Some(format!("Could not save font: {error}")));
            self.set_notice(None);
        }
        for region in self.layout.regions() {
            app.request_repaint(region);
        }
        app.request_overlay_repaint();
        app.request_repaint(self.layout.status);
    }

    pub(super) fn adjust_notice_timeout(&mut self, app: &mut App, delta: i32) {
        let next = (self.notice_timeout as i32 + delta).clamp(
            crate::view::MIN_NOTICE_TIMEOUT as i32,
            crate::view::MAX_NOTICE_TIMEOUT as i32,
        ) as u32;
        if next == self.notice_timeout {
            return;
        }
        self.notice_timeout = next;
        if let Err(error) = crate::view::save_notice_timeout_preference(next) {
            self.set_error(Some(format!("Could not save notification timeout: {error}")));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        } else if self.notice.is_some() {
            self.notice_deadline =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(next as u64));
        }
        app.request_overlay_repaint();
    }
    pub(super) fn adjust_key_repeat(&mut self, app: &mut App, delta: i32) {
        let next = (self.key_repeat_rate as i32 + delta).clamp(
            crate::key_repeat::MIN_RATE as i32,
            crate::key_repeat::MAX_RATE as i32,
        ) as u32;
        if next == self.key_repeat_rate {
            return;
        }
        self.key_repeat_rate = next;
        if let Err(error) = crate::key_repeat::save_preference(next) {
            self.set_error(Some(format!("Could not save key repeat rate: {error}")));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        }
        app.request_overlay_repaint();
    }

    pub(super) fn apply_window_bar(&mut self, app: &mut App, bar: crate::window_bar::WindowBar) {
        if bar == self.window_bar {
            return;
        }
        self.window_bar = bar;
        if let Err(error) = bar.save_preference() {
            self.set_error(Some(format!("Could not save window bar: {error}")));
            self.set_notice(None);
        }
        #[cfg(windows)]
        app.set_borderless(!bar.is_native());
        #[cfg(not(windows))]
        {
            self.set_error(None);
            self.set_notice(Some("Restart rfiles to apply the selected window bar".into()));
        }
        self.update_move_zone(app);
        for region in self.layout.regions() {
            app.request_repaint(region);
        }
        app.request_overlay_repaint();
        app.request_repaint(self.layout.status);
    }

    pub(super) fn commit_titlebar(&mut self, app: &mut App) {
        if let Err(error) = self.titlebar.save_preference() {
            self.set_error(Some(format!("Could not save titlebar controls: {error}")));
            self.set_notice(None);
        }
        self.update_move_zone(app);
        app.request_repaint(self.layout.top);
        app.request_overlay_repaint();
    }

    pub(super) fn adjust_scroll_speed(&mut self, app: &mut App, delta: i32) {
        let next = (self.scroll_speed as i32 + delta).clamp(
            crate::scroll::MIN_SPEED as i32,
            crate::scroll::MAX_SPEED as i32,
        ) as u32;
        if next == self.scroll_speed {
            return;
        }
        self.scroll_speed = next;
        if let Err(error) = crate::scroll::save_preference(next) {
            self.set_error(Some(format!("Could not save scroll speed: {error}")));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        }
        app.request_overlay_repaint();
    }

    pub(super) fn set_as_default(&mut self, app: &mut App) {
        match crate::defaults::set_as_default() {
            Ok(()) => {
                self.set_error(None);
                self.set_notice(Some("rfiles set as default file picker and manager".into()));
            }
            Err(error) => {
                self.set_error(Some(format!("Set as default: {error}")));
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
            self.set_error(Some(format!("Could not save view mode: {error}")));
            self.set_notice(None);
        }
        if let Err(error) = crate::view::save_zoom_preference(self.grid_zoom) {
            self.set_error(Some(format!("Could not save icon size: {error}")));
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
}
