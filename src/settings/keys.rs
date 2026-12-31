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
            if modal.theme_tab == ThemeTab::Colors
                && modal.color_json_mode
                && modal.color_json_focus
            {
                let (mut text, mut cursor, mut anchor, mut focus) = {
                    let current = self.settings.as_ref().unwrap();
                    (
                        current.color_json_text.clone(),
                        current.color_json_cursor.min(current.color_json_text.chars().count()),
                        current.color_json_anchor,
                        current.color_json_focus,
                    )
                };
                let mut content_changed = false;
                let mut handled = true;
                let selection = colors::json_selection_range(&text, anchor, cursor);
                let insert = |text: &mut String, cursor: &mut usize, anchor: &mut Option<usize>, value: &str, changed: &mut bool| {
                    let (start, end) = colors::json_selection_range(text, *anchor, *cursor)
                        .unwrap_or((*cursor, *cursor));
                    let len = text.chars().count();
                    let start = start.min(len);
                    let end = end.min(len);
                    colors::json_replace_range(text, start, end, value, cursor);
                    *anchor = None;
                    *changed = true;
                };
                match code {
                    1 => {
                        focus = false;
                        anchor = None;
                    }
                    31 if ctrl => {
                        self.apply_color_json(app, true);
                        return;
                    }
                    22 if ctrl => {
                        text.clear();
                        cursor = 0;
                        anchor = None;
                        content_changed = true;
                    }
                    30 if ctrl => {
                        anchor = Some(0);
                        cursor = text.chars().count();
                    }
                    46 if ctrl => {
                        if let Some((start, end)) = colors::json_selection_range(&text, anchor, cursor) {
                            let selected: String = text.chars().skip(start).take(end - start).collect();
                            app.set_clipboard_text(&selected);
                        }
                    }
                    45 if ctrl => {
                        if let Some((start, end)) = colors::json_selection_range(&text, anchor, cursor) {
                            let selected: String = text.chars().skip(start).take(end - start).collect();
                            app.set_clipboard_text(&selected);
                            colors::json_replace_range(&mut text, start, end, "", &mut cursor);
                            anchor = None;
                            content_changed = true;
                        }
                    }
                    47 if ctrl => {
                        if let Some(clip) = app.clipboard_text() {
                            let paste: String = clip
                                .replace("\r\n", "\n")
                                .replace('\r', "")
                                .chars()
                                .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
                                .collect();
                            let room = (16 * 1024usize).saturating_sub(text.len());
                            let paste: String = paste.chars().take(room).collect();
                            if !paste.is_empty() || colors::json_selection_range(&text, anchor, cursor).is_some() {
                                insert(&mut text, &mut cursor, &mut anchor, &paste, &mut content_changed);
                            }
                        }
                    }
                    28 | 96 => insert(&mut text, &mut cursor, &mut anchor, "\n", &mut content_changed),
                    15 => insert(&mut text, &mut cursor, &mut anchor, "  ", &mut content_changed),
                    14 => {
                        let (start, end) = if let Some(range) =
                            colors::json_selection_range(&text, anchor, cursor)
                        {
                            range
                        } else if cursor > 0 {
                            (cursor - 1, cursor)
                        } else {
                            (cursor, cursor)
                        };
                        if start < end {
                            colors::json_replace_range(&mut text, start, end, "", &mut cursor);
                            anchor = None;
                            content_changed = true;
                        }
                    }
                    111 if !ctrl => {
                        let (start, end) = if let Some(range) =
                            colors::json_selection_range(&text, anchor, cursor)
                        {
                            range
                        } else if cursor < text.chars().count() {
                            (cursor, cursor + 1)
                        } else {
                            (cursor, cursor)
                        };
                        if start < end {
                            colors::json_replace_range(&mut text, start, end, "", &mut cursor);
                            anchor = None;
                            content_changed = true;
                        }
                    }
                    105 | 106 | 103 | 108 | 102 | 107 if !ctrl && !alt => {
                        let old = cursor;
                        match code {
                            105 => cursor = cursor.saturating_sub(1),
                            106 => cursor = (cursor + 1).min(text.chars().count()),
                            103 => cursor = move_json_line(&text, cursor, -1),
                            108 => cursor = move_json_line(&text, cursor, 1),
                            102 => cursor = json_line_bounds(&text, cursor).0,
                            107 => cursor = json_line_bounds(&text, cursor).1,
                            _ => {}
                        }
                        if shift {
                            anchor = Some(anchor.unwrap_or(old));
                        } else {
                            anchor = None;
                        }
                    }
                    _ if !ctrl && !alt => {
                        if let Some(ch) = self.text_char(code, shift) {
                            if !ch.is_control() && (text.len() < 16 * 1024 || selection.is_some()) {
                                insert(&mut text, &mut cursor, &mut anchor, &ch.to_string(), &mut content_changed);
                            }
                        }
                    }
                    _ => handled = false,
                }
                if handled {
                    if content_changed {
                        let rect = modal_rect(&self.layout);
                        let editor_h = colors::json_editor(rect).h as i32;
                        let visible = ((editor_h - 16) / 18).max(1) as usize;
                        let line = text
                            .chars()
                            .take(cursor)
                            .filter(|ch| *ch == '\n')
                            .count();
                        if let Some(current) = self.settings.as_mut() {
                            current.color_json_text = text;
                            current.color_json_cursor = cursor;
                            current.color_json_anchor = anchor;
                            current.color_json_focus = focus;
                            current.color_json_error.clear();
                            current.color_json_dragging = false;
                            current.color_json_menu = None;
                            if line < current.color_json_scroll {
                                current.color_json_scroll = line;
                            } else if line >= current.color_json_scroll + visible {
                                current.color_json_scroll = line + 1 - visible;
                            }
                        }
                    } else if let Some(current) = self.settings.as_mut() {
                        let rect = modal_rect(&self.layout);
                        let editor_h = colors::json_editor(rect).h as i32;
                        let visible = ((editor_h - 16) / 18).max(1) as usize;
                        let line = text
                            .chars()
                            .take(cursor)
                            .filter(|ch| *ch == '\n')
                            .count();
                        current.color_json_cursor = cursor;
                        current.color_json_anchor = anchor;
                        current.color_json_focus = focus;
                        current.color_json_dragging = false;
                        current.color_json_menu = None;
                        if line < current.color_json_scroll {
                            current.color_json_scroll = line;
                        } else if line >= current.color_json_scroll + visible {
                            current.color_json_scroll = line + 1 - visible;
                        }
                    }
                    app.request_overlay_repaint();
                    return;
                }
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
        if modal.theme_dropdown_open {
            match code {
                1 | 28 | 96 => {
                    if let Some(current) = self.settings.as_mut() {
                        current.theme_dropdown_open = false;
                    }
                    self.sync_overlay(app);
                    app.request_overlay_repaint();
                }
                103 | 108 => {
                    let total = Theme::count();
                    let max_offset = total.saturating_sub(ICON_POPUP_ROWS);
                    let next = if code == 103 {
                        modal.theme_list_offset.saturating_sub(1)
                    } else {
                        (modal.theme_list_offset + 1).min(max_offset)
                    };
                    if let Some(current) = self.settings.as_mut() {
                        current.theme_list_offset = next;
                    }
                    app.request_overlay_repaint();
                }
                _ => {}
            }
            return;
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
        if modal.section == SettingsSection::Appearance
            && modal.theme_tab == ThemeTab::Icons
            && modal.icon_editor
        {
            if code == 1 {
                self.settings.as_mut().unwrap().icon_editor = false;
                app.request_overlay_repaint();
                return;
            }
            if code == 28 || code == 96 {
                return;
            }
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
                    let current = self.settings.as_mut().unwrap();
                    current.icon_editor = false;
                    current.theme_tab =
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
        if modal.section == SettingsSection::Appearance
            && modal.theme_tab == ThemeTab::Colors
            && modal.color_json_mode
        {
            let editor = colors::json_editor(rect);
            if editor.contains(x, y + modal.scroll() as f64) {
                let lines = modal.color_json_text.split('\n').count();
                let visible = (((editor.h as i32 - 16) / 18).max(1)) as usize;
                let max_scroll = lines.saturating_sub(visible);
                let step = if dy > 0.0 { 1 } else if dy < 0.0 { -1 } else { 0 };
                let next = (modal.color_json_scroll as i32 + step).clamp(0, max_scroll as i32) as usize;
                if next != modal.color_json_scroll {
                    if let Some(current) = self.settings.as_mut() {
                        current.color_json_scroll = next;
                    }
                    app.request_overlay_repaint();
                }
                return true;
            }
        }
        if modal.theme_dropdown_open {
            let total = Theme::count();
            let popup = theme_popup_rect(&self.layout, rect, modal.scroll(), total);
            if popup.contains(x, y) {
                let max_offset = total.saturating_sub(ICON_POPUP_ROWS);
                let next = if dy > 0.0 {
                    (modal.theme_list_offset + 1).min(max_offset)
                } else if dy < 0.0 {
                    modal.theme_list_offset.saturating_sub(1)
                } else {
                    modal.theme_list_offset
                };
                if next != modal.theme_list_offset {
                    if let Some(current) = self.settings.as_mut() {
                        current.theme_list_offset = next;
                    }
                    app.request_overlay_repaint();
                }
                return true;
            }
        }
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

fn json_line_bounds(text: &str, cursor: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let start = chars[..cursor]
        .iter()
        .rposition(|ch| *ch == '\n')
        .map_or(0, |index| index + 1);
    let end = chars[cursor..]
        .iter()
        .position(|ch| *ch == '\n')
        .map_or(chars.len(), |offset| cursor + offset);
    (start, end)
}

fn move_json_line(text: &str, cursor: usize, delta: i32) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let (start, _) = json_line_bounds(text, cursor);
    let column = cursor - start;
    if delta < 0 {
        if start == 0 {
            return 0;
        }
        let previous_end = start - 1;
        let previous_start = chars[..previous_end]
            .iter()
            .rposition(|ch| *ch == '\n')
            .map_or(0, |index| index + 1);
        (previous_start + column).min(previous_end)
    } else {
        let (_, end) = json_line_bounds(text, cursor);
        if end >= chars.len() {
            return chars.len();
        }
        let next_start = end + 1;
        let next_end = chars[next_start..]
            .iter()
            .position(|ch| *ch == '\n')
            .map_or(chars.len(), |offset| next_start + offset);
        (next_start + column).min(next_end)
    }
}
