use super::*;

impl Files {
    pub(crate) fn handle_scroll(&mut self, app: &mut App, x: f64, y: f64, dy: f64, ctrl: bool) {
        if self.preview.is_some() {
            self.scroll_preview(app, dy);
            return;
        }
        if self.settings.is_some() {
            self.handle_settings_scroll(app, x, y, dy);
            return;
        }
        if ctrl {
            self.zoom_icons(app, dy);
            return;
        }
        if let Some(dialog) = self.dialog.as_ref() {
            if let DialogKind::AppChooser { apps, scroll, .. } = &dialog.kind {
                let max = app_chooser_max_scroll(&self.layout, dialog, apps.len());
                let delta = (dy * APP_CHOOSER_ROW_H as f64).round() as i32;
                let next = (*scroll + delta).clamp(0, max);
                if let Some(Dialog {
                    kind: DialogKind::AppChooser { scroll, .. },
                    ..
                }) = self.dialog.as_mut()
                {
                    *scroll = next;
                }
                app.request_overlay_repaint();
            }
            return;
        }
        if self.menu.is_some() {
            return;
        }
        if self.search.open && self.search.universal {
            self.handle_universal_scroll(app, dy);
            return;
        }
        if self.layout.sidebar.contains(x, y) && !self.layout.settings_rect().contains(x, y) {
            let delta = (dy.signum() * 32.0) as i32;
            self.scroll_sidebar_by(app, delta);
            return;
        }
        if view::viewport(&self.layout, self.active_view_mode()).contains(x, y) {
            let delta = (dy * self.scroll_speed as f64).round() as i32;
            self.scroll_by(delta, app);
        }
    }
    pub(crate) fn handle_resize(&mut self, app: &mut App, width: u32, height: u32) {
        self.scrollbar_visible_until = None;
        self.arm_key_wake(app);
        self.touch = None;
        if self.search.universal {
            self.close_universal_search(app);
        }
        self.close_popups(app);
        self.drag = None;
        self.clear_ghost(app);
        self.external_drag = None;
        let sidebar_scroll = self.layout.sidebar_scroll;
        let this_pc_folders = self.layout.this_pc_folders;
        let columns = self.layout.columns;
        self.layout = Layout::with_picker(
            width,
            height,
            app.content_top(),
            self.picker.is_some(),
        );
        self.layout.sidebar_scroll = sidebar_scroll
            .clamp(0, self.layout.sidebar_max_scroll(self.places.len()));
        self.layout.this_pc_folders = this_pc_folders;
        self.layout.columns = columns;
        self.layout.set_search_open(self.search.open);
        self.last_click = None;
        self.update_move_zone(app);
        if !app.set_paint_regions(&self.layout.regions()) {
            app.request_layout();
        }
        self.clamp_scroll();
        self.invalidate_thumbnails(false);
        self.sync_thumbnails(app);
        if self.trace {
            eprintln!(
                "rfiles resize list_w={} list_h={}",
                self.layout.list.w, self.layout.list.h
            );
        }
        app.request_layout();
    }
}
