use super::*;

impl Files {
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
