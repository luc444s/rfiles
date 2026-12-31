use super::*;
use crate::state::PickerPurpose;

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
        if modal.section == SettingsSection::Appearance {
            if modal.icon_color.is_some() {
                if code == 1 {
                    self.settings.as_mut().unwrap().icon_color = None;
                } else if code == 30 && ctrl {
                    let dialog = self.settings.as_mut().unwrap().icon_color.as_mut().unwrap();
                    if dialog.mode == 3 { dialog.target.clear(); } else { dialog.hex.clear(); }
                } else if code == 14 {
                    let dialog = self.settings.as_mut().unwrap().icon_color.as_mut().unwrap();
                    if dialog.mode == 3 { dialog.target.pop(); } else { dialog.hex.pop(); }
                } else if !ctrl && !alt {
                    if let Some(ch) = self.text_char(code,shift) {
                        let dialog = self.settings.as_mut().unwrap().icon_color.as_mut().unwrap();
                        let target = if dialog.mode == 3 { &mut dialog.target } else { &mut dialog.hex };
                        if target.len() < if dialog.mode == 3 { 32 } else { 7 }
                            && (ch == '#' || ch.is_ascii_alphanumeric() || ch == '_') {
                            target.push(ch);
                        }
                    }
                }
                app.request_overlay_repaint();
                return;
            }
            if modal.theme_tab == ThemeTab::Colors && modal.color_hex_focus {
                if code == 1 {
                    self.settings.as_mut().unwrap().color_hex_focus = false;
                } else if code == 30 && ctrl {
                    self.settings.as_mut().unwrap().color_hex.clear();
                } else if code == 14 {
                    self.settings.as_mut().unwrap().color_hex.pop();
                } else if code == 28 || code == 96 {
                    if let Some(color) = crate::theme::colors::parse_hex(&modal.color_hex) {
                        let (h,s,_) = colors::to_hsv(color);
                        if s > 0.0 { self.settings.as_mut().unwrap().color_hue = h; }
                        self.set_editor_color(app,color);
                        self.persist_editor_colors(app);
                    }
                    self.settings.as_mut().unwrap().color_hex_focus = false;
                } else if !ctrl && !alt {
                    if let Some(ch) = self.text_char(code,shift) {
                        if ch == '#' || ch.is_ascii_hexdigit() {
                            let field = &mut self.settings.as_mut().unwrap().color_hex;
                            if field.len() < 7 { field.push(ch); }
                            if let Some(color) = crate::theme::colors::parse_hex(field) {
                                let (h,s,_) = colors::to_hsv(color);
                                if s > 0.0 { self.settings.as_mut().unwrap().color_hue = h; }
                                self.set_editor_color(app,color);
                            }
                        }
                    }
                }
                app.request_overlay_repaint();
                return;
            }
        }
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
            if modal.section == SettingsSection::Appearance && modal.theme_tab == ThemeTab::Icons
                && (code == 28 || code == 96) {
                self.open_icon_dialog(modal.icon_role);
                self.spawn_icon_picker(app, PickerPurpose::IconSvg);
                app.request_overlay_repaint();
                return;
            }
            self.close_settings(app);
            return;
        }
        if modal.section == SettingsSection::Appearance {
            if code == 15 {
                if modal.theme_tab == ThemeTab::Colors && !ctrl {
                    self.settings.as_mut().unwrap().color_keyboard_control =
                        (modal.color_keyboard_control+1)%7;
                } else {
                    self.settings.as_mut().unwrap().theme_tab =
                        ThemeTab::ALL[(modal.theme_tab.index()+1)%3];
                }
                app.request_overlay_repaint();
                return;
            }
            if modal.theme_tab == ThemeTab::Colors
                && (3..=5).contains(&modal.color_keyboard_control)
                && (code == 105 || code == 106) {
                let channel = modal.color_keyboard_control-3;
                let original = self.palette.get(modal.color_role).unwrap();
                let mut values = [original.r,original.g,original.b];
                values[channel] = if code == 105 { values[channel].saturating_sub(1) }
                    else { values[channel].saturating_add(1) };
                if self.settings.as_ref().unwrap().color_before.is_none() {
                    self.settings.as_mut().unwrap().color_before = Some(original);
                }
                self.set_editor_color(app,rgui_core::Color::rgb(values[0],values[1],values[2]));
                return;
            }
            if let Some(delta) = match code {
                103 => Some(-5), 108 => Some(5), 105 => Some(-1), 106 => Some(1), _ => None,
            } {
                match modal.theme_tab {
                    ThemeTab::Colors => {
                        self.settings.as_mut().unwrap().color_role =
                            (modal.color_role as i32+delta).clamp(0,21) as usize;
                    }
                    ThemeTab::Icons => {
                        self.settings.as_mut().unwrap().icon_role =
                            (modal.icon_role as i32+delta).clamp(0,23) as usize;
                    }
                    ThemeTab::Themes => {}
                }
                if modal.theme_tab != ThemeTab::Themes {
                    let current = self.settings.as_ref().unwrap();
                    let target = match current.theme_tab {
                        ThemeTab::Colors => colors::role(modal_rect(&self.layout),current.color_role),
                        ThemeTab::Icons => icons::tile(modal_rect(&self.layout),current.icon_role),
                        ThemeTab::Themes => unreachable!(),
                    };
                    let viewport = content_clip_rect(modal_rect(&self.layout));
                    let top = viewport.y+40;
                    let bottom = viewport.y+viewport.h as i32-8;
                    let next = if target.y-current.scroll() < top {
                        target.y-top
                    } else if target.y+target.h as i32-current.scroll() > bottom {
                        target.y+target.h as i32-bottom
                    } else {current.scroll()};
                    let next = next.clamp(0,tab_max_scroll(modal_rect(&self.layout),current.theme_tab));
                    *self.settings.as_mut().unwrap().scroll_mut() = next;
                    app.request_overlay_repaint();
                    return;
                }
            }
        }
        let rect = modal_rect(&self.layout);
        let max_page = if modal.section == SettingsSection::Appearance {
            tab_max_scroll(rect, modal.theme_tab)
        } else { max_scroll(rect, modal.section) };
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
        let appearance_scroll = modal.theme_tab_scroll[ThemeTab::Themes.index()];
        if modal.icon_dropdown_open {
            let total = icon_option_count(&modal);
            let popup = icon_popup_rect_tab(&self.layout, rect, modal.scroll(), total, modal.theme_tab);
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
        if modal.section == SettingsSection::Appearance && modal.theme_tab == ThemeTab::Themes {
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
        let max_page = if modal.section == SettingsSection::Appearance {
            tab_max_scroll(rect, modal.theme_tab)
        } else {
            max_scroll(rect, modal.section)
        };
        let next = (modal.scroll() + delta).clamp(0, max_page);
        if next != modal.scroll() {
            if let Some(current) = self.settings.as_mut() {
                *current.scroll_mut() = next;
            }
            app.request_overlay_repaint();
        }
    }
}
