use super::*;
use crate::state::PickerPurpose;

impl Files {
    pub(crate) fn handle_settings_color_drag(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(modal) = self.settings.as_ref() else { return; };
        if modal.section != SettingsSection::Appearance
            || modal.theme_tab != ThemeTab::Colors
            || modal.color_json_mode
        {
            return;
        }
        let rect = modal_rect(&self.layout);
        let drag = modal.color_drag;
        let hue = modal.color_hue;
        let role = modal.color_role;
        let selected = self.palette.get(role).unwrap();
        let content_y = y + modal.scroll() as f64;
        let color = match drag {
            1 => {
                let sv = colors::sv(rect);
                let s = ((x - sv.x as f64) / sv.w as f64).clamp(0.0, 1.0) as f32;
                let v = (1.0 - (content_y - sv.y as f64) / sv.h as f64).clamp(0.0, 1.0) as f32;
                colors::from_hsv(hue, s, v)
            }
            2 => {
                let bar = colors::hue(rect);
                let h = ((x - bar.x as f64) / bar.w as f64).clamp(0.0, 1.0) as f32;
                let (_, s, v) = colors::to_hsv(selected);
                if let Some(modal) = self.settings.as_mut() {
                    modal.color_hue = h;
                }
                colors::from_hsv(h, s, v)
            }
            3..=5 => {
                let channel = (drag - 3) as usize;
                let slider = colors::slider(rect, channel);
                let value = (((x - slider.x as f64) / slider.w as f64).clamp(0.0, 1.0) * 255.0)
                    .round() as u8;
                let mut components = [selected.r, selected.g, selected.b];
                components[channel] = value;
                rgui_core::Color::rgb(components[0], components[1], components[2])
            }
            _ => return,
        };
        if self.settings.as_ref().is_some_and(|modal| modal.color_before.is_none()) {
            if let Some(modal) = self.settings.as_mut() {
                modal.color_before = Some(selected);
            }
        }
        if let Some(modal) = self.settings.as_mut() {
            modal.color_hex_focus = false;
        }
        self.set_editor_color(app, color);
    }

    pub(crate) fn handle_settings_json_drag(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(modal) = self.settings.as_ref() else { return; };
        if modal.section != SettingsSection::Appearance
            || modal.theme_tab != ThemeTab::Colors
            || !modal.color_json_mode
        {
            return;
        }
        let rect = modal_rect(&self.layout);
        let editor = colors::json_editor(rect);
        let content_y = y + modal.scroll() as f64;
        let lines = modal.color_json_text.split('\n').count();
        let (_, max_scroll, _) = colors::json_scroll_thumb(editor, lines, modal.color_json_scroll);
        let mut scroll = modal.color_json_scroll.min(max_scroll);
        if content_y > (editor.y + editor.h as i32) as f64 && scroll < max_scroll {
            scroll = (scroll + 1).min(max_scroll);
        } else if content_y < editor.y as f64 && scroll > 0 {
            scroll -= 1;
        }
        let cursor = colors::json_cursor_at(editor, x, content_y, &modal.color_json_text, scroll);
        if let Some(modal) = self.settings.as_mut() {
            modal.color_json_scroll = scroll;
            modal.color_json_cursor = cursor;
            modal.color_json_focus = true;
            modal.color_json_menu = None;
        }
        app.request_overlay_repaint();
    }

    pub(crate) fn handle_settings_json_scroll_drag(&mut self, app: &mut App, _x: f64, y: f64) {
        let Some(modal) = self.settings.as_ref() else { return; };
        if modal.section != SettingsSection::Appearance
            || modal.theme_tab != ThemeTab::Colors
            || !modal.color_json_mode
        {
            return;
        }
        let rect = modal_rect(&self.layout);
        let editor = colors::json_editor(rect);
        let lines = modal.color_json_text.split('\n').count();
        let (_, max_scroll, _) = colors::json_scroll_thumb(editor, lines, modal.color_json_scroll);
        if max_scroll == 0 {
            return;
        }
        let track = colors::json_scroll_track(editor);
        let content_y = y + modal.scroll() as f64;
        let fraction = ((content_y - track.y as f64) / track.h as f64).clamp(0.0, 1.0);
        let scroll = (fraction * max_scroll as f64).round() as usize;
        if let Some(modal) = self.settings.as_mut() {
            modal.color_json_scroll = scroll;
            modal.color_json_focus = true;
            modal.color_json_menu = None;
        }
        app.request_overlay_repaint();
    }

