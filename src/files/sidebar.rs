use super::*;

impl Files {
    pub(crate) fn text_char(&self, code: u32, shift: bool) -> Option<char> {
        evdev_char(code, shift, self.caps_lock)
    }
    pub(super) fn current_place_index(&self) -> Option<usize> {
        if self.this_pc_view() {
            self.places.iter().position(|place| place.kind == crate::fs::PlaceKind::ThisPc)
        } else {
            let current = self.current.as_ref()?;
            self.places.iter().position(|place| &place.path == current)
        }
    }
    pub(super) fn ensure_sidebar_focus_visible(&mut self, app: &mut App, index: usize) {
        let rows = self.layout.sidebar_visible_rows().max(1);
        let scroll_row = (self.layout.sidebar_scroll / 32).max(0);
        let index = index as i32;
        let next = if index < scroll_row {
            index * 32
        } else if index >= scroll_row + rows {
            (index - rows + 1) * 32
        } else {
            self.layout.sidebar_scroll
        };
        let max = self.layout.sidebar_max_scroll(self.places.len());
        let next = next.clamp(0, max);
        if next != self.layout.sidebar_scroll {
            self.layout.sidebar_scroll = next;
            app.request_repaint(self.layout.sidebar);
        }
    }
    pub(super) fn focus_sidebar(&mut self, app: &mut App) {
        if self.places.is_empty() || self.layout.sidebar.w == 0 {
            return;
        }
        let index = self
            .current_place_index()
            .unwrap_or(0)
            .min(self.places.len() - 1);
        self.sidebar_focus = Some(index);
        self.ensure_sidebar_focus_visible(app, index);
        app.request_repaint(self.layout.sidebar);
    }
    pub(super) fn handle_sidebar_key(
        &mut self,
        app: &mut App,
        code: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> bool {
        let Some(focus) = self.sidebar_focus else {
            return false;
        };
        if self.places.is_empty() {
            self.sidebar_focus = None;
            app.request_repaint(self.layout.sidebar);
            return false;
        }
        let len = self.places.len();
        let focus = focus.min(len - 1);
        let page = self.layout.sidebar_visible_rows().max(1) as usize;
        let up = code == 103 || (self.vim.enabled && !ctrl && !shift && !alt && code == 37);
        let down = code == 108 || (self.vim.enabled && !ctrl && !shift && !alt && code == 36);
        if !ctrl && !alt && !shift {
            match code {
                1 => {
                    self.sidebar_focus = None;
                    app.request_repaint(self.layout.sidebar);
                    return true;
                }
                _ if up => {
                    let next = focus.saturating_sub(1);
                    self.sidebar_focus = Some(next);
                    self.ensure_sidebar_focus_visible(app, next);
                    app.request_repaint(self.layout.sidebar);
                    return true;
                }
                _ if down => {
                    let next = (focus + 1).min(len - 1);
                    self.sidebar_focus = Some(next);
                    self.ensure_sidebar_focus_visible(app, next);
                    app.request_repaint(self.layout.sidebar);
                    return true;
                }
                104 => {
                    let next = focus.saturating_sub(page);
                    self.sidebar_focus = Some(next);
                    self.ensure_sidebar_focus_visible(app, next);
                    app.request_repaint(self.layout.sidebar);
                    return true;
                }
                109 => {
                    let next = (focus + page).min(len - 1);
                    self.sidebar_focus = Some(next);
                    self.ensure_sidebar_focus_visible(app, next);
                    app.request_repaint(self.layout.sidebar);
                    return true;
                }
                102 => {
                    self.sidebar_focus = Some(0);
                    self.ensure_sidebar_focus_visible(app, 0);
                    app.request_repaint(self.layout.sidebar);
                    return true;
                }
                107 => {
                    let next = len - 1;
                    self.sidebar_focus = Some(next);
                    self.ensure_sidebar_focus_visible(app, next);
                    app.request_repaint(self.layout.sidebar);
                    return true;
                }
                105 | 106 => {
                    let kind = self.places[focus].kind;
                    let expanded = match kind {
                        crate::fs::PlaceKind::Home if !self.home_children.is_empty() => {
                            Some(self.home_expanded)
                        }
                        crate::fs::PlaceKind::ThisPc if !self.partitions.is_empty() => {
                            Some(self.disks_expanded)
                        }
                        _ => None,
                    };
                    if let Some(expanded) = expanded {
                        if (code == 105 && expanded) || (code == 106 && !expanded) {
                            match kind {
                                crate::fs::PlaceKind::Home => self.toggle_home(app),
                                crate::fs::PlaceKind::ThisPc => self.toggle_disks(app),
                                _ => {}
                            }
                            let next = focus.min(self.places.len().saturating_sub(1));
                            self.sidebar_focus = Some(next);
                            self.ensure_sidebar_focus_visible(app, next);
                            app.request_repaint(self.layout.sidebar);
                        }
                    }
                    return true;
                }
                28 | 96 | 57 => {
                    let place = self.places[focus].clone();
                    self.sidebar_focus = None;
                    app.request_repaint(self.layout.sidebar);
                    let path = if place.kind == crate::fs::PlaceKind::ThisPc {
                        this_pc_path()
                    } else {
                        place.path
                    };
                    self.navigate(app, path, Action::Normal);
                    return true;
                }
                _ => {}
            }
        }
        // Any other key returns focus to the file list and keeps its shortcut.
        self.sidebar_focus = None;
        app.request_repaint(self.layout.sidebar);
        false
    }
    pub(super) fn scroll_sidebar_by(&mut self, app: &mut App, delta: i32) {
        if delta == 0 {
            return;
        }
        let max = self.layout.sidebar_max_scroll(self.places.len());
        let next = (self.layout.sidebar_scroll + delta).clamp(0, max);
        if next != self.layout.sidebar_scroll {
            self.layout.sidebar_scroll = next;
            app.request_repaint(self.layout.sidebar);
        }
    }
    pub(super) fn toggle_home(&mut self, app: &mut App) {
        if self.home_expanded {
            self.places.retain(|place| !place.kind.is_home_child());
        } else if let Some(index) = self.places.iter().position(|place| place.kind == crate::fs::PlaceKind::Home) {
            self.places.splice(index + 1..index + 1, self.home_children.iter().cloned());
        }
        self.home_expanded = !self.home_expanded;
        self.finish_sidebar_toggle(app);
    }
    pub(super) fn toggle_disks(&mut self, app: &mut App) {
        if self.disks_expanded {
            self.places.retain(|place| place.kind != crate::fs::PlaceKind::Partition);
        } else {
            self.places.extend(self.partitions.iter().cloned());
        }
        self.disks_expanded = !self.disks_expanded;
        self.finish_sidebar_toggle(app);
    }
    pub(super) fn finish_sidebar_toggle(&mut self, app: &mut App) {
        self.layout.sidebar_scroll = self.layout.sidebar_scroll
            .clamp(0, self.layout.sidebar_max_scroll(self.places.len()));
        app.request_repaint(self.layout.sidebar);
    }
}
