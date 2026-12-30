use super::*;

impl Files {
    pub(super) fn prepare_menu_submenu(&mut self, index: usize) {
        let (id, path) = {
            let Some(menu) = self.menu.as_ref() else {
                return;
            };
            let Some(entry) = menu.items.get(index) else {
                return;
            };
            (
                entry.id,
                menu.paths
                    .first()
                    .cloned()
                    .unwrap_or_else(|| menu.dir.clone()),
            )
        };
        let replacement = match id {
            MenuItemId::OpenViewMenu => Some(menu_entries_columns(self.layout.columns)),
            MenuItemId::OpenSortMenu => Some(menu_entries_sort(self.sort)),
            MenuItemId::OpenDefault => Some(self.open_with_submenu(&path, None)),
            _ => None,
        };
        if let Some(items) = replacement {
            if let Some(menu) = self.menu.as_mut() {
                menu.submenu = items;
            }
        }
    }
    pub(super) fn handle_menu_click(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(menu) = self.menu.as_ref() else {
            return;
        };
        let (main, sub) = menu_rects(menu, &self.layout);
        let mut activate: Option<MenuItemId> = None;
        if let Some(sub) = sub {
            if let Some(index) = menu_hit(&menu.submenu, sub, x, y) {
                let entry = &menu.submenu[index];
                if entry.enabled {
                    activate = Some(entry.id);
                }
            }
        }
        if activate.is_none() {
            if let Some(index) = menu_hit(&menu.items, main, x, y) {
                let entry = &menu.items[index];
                if entry.submenu {
                    self.prepare_menu_submenu(index);
                    if let Some(menu) = self.menu.as_mut() {
                        menu.submenu_open = true;
                        menu.hover = Some(index);
                        menu.submenu_hover = None;
                    }
                    self.sync_overlay(app);
                    return;
                }
                if entry.enabled {
                    activate = Some(entry.id);
                }
            }
        }
        if let Some(id) = activate {
            self.activate_menu(app, id);
            if self.menu.is_none() && self.dialog.is_none() {
                self.overlay_rect = None;
                app.set_overlay(None);
            }
        } else if !main.contains(x, y) && sub.is_none_or(|r| !r.contains(x, y)) {
            self.menu = None;
            self.overlay_rect = None;
            app.set_overlay(None);
        } else if self.menu.as_ref().is_some_and(|m| !m.submenu_open) {
            // Clicking a disabled item keeps the menu open without action.
            self.sync_overlay(app);
        }
    }
    pub(super) fn handle_menu_key(&mut self, app: &mut App, code: u32) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let in_sub = menu.submenu_open;
        let items = if in_sub { &menu.submenu } else { &menu.items };
        let hover = if in_sub {
            menu.submenu_hover
        } else {
            menu.hover
        };
        match code {
            1 => {
                if in_sub {
                    menu.submenu_open = false;
                    menu.submenu_hover = None;
                } else {
                    self.menu = None;
                    self.overlay_rect = None;
                    app.set_overlay(None);
                    return;
                }
            }
            103 => {
                let current = hover.unwrap_or(0) as i32;
                let len = items.len() as i32;
                for step in 1..=len {
                    let idx = (current - step).rem_euclid(len) as usize;
                    if items[idx].enabled {
                        if in_sub {
                            menu.submenu_hover = Some(idx);
                        } else {
                            menu.hover = Some(idx);
                        }
                        break;
                    }
                }
            }
            108 => {
                let current = hover.map_or(-1, |v| v as i32);
                let len = items.len() as i32;
                for step in 1..=len {
                    let idx = (current + step).rem_euclid(len) as usize;
                    if items[idx].enabled {
                        if in_sub {
                            menu.submenu_hover = Some(idx);
                        } else {
                            menu.hover = Some(idx);
                        }
                        break;
                    }
                }
            }
            102 | 107 => {
                let range: Vec<usize> = if code == 102 {
                    (0..items.len()).collect()
                } else {
                    (0..items.len()).rev().collect()
                };
                for idx in range {
                    if items[idx].enabled {
                        if in_sub {
                            menu.submenu_hover = Some(idx);
                        } else {
                            menu.hover = Some(idx);
                        }
                        break;
                    }
                }
            }
            105 | 28 | 96 => {
                let entry = if in_sub {
                    menu.submenu_hover
                } else {
                    menu.hover
                }
                .map(|i| &items[i]);
                match entry {
                    Some(entry) if entry.submenu && !in_sub => {
                        let index = hover.unwrap_or(0);
                        menu.submenu_open = true;
                        menu.submenu_hover = Some(0);
                        self.prepare_menu_submenu(index);
                    }
                    Some(entry) if entry.enabled => {
                        let id = entry.id;
                        self.activate_menu(app, id);
                        if self.menu.is_none() && self.dialog.is_none() {
                            self.overlay_rect = None;
                            app.set_overlay(None);
                        }
                        return;
                    }
                    _ => {}
                }
            }
            106 if !in_sub => {
                let is_sub = hover
                    .and_then(|i| menu.items.get(i))
                    .is_some_and(|e| e.submenu);
                if is_sub {
                    let index = hover.unwrap_or(0);
                    menu.submenu_open = true;
                    menu.submenu_hover = Some(0);
                    self.prepare_menu_submenu(index);
                }
            }
            _ => {}
        }
        self.sync_overlay(app);
    }
}
