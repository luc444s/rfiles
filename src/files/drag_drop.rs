use super::*;

impl Files {
    pub(crate) fn drop_target_now(&self, x: f64, y: f64) -> Option<DropTarget> {
        if self.settings.is_some() {
            return None;
        }
        if let Some(place) = (0..self.places.len()).find(|index| {
            self.layout.place_visible(*index)
                && self.layout.side_item_rect(*index).contains(x, y)
        }) {
            return Some(DropTarget::Place(place));
        }
        if let Some(row) = self.item_at(x, y) {
            if self.view_is_dir(row) {
                return Some(DropTarget::Row(row));
            }
        }
        None
    }
    pub(crate) fn drop_target_path(&self, target: DropTarget) -> Option<PathBuf> {
        match target {
            DropTarget::Row(index) => self.view_is_dir(index).then(|| self.view_path(index))?,
            DropTarget::Place(index) => self.places.get(index).map(|place| place.path.clone()),
        }
    }
    pub(super) fn target_name(&self, target: DropTarget) -> Option<&str> {
        match target {
            DropTarget::Row(index) => self.view_display(index),
            DropTarget::Place(index) => self.places.get(index).map(|place| place.label.as_str()),
        }
    }
    pub(crate) fn drop_highlight(&self) -> Option<DropTarget> {
        if let Some(drag) = &self.drag {
            if drag.active {
                return drag.target;
            }
        }
        if let Some(external) = &self.external_drag {
            if external.accepts {
                return external.target;
            }
        }
        None
    }
    pub(crate) fn drag_hint(&self) -> Option<String> {
        if let Some(drag) = &self.drag {
            if drag.active {
                let count = drag.paths.len();
                let verb = if drag.copy { "Copy" } else { "Move" };
                let items = if count == 1 { "item" } else { "items" };
                if let Some(name) = drag.target.and_then(|target| self.target_name(target)) {
                    return Some(format!("{verb} {count} {items} to {name}"));
                }
                return Some(format!("{verb} {count} {items} — drop on a folder"));
            }
        }
        if let Some(external) = &self.external_drag {
            if external.accepts {
                if let Some(name) = external.target.and_then(|target| self.target_name(target)) {
                    return Some(format!("Drop to copy into {name}"));
                }
                return Some("Drop files to copy here".into());
            }
        }
        None
    }
    pub(crate) fn request_drag_repaint(&self, app: &mut App) {
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.sidebar);
        app.request_repaint(self.layout.status);
    }
    pub(crate) fn complete_drop(
        &mut self,
        app: &mut App,
        paths: Vec<PathBuf>,
        dest: PathBuf,
        cut: bool,
    ) -> Option<u64> {
        let canonical_dest = std::fs::canonicalize(&dest).unwrap_or_else(|_| dest.clone());
        let filtered: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| {
                path.parent()
                    .and_then(|parent| std::fs::canonicalize(parent).ok())
                    .as_deref()
                    != Some(canonical_dest.as_path())
            })
            .collect();
        if filtered.is_empty() {
            self.set_notice(Some("Already in that folder".into()));
            self.set_error(None);
            app.request_repaint(self.layout.status);
            return None;
        }
        self.queue_task(
            app,
            fs::Task::Transfer {
                paths: filtered,
                dest,
                cut,
            },
        )
    }
    pub(crate) fn handle_drag_enter(&mut self, app: &mut App, x: f64, y: f64, accepts: bool) {
        if self.trace {
            eprintln!("rfiles dnd enter x={x:.1} y={y:.1} accepts={accepts}");
        }
        if self.settings.as_ref().is_some_and(|modal|modal.section == crate::settings::SettingsSection::Appearance
            && modal.theme_tab == crate::settings::ThemeTab::Icons) {
            self.external_drag = Some(ExternalDrag { accepts, target: None });
            self.request_drag_repaint(app);
            return;
        }
        if self.dialog.is_some() || self.menu.is_some() || self.settings.is_some() {
            self.external_drag = Some(ExternalDrag {
                accepts: false,
                target: None,
            });
            self.request_drag_repaint(app);
            return;
        }
        let target = if accepts {
            self.drop_target_now(x, y)
        } else {
            None
        };
        let changed = self
            .external_drag
            .as_ref()
            .is_none_or(|current| current.accepts != accepts || current.target != target);
        self.external_drag = Some(ExternalDrag { accepts, target });
        if changed {
            self.request_drag_repaint(app);
        }
    }
    pub(crate) fn handle_drag_move(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(accepts) = self.external_drag.as_ref().map(|drag| drag.accepts) else {
            return;
        };
        let target = if accepts && self.dialog.is_none() && self.menu.is_none() && self.settings.is_none() {
            self.drop_target_now(x, y)
        } else {
            None
        };
        let mut changed = false;
        if let Some(external) = self.external_drag.as_mut() {
            if external.target != target {
                external.target = target;
                changed = true;
            }
        }
        if changed {
            self.request_drag_repaint(app);
        }
    }
    pub(crate) fn handle_drag_leave(&mut self, app: &mut App) {
        if self.trace {
            eprintln!("rfiles dnd leave");
        }
        if self.external_drag.take().is_some() {
            self.request_drag_repaint(app);
        }
    }
    pub(crate) fn handle_drag_finished(&mut self, app: &mut App, moved: bool) {
        let Some(paths) = self.exported.take() else {
            return;
        };
        if self.trace {
            eprintln!("rfiles dnd finished moved={moved} paths={}", paths.len());
        }
        if moved && !paths.is_empty() {
            self.spawn_task(app, fs::Task::Remove { paths });
        }
    }
    pub(crate) fn handle_drop_data(
        &mut self,
        app: &mut App,
        x: f64,
        y: f64,
        text: &str,
        moved: bool,
    ) {
        self.external_drag = None;
        if self.trace {
            eprintln!("rfiles dnd drop data bytes={} moved={moved}", text.len());
        }
        if let Some(modal) = self.settings.as_ref() {
            let rect = crate::settings::modal_rect(&self.layout);
            let gallery = (0..25).any(|index| crate::settings::icons::tile(rect,index)
                .contains(x,y+modal.scroll() as f64));
            if modal.section == crate::settings::SettingsSection::Appearance
                && modal.theme_tab == crate::settings::ThemeTab::Icons && gallery {
                let paths = fs::parse_uri_list(text.as_bytes());
                let name = crate::external_icons::current()
                    .and_then(|path|path.parent()?.file_name()?.to_str().map(str::to_owned))
                    .filter(|name|crate::custom_icons::user_pack(name))
                    .unwrap_or_else(||"Custom".into());
                let mut done = 0;
                let mut failures = 0;
                for path in paths.iter().take(24) {
                    if path.extension().is_none_or(|ext|ext != "svg") { failures += 1; continue; }
                    let role = crate::custom_icons::role_for_path(path).unwrap_or(modal.icon_role);
                    if crate::custom_icons::import(&name,role,path,false).is_ok() { done += 1; }
                    else { failures += 1; }
                }
                if done > 0 {
                    let _ = crate::external_icons::select_installed(&name);
                    if let Some(modal) = self.settings.as_mut() {
                        modal.icon_packs = std::sync::Arc::new(crate::icon_commands::installed().unwrap_or_default());
                    }
                }
                self.status_notice(app,&format!("SVG import: {done} imported, {failures} failed"));
                app.finish_drop(false);
                for region in self.layout.regions() { app.request_repaint(region); }
                app.request_overlay_repaint();
                return;
            }
        }
        if self.dialog.is_some() || self.menu.is_some() || self.settings.is_some() {
            self.set_notice(Some("Drop ignored while a dialog is open".into()));
            self.set_error(None);
            app.finish_drop(false);
            self.request_drag_repaint(app);
            return;
        }
        let paths = fs::parse_uri_list(text.as_bytes());
        if paths.is_empty() {
            self.set_error(Some("Unsupported drop data".into()));
            self.set_notice(None);
            app.finish_drop(false);
            self.request_drag_repaint(app);
            return;
        }
        let target = self.drop_target_now(x, y);
        let dest = if let Some(target) = target {
            self.drop_target_path(target)
        } else if self.layout.list.contains(x, y) {
            self.current.clone()
        } else {
            None
        };
        let task_id = if let Some(dest) = dest {
            self.complete_drop(app, paths, dest, moved)
        } else {
            self.set_notice(Some("Drop cancelled".into()));
            self.set_error(None);
            app.request_repaint(self.layout.status);
            None
        };
        if let Some(id) = task_id {
            self.drop_finish_id = Some(id);
        } else {
            if self.trace {
                eprintln!("rfiles dnd no transfer; drop rejected");
            }
            app.finish_drop(false);
        }
        self.request_drag_repaint(app);
    }
}