    pub(crate) fn handle_settings_right_click(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(modal) = self.settings.as_ref() else { return; };
        if modal.section != SettingsSection::Appearance
            || modal.theme_tab != ThemeTab::Colors
            || !modal.color_json_mode
        {
            return;
        }
        let rect = modal_rect(&self.layout);
        let content_y = y + modal.scroll() as f64;
        let editor = colors::json_editor(rect);
        if editor.contains(x, content_y) {
            let cursor = colors::json_cursor_at(editor, x, content_y, &modal.color_json_text,
                modal.color_json_scroll);
            if let Some(modal) = self.settings.as_mut() {
                modal.color_json_focus = true;
                modal.color_json_cursor = cursor;
                modal.color_json_anchor = None;
                modal.color_json_menu = Some((x as i32, content_y as i32));
                modal.color_json_error.clear();
            }
            app.request_overlay_repaint();
        }
    }

    fn handle_json_menu_action(&mut self, app: &mut App, index: usize) {
        let Some(modal) = self.settings.as_ref() else { return; };
        let text = modal.color_json_text.clone();
        let cursor = modal.color_json_cursor.min(text.chars().count());
        let selection = colors::json_selection_range(&text, modal.color_json_anchor, cursor);
        let mut new_text = text.clone();
        let mut new_cursor = cursor;
        let mut new_anchor = modal.color_json_anchor;
        match index {
            0 | 1 => {
                if let Some((start, end)) = selection {
                    let selected: String = text.chars().skip(start).take(end - start).collect();
                    app.set_clipboard_text(&selected);
                    if index == 0 {
                        colors::json_replace_range(&mut new_text, start, end, "", &mut new_cursor);
                        new_anchor = None;
                    }
                }
            }
            2 => {
                if let Some(clip) = app.clipboard_text() {
                    let paste: String = clip
                        .replace("\r\n", "\n")
                        .replace('\r', "")
                        .chars()
                        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
                        .collect();
                    let room = (16 * 1024usize).saturating_sub(new_text.len());
                    let paste: String = paste.chars().take(room).collect();
                    let (start, end) = selection.unwrap_or((cursor, cursor));
                    colors::json_replace_range(&mut new_text, start, end, &paste, &mut new_cursor);
                    new_anchor = None;
                }
            }
            3 => {
                new_anchor = Some(0);
                new_cursor = text.chars().count();
            }
            _ => {}
        }
        if let Some(modal) = self.settings.as_mut() {
            modal.color_json_text = new_text;
            modal.color_json_cursor = new_cursor;
            modal.color_json_anchor = new_anchor;
            modal.color_json_dragging = false;
            modal.color_json_menu = None;
            modal.color_json_error.clear();
        }
        app.request_overlay_repaint();
    }

