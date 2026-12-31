use super::*;

impl Files {
    pub(super) fn build_ghost(&self, drag: &DragState, rect: Rect) -> GhostIcon {
        let (label, is_dir) = if drag.paths.len() == 1 {
            if let Some(display) = self.view_display(drag.primary_row) {
                (display.to_string(), self.view_is_dir(drag.primary_row))
            } else {
                (
                    drag.paths[0]
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    false,
                )
            }
        } else {
            (format!("{} items", drag.paths.len()), false)
        };
        GhostIcon {
            rect,
            label,
            is_dir,
            multiple: drag.paths.len() > 1,
        }
    }
    pub(crate) fn clear_ghost(&mut self, app: &mut App) {
        self.ghost = None;
        app.set_ghost(None);
    }
    pub(super) fn update_ghost(&mut self, app: &mut App, x: f64, y: f64) {
        let rect = ghost_rect_at(&self.layout, x, y);
        if let Some(ghost) = self.ghost.as_mut() {
            ghost.rect = rect;
            app.set_ghost(Some(rect));
            return;
        }
        let Some(drag) = self.drag.as_ref() else {
            return;
        };
        let ghost = self.build_ghost(drag, rect);
        if app.set_ghost(Some(ghost.rect)) {
            self.ghost = Some(ghost);
        }
    }
    pub(crate) fn handle_pointer_up(&mut self, app: &mut App, x: f64, y: f64, ctrl: bool) {
        let mut finish_json_drag = false;
        if let Some(settings) = self.settings.as_mut() {
            if settings.color_json_scroll_dragging {
                settings.color_json_scroll_dragging = false;
                finish_json_drag = true;
            } else if settings.color_json_dragging {
                settings.color_json_dragging = false;
                if settings.color_json_anchor == Some(settings.color_json_cursor) {
                    settings.color_json_anchor = None;
                }
                finish_json_drag = true;
            }
        }
        if finish_json_drag {
            app.request_overlay_repaint();
            return;
        }
        let mut finish_color_drag = false;
        if let Some(settings) = self.settings.as_mut() {
            if settings.color_drag != 0 {
                settings.color_drag = 0;
                finish_color_drag = true;
            }
        }
        if finish_color_drag {
            self.persist_editor_colors(app);
            app.request_overlay_repaint();
            return;
        }
        if self.scrollbar_drag.take().is_some() {
            self.show_scrollbar(app);
            return;
        }
        if let Some(edit) = self.inline_edit.as_mut() {
            if edit.selecting {
                edit.selecting = false;
                return;
            }
        }
        self.clear_ghost(app);
        if self.finish_marquee(app, x, y) {
            return;
        }
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        if drag.active {
            drag.copy = ctrl;
            if let Some(target) = self.drop_target_now(x, y) {
                if let Some(dest) = self.drop_target_path(target) {
                    let _ = self.complete_drop(app, drag.paths, dest, !drag.copy);
                }
            }
        } else if let Some(row) = drag.collapse {
            self.select_single(row);
            self.selection_changed(app);
        }
        self.request_drag_repaint(app);
    }
    pub(super) fn begin_external_drag(&mut self, app: &mut App, drag: DragState) {
        self.clear_ghost(app);
        if drag.active {
            let data = fs::uri_list(&drag.paths);
            if data.is_empty() {
                self.set_error(Some("Cannot export selection".into()));
                self.set_notice(None);
            } else {
                let label = if drag.paths.len() == 1 {
                    drag.paths[0]
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    format!("{} items", drag.paths.len())
                };
                let payload = vec![("text/uri-list".to_string(), data)];
                let started = app.start_drag(drag.serial, payload, &label, true);
                if self.trace {
                    eprintln!("rfiles dnd start_drag started={started} paths={}", drag.paths.len());
                }
                if started {
                    self.set_error(None);
                    self.exported = Some(drag.paths.clone());
                } else {
                    self.set_error(Some("Drag and drop unavailable".into()));
                    self.set_notice(None);
                }
            }
        } else if let Some(row) = drag.collapse {
            self.select_single(row);
            self.selection_changed(app);
        }
        self.request_drag_repaint(app);
    }
    pub(crate) fn handle_pointer_leave(&mut self, app: &mut App) {
        app.set_text_cursor(false);
        self.cancel_marquee(app);
        let Some(drag) = self.drag.take() else {
            return;
        };
        self.begin_external_drag(app, drag);
    }
}
