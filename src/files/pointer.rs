use super::*;

impl Files {
    pub(crate) fn handle_right_click(&mut self, app: &mut App, x: f64, y: f64) {
        if self.preview.is_some() {
            self.close_quick_preview(app);
            return;
        }
        if self.settings.as_ref().is_some_and(|modal| {
            modal.section == crate::settings::SettingsSection::Appearance
                && modal.theme_tab == crate::settings::ThemeTab::Colors
                && modal.color_json_mode
        }) {
            self.handle_settings_right_click(app, x, y);
            return;
        }
        if self.dialog.is_some() || self.settings.is_some() || self.search.universal {
            return;
        }
        let header_columns = self.active_view_mode() == ViewMode::List
            && self.layout.header.contains(x, y);
        if self.picker.is_some() && !header_columns {
            return;
        }
        if self.inline_edit.is_some() {
            self.inline_edit = None;
            self.set_error(None);
            app.set_text_cursor(false);
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
            return;
        }
        self.menu = None;
        self.open_context_menu(app, x, y);
    }
    pub(crate) fn handle_pointer_move(&mut self, app: &mut App, x: f64, y: f64, ctrl: bool) {
        if self.settings.as_ref().is_some_and(|modal| modal.color_json_scroll_dragging) {
            self.handle_settings_json_scroll_drag(app, x, y);
            return;
        }
        if self.settings.as_ref().is_some_and(|modal| modal.color_json_dragging) {
            self.handle_settings_json_drag(app, x, y);
            return;
        }
        if self.settings.as_ref().is_some_and(|modal| modal.color_drag != 0) {
            self.handle_settings_color_drag(app,x,y);
            return;
        }
        if self.scrollbar_drag.is_some() {
            self.update_scrollbar_drag(app, y);
            return;
        }
        let selecting = self
            .inline_edit
            .as_ref()
            .is_some_and(|edit| edit.selecting);
        let over_text = selecting
            || (self.inline_edit.is_some()
                && self
                    .inline_edit_rect()
                    .is_some_and(|rect| rect.contains(x, y)));
        app.set_text_cursor(over_text);
        if selecting {
            self.update_inline_selection(app, x);
            return;
        }
        if self.marquee.is_some() {
            self.update_marquee(app, x, y);
            return;
        }
        if self.drag.is_some() {
            let layout = self.layout;
            let outside = x < 0.0
                || y < 0.0
                || x >= f64::from(layout.width)
                || y >= f64::from(layout.height);
            let target = if outside {
                None
            } else {
                self.drop_target_now(x, y)
            };
            let mut changed = false;
            let mut active = false;
            if let Some(drag) = self.drag.as_mut() {
                let old_target = drag.target;
                let old_copy = drag.copy;
                let was_active = drag.active;
                drag.copy = ctrl;
                if !drag.active {
                    let dx = x - drag.start.0;
                    let dy = y - drag.start.1;
                    if dx * dx + dy * dy >= 36.0 {
                        drag.active = true;
                    }
                }
                if drag.active {
                    drag.target = target;
                }
                changed =
                    drag.active != was_active || drag.target != old_target || drag.copy != old_copy;
                if !drag.active {
                    drag.target = None;
                }
                active = drag.active;
            }
            if active && outside {
                if self.trace {
                    eprintln!("rfiles dnd export outside x={x:.1} y={y:.1}");
                }
                if let Some(drag) = self.drag.take() {
                    self.begin_external_drag(app, drag);
                }
                return;
            }
            if active {
                self.update_ghost(app, x, y);
            }
            if changed {
                self.request_drag_repaint(app);
            }
            return;
        }
        if self.search.open && self.search.universal {
            self.handle_universal_hover(app, x, y);
            return;
        }
        let mut open_submenu = None;
        let mut close_submenu = false;
        {
            let Some(menu) = self.menu.as_mut() else {
                return;
            };
            let layout = self.layout;
            let (main, sub) = menu_rects(menu, &layout);
            let new_main = menu_hit(&menu.items, main, x, y);
            let new_sub = if let Some(sub) = sub {
                menu_hit(&menu.submenu, sub, x, y)
            } else {
                None
            };
            let previous_main = menu.hover;
            if menu.hover != new_main || menu.submenu_hover != new_sub {
                menu.hover = new_main;
                menu.submenu_hover = new_sub;
                app.request_overlay_repaint();
            }
            if let Some(index) = new_main {
                if let Some(entry) = menu.items.get(index) {
                    if entry.enabled && entry.submenu {
                        if !menu.submenu_open || previous_main != Some(index) {
                            open_submenu = Some(index);
                        }
                    } else if menu.submenu_open {
                        close_submenu = true;
                    }
                }
            }
        }
        if let Some(index) = open_submenu {
            self.prepare_menu_submenu(index);
            if let Some(menu) = self.menu.as_mut() {
                menu.submenu_open = true;
                menu.submenu_hover = None;
            }
            app.request_overlay_repaint();
        } else if close_submenu {
            if let Some(menu) = self.menu.as_mut() {
                menu.submenu_open = false;
                menu.submenu_hover = None;
            }
            app.request_overlay_repaint();
        }
    }
}
