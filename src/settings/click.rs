use super::*;

impl Files {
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
                            self.set_error(None);
                            self.set_notice(Some(if enabled {
                                "Vim hybrid enabled".into()
                            } else {
                                "Vim disabled".into()
                            }));
                            app.request_repaint(self.layout.status);
                        }
                        Err(error) => {
                            self.set_error(Some(format!("Could not save Vim mode: {error}")));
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
                                self.set_error(None);
                                self.set_notice(Some(format!("Default app: {name}")));
                            }
                            Err(error) => {
                                self.set_error(Some(error));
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
                            self.set_error(None);
                            self.set_notice(Some(format!("Terminal: {name}")));
                        }
                        Err(error) => {
                            self.set_error(Some(error));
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
}