    pub(crate) fn handle_settings_click(
        &mut self,
        app: &mut App,
        x: f64,
        y: f64,
        shift: bool,
    ) {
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
                let reset_tab = section == SettingsSection::Appearance
                    && modal.theme_tab != ThemeTab::Themes;
                if section != modal.section || reset_tab {
                    self.discard_icon_dialog();
                    if let Some(current) = self.settings.as_mut() {
                        current.section = section;
                        if section == SettingsSection::Appearance {
                            current.theme_tab = ThemeTab::Themes;
                        }
                        current.icon_editor = false;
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
        for tab in [ThemeTab::Colors, ThemeTab::Icons] {
            if theme_subitem_rect(rect, tab).contains(x, y) {
                if modal.section != SettingsSection::Appearance || modal.theme_tab != tab {
                    self.discard_icon_dialog();
                    if let Some(current) = self.settings.as_mut() {
                        current.section = SettingsSection::Appearance;
                        current.theme_tab = tab;
                        current.icon_editor = false;
                        current.icon_dialog = None;
                        current.close_dropdowns();
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                }
                return;
            }
        }
        let scroll = modal.scroll();
        let content_y = y + scroll as f64;
        let hit = |r: Rect| r.contains(x, content_y);
        if modal.section == SettingsSection::Appearance
            && modal.theme_tab == ThemeTab::Colors
            && modal.color_json_mode
        {
            if let Some(position) = modal.color_json_menu {
                let menu = colors::json_menu_rect(rect, position, 4);
                if menu.contains(x, content_y) {
                    let item = (0..4)
                        .find(|index| colors::json_menu_item(menu, *index).contains(x, content_y));
                    if let Some(index) = item {
                        self.handle_json_menu_action(app, index);
                    } else if let Some(current) = self.settings.as_mut() {
                        current.color_json_menu = None;
                    }
                    app.request_overlay_repaint();
                    return;
                }
                if let Some(current) = self.settings.as_mut() {
                    current.color_json_menu = None;
                }
            }
        }
        if modal.theme_dropdown_open {
            let total = Theme::count();
            let visible = total.min(ICON_POPUP_ROWS);
            let popup = theme_popup_rect(&self.layout, rect, modal.scroll(), total);
            for row in 0..visible {
                if icon_popup_option_rect(popup, row).contains(x, y) {
                    let choice = modal.theme_list_offset + row;
                    if let Some(theme) = Theme::at(choice) {
                        self.apply_theme(app, theme);
                    }
                    if let Some(current) = self.settings.as_mut() {
                        current.theme_dropdown_open = false;
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                    return;
                }
            }
            if theme_control_rect(rect).contains(x, content_y) {
                if let Some(current) = self.settings.as_mut() {
                    current.theme_dropdown_open = false;
                }
                self.sync_overlay(app);
                app.request_overlay_repaint();
                return;
            }
            if let Some(current) = self.settings.as_mut() {
                current.theme_dropdown_open = false;
            }
            self.sync_overlay(app);
            app.request_overlay_repaint();
            return;
        }
        if modal.font_dropdown_open {
            let popup = font_popup_rect(
                &self.layout,
                rect,
                modal.theme_tab_scroll[ThemeTab::Themes.index()],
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
            let popup = icon_popup_rect_tab(
                &self.layout,
                rect,
                modal.scroll(),
                total,
                modal.theme_tab,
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
                if modal.theme_tab == ThemeTab::Colors {
                    self.handle_color_click(app,rect,x,content_y,shift);
                    return;
                }
                if modal.theme_tab == ThemeTab::Icons {
                    self.handle_icon_click(app,rect,x,
                        if modal.icon_color.is_some() || modal.icon_editor { y } else { content_y });
                    return;
                }
                if hit(appearance::theme_control_rect(rect)) {
                    let total = Theme::count();
                    if let Some(current) = self.settings.as_mut() {
                        current.theme_dropdown_open = true;
                        current.font_dropdown_open = false;
                        current.icon_dropdown_open = false;
                        let selected = (0..total)
                            .find(|index| Theme::at(*index) == Some(self.theme))
                            .unwrap_or(0);
                        let max_offset = total.saturating_sub(ICON_POPUP_ROWS);
                        current.theme_list_offset = selected
                            .saturating_sub(ICON_POPUP_ROWS / 2)
                            .min(max_offset);
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                } else if hit(font_control_rect(rect)) {
                    if let Some(current) = self.settings.as_mut() {
                        current.font_dropdown_open = true;
                        current.theme_dropdown_open = false;
                        current.icon_dropdown_open = false;
                        current.font_search.clear();
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                } else if hit(icon_control_rect(rect)) {
                    if let Some(current) = self.settings.as_mut() {
                        current.icon_dropdown_open = true;
                        current.theme_dropdown_open = false;
                        current.font_dropdown_open = false;
                        let total = 1 + current.icon_packs.len();
                        let max_offset = total.saturating_sub(ICON_POPUP_ROWS);
                        let selected = icon_selected_index(current);
                        current.icon_list_offset =
                            selected.saturating_sub(ICON_POPUP_ROWS / 2).min(max_offset);
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                } else if hit(appearance::manage_rect(rect)) || hit(appearance::colors_edit_rect(rect)) {
                    if let Some(modal) = self.settings.as_mut() {
                        modal.theme_tab = if hit(appearance::manage_rect(rect)) { ThemeTab::Icons } else { ThemeTab::Colors };
                    }
                    app.request_overlay_repaint();
                } else if hit(appearance::colors_reset_rect(rect)) {
                    self.palette = self.theme.palette();
                    self.persist_editor_colors(app);
                    app.set_background(self.palette.list);
                    for region in self.layout.regions() { app.request_repaint(region); }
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

impl Files {
    fn refresh_icon_packs(&mut self, app: &mut App) {
        if let Some(modal) = self.settings.as_mut() {
            modal.icon_packs = std::sync::Arc::new(crate::icon_commands::installed().unwrap_or_default());
        }
        for region in self.layout.regions() { app.request_repaint(region); }
        app.request_overlay_repaint();
    }

    fn handle_icon_click(&mut self, app: &mut App, rect: Rect, x: f64, y: f64) {
        use icons as i;
        let hit = |r: Rect| r.contains(x,y);
        let snapshot = self.settings.as_ref().unwrap().clone();
        if let Some(dialog) = snapshot.icon_color {
            let bounds = i::dialog(rect);
            if hit(i::dialog_button(rect,1)) {
                self.settings.as_mut().unwrap().icon_color = None;
            } else if hit(i::dialog_button(rect,0)) {
                let name = crate::external_icons::current()
                    .and_then(|path|path.parent()?.file_name()?.to_str().map(str::to_owned))
                    .unwrap_or_else(||"Custom".into());
                let role = snapshot.icon_role;
                let result = if dialog.mode == 3 {
                    crate::custom_icons::set_map(&name,role,&dialog.source,&dialog.target)
                } else if let Some(color) = crate::theme::colors::parse_hex(&dialog.hex) {
                    crate::custom_icons::recolor(&name,role,Some(color),None)
                } else { Err("invalid #RRGGBB color".into()) };
                match result {
                    Ok(()) => {
                        let _ = crate::external_icons::reload();
                        self.settings.as_mut().unwrap().icon_color = None;
                        self.refresh_icon_packs(app);
                    }
                    Err(error) => self.settings.as_mut().unwrap().icon_color.as_mut().unwrap().error = error,
                }
            } else if dialog.mode != 3 && y >= (bounds.y+52) as f64 && y < (bounds.y+172) as f64
                && x >= (bounds.x+18) as f64 && x < (bounds.x+178) as f64 {
                let color = crate::theme::colors::parse_hex(&dialog.hex)
                    .unwrap_or(rgui_core::Color::rgb(88,166,224));
                let (h,s,v) = colors::to_hsv(color);
                let color = if y < (bounds.y+148) as f64 {
                    colors::from_hsv(h,((x-(bounds.x+18) as f64)/160.0).clamp(0.0,1.0) as f32,
                        (1.0-(y-(bounds.y+52) as f64)/96.0).clamp(0.0,1.0) as f32)
                } else {
                    colors::from_hsv(((x-(bounds.x+18) as f64)/160.0).clamp(0.0,1.0) as f32,s,v)
                };
                self.settings.as_mut().unwrap().icon_color.as_mut().unwrap().hex =
                    format!("#{:02x}{:02x}{:02x}",color.r,color.g,color.b);
            } else if dialog.mode == 3 {
                if y >= (bounds.y+58) as f64 && y < (bounds.y+100) as f64 {
                    let name = crate::external_icons::current()
                        .and_then(|path|path.parent()?.file_name()?.to_str().map(str::to_owned))
                        .unwrap_or_else(||"Custom".into());
                    if let Ok(colors) = crate::custom_icons::colors(&name,snapshot.icon_role) {
                        if colors.is_empty() { return; }
                        let index = colors.iter().position(|color| *color == dialog.source).unwrap_or(0);
                        if let Some(color) = colors.get((index+1)%colors.len()) {
                            self.settings.as_mut().unwrap().icon_color.as_mut().unwrap().source = color.clone();
                        }
                    }
                } else if y >= (bounds.y+100) as f64 && y < (bounds.y+150) as f64 {
                    self.settings.as_mut().unwrap().icon_color.as_mut().unwrap().focus = 1;
                }
            }
            app.request_overlay_repaint();
            return;
        }
        if snapshot.icon_editor {
            let editor = i::editor(rect);
            if hit(i::editor_close(rect)) || !editor.contains(x, y) {
                if let Some(modal) = self.settings.as_mut() {
                    modal.icon_editor = false;
                }
                app.request_overlay_repaint();
                return;
            }
            let pack_name = crate::external_icons::current()
                .and_then(|path|path.parent()?.file_name()?.to_str().map(str::to_owned))
                .unwrap_or_else(|| "Custom".into());
            let role = snapshot.icon_role;
            for index in 0..7 {
                if hit(i::editor_action(rect,index)) {
                    self.handle_icon_editor_action(app, &pack_name, role, index);
                    app.request_overlay_repaint();
                    return;
                }
            }
            app.request_overlay_repaint();
            return;
        }
        if hit(i::pack(rect)) {
            if let Some(modal) = self.settings.as_mut() {
                modal.icon_dropdown_open = true;
                let total = 1+modal.icon_packs.len();
                modal.icon_list_offset = icon_selected_index(modal).saturating_sub(2)
                    .min(total.saturating_sub(ICON_POPUP_ROWS));
            }
            app.request_overlay_repaint();
            return;
        }
        let pack_name = crate::external_icons::current()
            .and_then(|path|path.parent()?.file_name()?.to_str().map(str::to_owned))
            .unwrap_or_else(|| "Custom".into());
        if hit(i::action(rect,0)) {
            let name = format!("Custom{}",snapshot.icon_packs.len()+1);
            let result = crate::custom_icons::create(&name);
            match result {
                Ok(()) => {
                    self.open_icon_dialog(0);
                    let dialog = self.settings.as_mut().unwrap().icon_dialog.as_mut().unwrap();
                    dialog.pack = name;
                    dialog.created_pack = true;
                    dialog.created_name = dialog.pack.clone();
                    self.spawn_icon_picker(app, PickerPurpose::IconSvg);
                }
                Err(error) => self.status_notice(app,&error),
            }
            app.request_overlay_repaint();
        } else if hit(i::action(rect,1)) {
            self.open_icon_dialog(0);
            let dialog = self.settings.as_mut().unwrap().icon_dialog.as_mut().unwrap();
            dialog.pack.clear();
            self.spawn_icon_picker(app, PickerPurpose::IconPackPath);
        } else if hit(i::action(rect,2)) {
            let result = crate::custom_icons::delete(&pack_name);
            if result.is_ok() { let _ = crate::external_icons::reset_native(); }
            self.status_notice(app,&result.map(|()|format!("Deleted {pack_name}"))
                .unwrap_or_else(|error|error));
            self.refresh_icon_packs(app);
        } else if hit(i::action(rect,3)) {
            let result = crate::external_icons::select_installed("Geometrized");
            self.status_notice(app,&result.map(|()|"Geometrized icons active".to_owned()).unwrap_or_else(|error|error));
            self.refresh_icon_packs(app);
        } else if hit(i::action(rect,4)) {
            let _ = crate::external_icons::reset_native();
            self.refresh_icon_packs(app);
        } else {
            for index in 0..25 {
                if hit(i::tile(rect,index)) {
                    if index == 24 {
                        self.open_icon_dialog(0);
                        self.spawn_icon_picker(app, PickerPurpose::IconSvg);
                    } else if let Some(modal) = self.settings.as_mut() {
                        modal.icon_role = index;
                        modal.icon_editor = true;
                        modal.icon_color = None;
                    }
                    app.request_overlay_repaint();
                    return;
                }
            }
        }
    }

    fn handle_icon_editor_action(
        &mut self,
        app: &mut App,
        pack_name: &str,
        role: usize,
        index: usize,
    ) {
        let direct_override = crate::custom_icons::override_pack(pack_name)
            && !matches!(pack_name, "RFiles" | "Geometrized");
        match index {
            0 => {
                self.open_icon_dialog(role);
                self.spawn_icon_picker(app, PickerPurpose::IconSvg);
            }
            1 | 2 => {
                let result = if direct_override {
                    crate::custom_icons::set_tint(pack_name,role,index == 2)
                        .and_then(|()| if index == 1 {
                            crate::custom_icons::set_single(pack_name,role,None)
                        } else { Ok(()) })
                } else {
                    crate::custom_icons::duplicate_to_custom(pack_name,role,&self.palette)
                        .and_then(|name| {
                            crate::custom_icons::set_tint(&name,role,index == 2)?;
                            let _ = crate::external_icons::select_installed(&name);
                            Ok(())
                        })
                };
                self.status_notice(app,&result.map(|()|"Icon color mode updated".to_owned())
                    .unwrap_or_else(|error|error));
                let _ = crate::external_icons::reload();
                self.refresh_icon_packs(app);
            }
            3 | 4 => {
                let target = if direct_override {
                    Ok(pack_name.to_owned())
                } else {
                    crate::custom_icons::duplicate_to_custom(pack_name,role,&self.palette)
                };
                match target {
                    Ok(name) => {
                        if !direct_override {
                            let _ = crate::external_icons::select_installed(&name);
                        }
                        let source = crate::custom_icons::colors(&name,role).ok()
                            .and_then(|colors|colors.first().cloned()).unwrap_or_default();
                        self.settings.as_mut().unwrap().icon_color = Some(IconColorDialog {
                            mode: if index == 3 { 2 } else { 3 },
                            hex: "#58a6e0".into(),source,target:"#58a6e0".into(),
                            error:String::new(),focus:0,
                        });
                        self.refresh_icon_packs(app);
                    }
                    Err(error) => self.status_notice(app,&error),
                }
            }
            5 => {
                let result = crate::custom_icons::duplicate_to_custom(pack_name,role,&self.palette)
                    .and_then(|name| {
                        crate::custom_icons::geometrize(&name,role)?;
                        let _ = crate::external_icons::select_installed(&name);
                        Ok(())
                    });
                self.status_notice(app,&result.map(|()|"Icon geometrized".to_owned()).unwrap_or_else(|error|error));
                let _ = crate::external_icons::reload();
                self.refresh_icon_packs(app);
            }
            6 => {
                let result = crate::custom_icons::restore(pack_name,role);
                self.status_notice(app,&result.map(|()|"Restored native icon".to_owned()).unwrap_or_else(|error|error));
                if crate::external_icons::reload().is_err() {
                    let _ = crate::external_icons::reset_native();
                }
                self.refresh_icon_packs(app);
            }
            _ => self.status_notice(app,"Select Replace SVG to provide editable source colors"),
        }
    }

    pub(super) fn open_icon_dialog(&mut self, role: usize) {
        let pack = crate::external_icons::current()
            .and_then(|path|path.parent()?.file_name()?.to_str().map(str::to_owned))
            .filter(|name|crate::custom_icons::user_pack(name))
            .unwrap_or_else(||"Custom".into());
        if let Some(modal) = self.settings.as_mut() {
            modal.icon_dialog = Some(IconDialog { pack,role,..Default::default() });
        }
    }

    pub(super) fn spawn_icon_picker(&mut self, app: &mut App, purpose: PickerPurpose) {
        if self.pending_pick.is_some() {
            return;
        }
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.discard_icon_dialog();
            self.status_notice(app, "icons: could not create picker wake channel");
            return;
        };
        let (title, accept) = match purpose {
            PickerPurpose::IconSvg => ("Select SVG", "Select SVG"),
            PickerPurpose::IconPackPath => ("Select icon pack", "Select"),
            PickerPurpose::IconPackLicense => ("Select license file", "Select"),
        };
        match crate::picker::spawn_picker(
            title,
            accept,
            self.current.clone(),
            self.pick_sender.clone(),
            wake,
        ) {
            Ok(()) => self.pending_pick = Some(purpose),
            Err(error) => {
                self.discard_icon_dialog();
                self.status_notice(app, &format!("icons: {error}"));
            }
        }
        app.request_overlay_repaint();
    }

    pub(crate) fn handle_pick_result(&mut self, app: &mut App, result: crate::picker::PickResult) {
        let Some(purpose) = self.pending_pick.take() else {
            return;
        };
        let Some(dialog) = self
            .settings
            .as_ref()
            .and_then(|modal| modal.icon_dialog.clone())
        else {
            return;
        };
        if let Some(error) = result.error {
            self.discard_icon_dialog();
            self.status_notice(app, &format!("icons: {error}"));
            app.request_overlay_repaint();
            return;
        }
        let Some(path) = result.paths.first().cloned() else {
            self.discard_icon_dialog();
            app.request_overlay_repaint();
            return;
        };
        match purpose {
            PickerPurpose::IconSvg => {
                if !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
                {
                    self.discard_icon_dialog();
                    self.status_notice(app, "icons: select an .svg file");
                    app.request_overlay_repaint();
                    return;
                }
                let role = crate::custom_icons::role_for_path(&path).unwrap_or(dialog.role);
                let import = crate::custom_icons::import(&dialog.pack, role, &path, dialog.tint)
                    .map(|()| dialog.pack.clone());
                if let Some(active) = self.settings.as_mut() {
                    active.icon_dialog = None;
                }
                match import {
                    Ok(name) => {
                        let _ = crate::external_icons::select_installed(&name);
                        if dialog.created_pack && dialog.created_name != dialog.pack {
                            let _ = crate::custom_icons::delete(&dialog.created_name);
                        }
                        self.refresh_icon_packs(app);
                        self.status_notice(app, &format!("Icon imported: {name}"));
                    }
                    Err(error) => {
                        if dialog.created_pack {
                            let _ = crate::custom_icons::delete(&dialog.created_name);
                        }
                        self.refresh_icon_packs(app);
                        self.status_notice(app, &format!("icons: {error}"));
                    }
                }
            }
            PickerPurpose::IconPackPath => {
                if let Some(dialog) = self
                    .settings
                    .as_mut()
                    .and_then(|modal| modal.icon_dialog.as_mut())
                {
                    dialog.path = path.to_string_lossy().into_owned();
                }
                self.spawn_icon_picker(app, PickerPurpose::IconPackLicense);
            }
            PickerPurpose::IconPackLicense => {
                let result = rgui_iconc::install::default_pack_dir()
                    .map_err(|error| error.to_string())
                    .and_then(|root| {
                        rgui_iconc::importer::import_path(
                            std::path::Path::new(&dialog.path),
                            (!dialog.pack.is_empty()).then_some(dialog.pack.as_str()),
                            &path,
                            Some("User-provided"),
                            48,
                            1,
                            &root,
                        )
                        .map_err(|error| error.to_string())
                    })
                    .and_then(|path| {
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .map(str::to_owned)
                            .ok_or_else(|| "invalid installed pack name".to_owned())
                    });
                if let Some(active) = self.settings.as_mut() {
                    active.icon_dialog = None;
                }
                match result {
                    Ok(name) => {
                        let _ = crate::external_icons::select_installed(&name);
                        self.refresh_icon_packs(app);
                        self.status_notice(app, &format!("Icon pack imported: {name}"));
                    }
                    Err(error) => {
                        self.refresh_icon_packs(app);
                        self.status_notice(app, &format!("icons: {error}"));
                    }
                }
            }
        }
        app.request_overlay_repaint();
    }

    fn handle_color_click(
        &mut self,
        app: &mut App,
        rect: Rect,
        x: f64,
        y: f64,
        shift: bool,
    ) {
        use colors as c;
        let hit = |rect: Rect| rect.contains(x,y);
        if hit(c::json_toggle(rect)) {
            let enable = self.settings.as_ref().is_some_and(|modal| !modal.color_json_mode);
            self.toggle_color_json_mode(app, enable);
            return;
        }
        if hit(c::new_theme(rect)) {
            self.new_local_theme(app);
            return;
        }
        if hit(c::reset(rect)) {
            self.palette = self.theme.palette();
            self.persist_editor_colors(app);
            app.set_background(self.palette.list);
            for region in self.layout.regions() { app.request_repaint(region); }
            if let Some(modal) = self.settings.as_mut() {
                modal.color_before = None;
                modal.color_hex_focus = false;
                if modal.color_json_mode {
                    let name = if self.theme.is_local() {
                        self.theme.label().to_owned()
                    } else {
                        format!("{} Copy", self.theme.label())
                    };
                    modal.color_json_text = crate::theme::theme_to_json(&name, self.palette);
                    modal.color_json_cursor = modal.color_json_text.chars().count();
                    modal.color_json_error.clear();
                }
            }
            app.request_overlay_repaint();
            return;
        }
        if self.settings.as_ref().is_some_and(|modal| modal.color_json_mode) {
            let editor = c::json_editor(rect);
            let current = self.settings.as_ref().unwrap();
            let lines = current.color_json_text.split('\n').count();
            let (thumb, max_scroll, visible) =
                c::json_scroll_thumb(editor, lines, current.color_json_scroll);
            let track = c::json_scroll_track(editor);
            let scrollbar_hit = max_scroll > 0
                && hit(editor)
                && x >= (track.x - 4) as f64
                && x <= (editor.x + editor.w as i32) as f64;
            if scrollbar_hit {
                let current_scroll = current.color_json_scroll.min(max_scroll);
                let scroll = if thumb.contains(x, y) {
                    if let Some(modal) = self.settings.as_mut() {
                        modal.color_json_scroll_dragging = true;
                        modal.color_json_focus = true;
                        modal.color_json_menu = None;
                    }
                    current_scroll
                } else if y < thumb.y as f64 {
                    current_scroll.saturating_sub(visible)
                } else {
                    (current_scroll + visible).min(max_scroll)
                };
                if let Some(modal) = self.settings.as_mut() {
                    modal.color_json_scroll = scroll;
                    modal.color_json_menu = None;
                }
            } else if hit(c::json_editor(rect)) {
                let len = current.color_json_text.chars().count();
                let old_cursor = current.color_json_cursor.min(len);
                let old_anchor = current.color_json_anchor;
                let scroll = current.color_json_scroll;
                let cursor = c::json_cursor_at(editor, x, y, &current.color_json_text, scroll);
                let anchor = if shift {
                    Some(old_anchor.unwrap_or(old_cursor))
                } else {
                    Some(cursor)
                };
                if let Some(modal) = self.settings.as_mut() {
                    modal.color_json_focus = true;
                    modal.color_json_cursor = cursor;
                    modal.color_json_anchor = anchor;
                    modal.color_json_dragging = true;
                    modal.color_json_scroll_dragging = false;
                    modal.color_json_menu = None;
                    modal.color_json_error.clear();
                }
            } else if hit(c::json_apply(rect)) {
                self.apply_color_json(app, true);
            } else if hit(c::json_save(rect)) {
                self.apply_color_json(app, true);
            } else if !rect.contains(x, y) {
                return;
            } else if let Some(modal) = self.settings.as_mut() {
                modal.color_json_focus = false;
                modal.color_json_anchor = None;
                modal.color_json_dragging = false;
                modal.color_json_scroll_dragging = false;
                modal.color_json_menu = None;
            }
            app.request_overlay_repaint();
            return;
        }
        for index in 0..22 {
            if hit(c::role(rect,index)) {
                if let Some(modal) = self.settings.as_mut() {
                    modal.color_role = index;
                    modal.color_before = Some(self.palette.get(index).unwrap());
                    modal.color_hex = format!("#{:02x}{:02x}{:02x}",self.palette.get(index).unwrap().r,
                        self.palette.get(index).unwrap().g,self.palette.get(index).unwrap().b);
                    modal.color_hex_focus = false;
                    modal.color_hue = colors::to_hsv(self.palette.get(index).unwrap()).0;
                }
                app.request_overlay_repaint();
                return;
            }
        }
        let selected = self.palette.get(self.settings.as_ref().unwrap().color_role).unwrap();
        let (_,s,v) = c::to_hsv(selected);
        let h = self.settings.as_ref().unwrap().color_hue;
        let color = if hit(c::sv(rect)) {
            let sv = c::sv(rect);
            Some(c::from_hsv(h,((x-sv.x as f64)/sv.w as f64).clamp(0.0,1.0) as f32,
                (1.0-(y-sv.y as f64)/sv.h as f64).clamp(0.0,1.0) as f32))
        } else if hit(c::hue(rect)) {
            let bar = c::hue(rect);
            let h = ((x-bar.x as f64)/bar.w as f64).clamp(0.0,1.0) as f32;
            self.settings.as_mut().unwrap().color_hue = h;
            Some(c::from_hsv(h,s,v))
        } else {
            (0..3).find_map(|channel| {
                let slider = c::slider(rect,channel);
                if hit(slider) {
                    let value = (((x-slider.x as f64)/slider.w as f64).clamp(0.0,1.0)*255.0).round() as u8;
                    let mut components = [selected.r,selected.g,selected.b];
                    components[channel] = value;
                    Some(rgui_core::Color::rgb(components[0],components[1],components[2]))
                } else { None }
            })
        };
        if let Some(color) = color {
            let drag = if hit(c::sv(rect)) { 1 } else if hit(c::hue(rect)) { 2 } else {
                (0..3).find(|channel| hit(c::slider(rect,*channel))).map_or(0,|channel| channel as u8+3)
            };
            self.settings.as_mut().unwrap().color_drag = drag;
            self.settings.as_mut().unwrap().color_hex_focus = false;
            if self.settings.as_ref().unwrap().color_before.is_none() {
                self.settings.as_mut().unwrap().color_before = Some(selected);
            }
            if !hit(c::hue(rect)) && !hit(c::sv(rect)) {
                let (new_h,new_s,_) = c::to_hsv(color);
                if new_s > 0.0 { self.settings.as_mut().unwrap().color_hue = new_h; }
            }
            self.set_editor_color(app,color);
            return;
        }
        if hit(c::hex(rect)) {
            if let Some(modal) = self.settings.as_mut() { modal.color_hex_focus = true; }
            app.request_overlay_repaint();
        } else if hit(c::apply(rect)) {
            let value = self.settings.as_ref().and_then(|modal| crate::theme::colors::parse_hex(&modal.color_hex));
            if let Some(color) = value {
                let (h,s,_) = c::to_hsv(color);
                if s > 0.0 { self.settings.as_mut().unwrap().color_hue = h; }
                self.set_editor_color(app,color);
            }
            self.persist_editor_colors(app);
            if let Some(modal) = self.settings.as_mut() { modal.color_hex_focus = false; modal.color_before = None; }
        } else if hit(c::revert(rect)) {
            if let Some(color) = self.settings.as_mut().and_then(|modal| modal.color_before.take()) {
                let (h,s,_) = c::to_hsv(color);
                if s > 0.0 { self.settings.as_mut().unwrap().color_hue = h; }
                self.set_editor_color(app,color);
            }
            if let Some(modal) = self.settings.as_mut() { modal.color_hex_focus = false; }
        }
    }
}
