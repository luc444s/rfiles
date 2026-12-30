use super::*;

impl Files {
    pub(crate) fn sync_overlay(&mut self, app: &mut App) {
        let rect = if self.settings.is_some() {
            crate::settings::overlay_rect(&self.layout, self.settings.as_ref())
        } else if self.search.open && self.search.universal {
            Some(crate::search::universal_rect(&self.layout))
        } else if let Some(menu) = &self.menu {
            let (main, sub) = menu_rects(menu, &self.layout);
            Some(sub.map_or(main, |sub| main.union(sub)))
        } else if let Some(dialog) = &self.dialog {
            Some(dialog_rect(&self.layout, dialog))
        } else if self.preview.is_some() {
            Some(crate::preview::preview_rect(&self.layout))
        } else {
            None
        };
        self.overlay_rect = rect;
        if rect.is_some() {
            if !app.set_overlay(rect) {
                self.menu = None;
                self.dialog = None;
                self.settings = None;
                if self.preview.take().is_some() {
                    self.preview_engine.cancel();
                }
                self.overlay_rect = None;
                app.set_overlay(None);
                return;
            }
            app.request_overlay_repaint();
        } else {
            app.set_overlay(None);
        }
    }
    pub(crate) fn close_popups(&mut self, app: &mut App) {
        if self.menu.is_some()
            || self.dialog.is_some()
            || self.settings.is_some()
            || self.preview.is_some()
            || self.overlay_rect.is_some()
        {
            self.menu = None;
            self.dialog = None;
            self.settings = None;
            if self.preview.take().is_some() {
                self.preview_engine.cancel();
            }
            self.overlay_rect = None;
            app.set_overlay(None);
        }
    }
}
