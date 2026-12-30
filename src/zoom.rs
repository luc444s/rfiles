//! Ctrl + wheel icon zoom: resizes grid cells and transitions to list mode
//! when icons would become smaller than the minimum grid size.
use crate::state::Files;
use crate::view::{self, ViewMode, MAX_ZOOM};
use crate::gui::App;

impl Files {
    pub(crate) fn zoom_icons(&mut self, app: &mut App, dy: f64) {
        if dy == 0.0
            || self.settings.is_some()
            || self.dialog.is_some()
            || self.menu.is_some()
        {
            return;
        }
        let before = self.grid_zoom;
        let zoom_out = dy > 0.0;
        if self.this_pc_view() {
            if zoom_out {
                if self.grid_zoom == 0 {
                    return;
                }
                self.grid_zoom -= 1;
            } else {
                if self.grid_zoom >= MAX_ZOOM {
                    return;
                }
                self.grid_zoom += 1;
            }
            if let Err(error) = view::save_zoom_preference(self.grid_zoom) {
                self.set_error(Some(format!("Could not save icon size: {error}")));
                self.set_notice(None);
            }
            self.last_click = None;
            if let Some(index) = self.cursor {
                self.ensure_visible(app, index);
            } else {
                self.clamp_scroll();
            }
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
            return;
        }
        match (self.view_mode, zoom_out) {
            (ViewMode::Grid, true) => {
                if self.grid_zoom == 0 {
                    if let Err(error) = view::save_zoom_preference(self.grid_zoom) {
                        self.set_error(Some(format!("Could not save icon size: {error}")));
                        self.set_notice(None);
                    }
                    self.apply_view_mode(app, ViewMode::List);
                    return;
                }
                self.grid_zoom -= 1;
            }
            (ViewMode::Grid, false) => {
                if self.grid_zoom >= MAX_ZOOM {
                    return;
                }
                self.grid_zoom += 1;
            }
            (ViewMode::List, false) => {
                self.grid_zoom = 0;
                if let Err(error) = view::save_zoom_preference(self.grid_zoom) {
                    self.set_error(Some(format!("Could not save icon size: {error}")));
                    self.set_notice(None);
                }
                self.apply_view_mode(app, ViewMode::Grid);
                return;
            }
            (ViewMode::List, true) => return,
            (ViewMode::ThisPc, _) => return,
        }
        if self.grid_zoom != before {
            if let Err(error) = view::save_zoom_preference(self.grid_zoom) {
                self.set_error(Some(format!("Could not save icon size: {error}")));
                self.set_notice(None);
            }
            self.last_click = None;
            if let Some(index) = self.cursor {
                self.ensure_visible(app, index);
            } else {
                self.clamp_scroll();
            }
            self.invalidate_thumbnails(false);
            self.sync_thumbnails(app);
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
        }
    }
}
