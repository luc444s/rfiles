use super::*;

impl Files {
    pub(crate) fn this_pc_view(&self) -> bool {
        self.current.as_deref().is_some_and(is_this_pc_path)
    }
    pub(crate) fn active_view_mode(&self) -> ViewMode {
        if self.this_pc_view() {
            if self.recursive_search_active() {
                self.view_mode
            } else {
                ViewMode::ThisPc
            }
        } else {
            self.view_mode
        }
    }
    pub(crate) fn request_load(&mut self, app: &mut App, path: PathBuf, action: Action) {
        self.tabs[self.active_tab].path = path.clone();
        self.pending_id = self.pending_id.wrapping_add(1).max(1);
        let id = self.pending_id;
        self.pending_action = action;
        self.loading = true;
        self.set_error(None);
        self.set_notice(None);
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.loading = false;
            self.set_error(Some("Could not create worker wake channel".into()));
            app.request_repaint(self.layout.status);
            return;
        };
        fs::spawn_load(
            self.sender.clone(),
            wake,
            id,
            path,
            self.show_hidden,
            self.sort,
            self.descending,
        );
        app.request_repaint(self.layout.status);
    }
    pub(super) fn refresh_path(&mut self, app: &mut App) {
        if self.this_pc_view() {
            self.refresh_drives(app);
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
            return;
        }
        if let Some(path) = self.current.clone() {
            self.request_load(app, path, Action::Reload);
        }
    }
    pub(crate) fn apply_show_hidden(&mut self, app: &mut App, show: bool) {
        if self.show_hidden == show {
            return;
        }
        self.show_hidden = show;
        let save_error = crate::view::save_hidden_preference(show).err();
        self.refresh_path(app);
        if let Some(error) = save_error {
            self.set_error(Some(format!("Could not save hidden files setting: {error}")));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        } else {
            self.status_notice(
                app,
                if show {
                    "Hidden files shown"
                } else {
                    "Hidden files hidden"
                },
            );
        }
        app.request_overlay_repaint();
    }
    pub(crate) fn remember_location(&self) {
        if self.picker.is_none() {
            if let Some(current) = self.current.as_ref() {
                let _ = crate::location::save(current);
            }
        }
    }
    pub(crate) fn refresh_drives(&mut self, _app: &mut App) {
        let folders: Vec<Entry> = self
            .home_children
            .iter()
            .map(|place| Entry {
                name: place.path.as_os_str().to_os_string(),
                lossy_display: Some(place.label.clone()),
                is_dir: true,
                is_symlink: false,
                broken: false,
                executable: false,
                size: None,
                modified: std::fs::metadata(&place.path)
                    .ok()
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| {
                        time.duration_since(std::time::UNIX_EPOCH)
                            .ok()
                            .map(|duration| duration.as_secs())
                    }),
                dev: 0,
                ino: 0,
                modified_nsec: 0,
            })
            .collect();
        self.drives = fs::drive_infos(&self.partitions);
        let mut entries = if self.this_pc_folders_expanded {
            folders
        } else {
            Vec::new()
        };
        self.layout.this_pc_folders = entries.len();
        if self.this_pc_drives_expanded {
            entries.extend(self.drives.iter().map(|drive| Entry {
                name: drive.path.as_os_str().to_os_string(),
                lossy_display: Some(drive.label.clone()),
                is_dir: true,
                is_symlink: false,
                broken: false,
                executable: false,
                size: Some(drive.total),
                modified: None,
                dev: 0,
                ino: 0,
                modified_nsec: 0,
            }));
        }
        self.entries = Arc::new(entries);
        self.thumb_view.clear();
        self.clamp_scroll();
    }
    pub(crate) fn navigate(&mut self, app: &mut App, path: PathBuf, action: Action) {
        self.editing = false;
        self.inline_edit = None;
        if is_this_pc_path(&path) {
            self.show_this_pc(app, action);
            return;
        }
        self.request_load(app, path, action);
    }
    pub(super) fn go_back(&mut self, app: &mut App) {
        if let Some(path) = self.back.last().cloned() {
            self.navigate(app, path, Action::Back);
        }
    }
    pub(super) fn go_forward(&mut self, app: &mut App) {
        if let Some(path) = self.forward.last().cloned() {
            self.navigate(app, path, Action::Forward);
        }
    }
    pub(super) fn go_up(&mut self, app: &mut App) {
        if self.this_pc_view() {
            return;
        }
        if let Some(parent) = self
            .current
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
        {
            self.navigate(app, parent, Action::Normal);
        }
    }
    pub(crate) fn apply_result(&mut self, app: &mut App, result: LoadResult) {
        if result.id != self.pending_id {
            return;
        }
        self.loading = false;
        match result.result {
            Ok(data) => {
                // A background load/reload may finish right after the user
                // opened Settings; keep the modal open instead of closing it
                // under their cursor.
                let settings = self.settings.take();
                self.close_popups(app);
                if let Some(settings) = settings {
                    self.settings = Some(settings);
                    self.sync_overlay(app);
                }
                let old = self.current.take();
                match self.pending_action {
                    Action::Normal => {
                        if let Some(old) = old.as_ref() {
                            if old != &data.path {
                                self.back.push(old.clone());
                                self.forward.clear();
                            }
                        }
                    }
                    Action::Back => {
                        if self.back.last().is_some_and(|p| p == &data.path) {
                            self.back.pop();
                        }
                        if let Some(old) = old.filter(|p| p != &data.path) {
                            self.forward.push(old);
                        }
                    }
                    Action::Forward => {
                        if self.forward.last().is_some_and(|p| p == &data.path) {
                            self.forward.pop();
                        }
                        if let Some(old) = old.filter(|p| p != &data.path) {
                            self.back.push(old);
                        }
                    }
                    Action::Reload => {}
                }
                self.current_display = data.path.to_string_lossy().into_owned();
                self.tabs[self.active_tab].path = data.path.clone();
                self.current = Some(data.path.clone());
                self.remember_location();
                self.entries = Arc::new(data.entries);
                self.selected.clear();
                self.anchor = None;
                self.cursor = None;
                self.scroll = 0;
                self.scrollbar_drag = None;
                self.editing = false;
                self.inline_edit = None;
                self.last_click = None;
                if self.trace {
                    eprintln!(
                        "rfiles load path={} entries={} scan_us={} list_w={} list_h={}",
                        data.path.display(),
                        self.entries.len(),
                        data.elapsed_us,
                        self.layout.list.w,
                        self.layout.list.h
                    );
                }
                if self.search.open {
                    self.search.saved = None;
                    self.refresh_search_after_navigation(app);
                }
                self.invalidate_thumbnails(true);
                self.sync_thumbnails(app);
                if let Some(target) = self.pending_select_path.take() {
                    if let Some(row) = (0..self.view_len()).find(|row| {
                        self.view_path(*row).as_deref() == Some(target.as_path())
                    }) {
                        self.select_single(row);
                        self.ensure_visible(app, row);
                        self.sync_thumbnails(app);
                        self.selection_changed(app);
                    }
                }
                if let Some(target) = self.pending_inline_edit.take() {
                    if let Some(row) = (0..self.view_len()).find(|row| {
                        self.view_path(*row).as_deref() == Some(target.as_path())
                    }) {
                        let name = target
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        self.select_single(row);
                        self.ensure_visible(app, row);
                        let len = name.chars().count();
                        self.inline_edit = Some(InlineEdit {
                            path: target,
                            text: name,
                            cursor: len,
                            anchor: Some(0),
                            selecting: false,
                        });
                    }
                }
                app.request_layout();
            }
            Err((path, error)) => {
                self.set_error(Some(format!("{}: {}", path.display(), error)));
                app.request_repaint(self.layout.status);
                app.request_repaint(self.layout.top);
            }
        }
    }
}
