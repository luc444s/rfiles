use crate::clipboard;
use crate::fs::{self, Entry, LoadResult, SortKey};
use crate::state::*;
use crate::view::{self, ViewMode};
use rgui_core::Rect;
use crate::gui::App;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) fn open_with_default(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]).arg(path);
        command
    };
    #[cfg(not(windows))]
    let command = {
        let mut command = Command::new("xdg-open");
        command.arg(path);
        command
    };
    crate::default_apps::spawn_reaped(command)
}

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
    pub(crate) fn handle_touch_down(&mut self, app: &mut App, serial: u32, x: f64, y: f64) {
        let started = Instant::now();
        self.touch = Some(TouchGesture {
            start: (x, y),
            last: (x, y),
            serial,
            started,
            scrolling: false,
            activated: false,
            long_pressed: false,
        });
        if self.begin_scrollbar_drag(app, x, y) {
            return;
        }
        self.arm_key_wake(app);
    }

    pub(crate) fn handle_touch_move(&mut self, app: &mut App, x: f64, y: f64) {
        if self.scrollbar_drag.is_some() {
            self.update_scrollbar_drag(app, y);
            return;
        }
        let in_settings = self.settings.is_some();
        let rows = if in_settings {
            crate::settings::modal_rect(&self.layout)
        } else {
            view::viewport(&self.layout, self.active_view_mode())
        };
        let Some(gesture) = self.touch.as_mut() else { return };
        if gesture.long_pressed {
            return;
        }
        let motion = gesture.advance(x, y, rows);
        let on_rows = rows.contains(gesture.start.0, gesture.start.1);
        let serial = gesture.serial;
        let start = gesture.start;
        let activated = gesture.activated;
        match motion {
            TouchMotion::Scroll(delta) => {
                self.drag = None;
                self.last_click = None;
                self.clear_ghost(app);
                if in_settings {
                    self.scroll_settings_by(app, delta);
                } else {
                    self.scroll_by(delta, app);
                }
            }
            TouchMotion::Move => {
                if in_settings {
                    return;
                }
                if !activated {
                    self.touch.as_mut().unwrap().activated = true;
                    if on_rows {
                        self.handle_click(app, serial, start.0, start.1, false, false);
                    }
                }
                if on_rows {
                    self.handle_pointer_move(app, x, y, false);
                }
            }
            TouchMotion::Wait => {}
        }
    }

    pub(crate) fn handle_touch_up(&mut self, app: &mut App) {
        if self.scrollbar_drag.take().is_some() {
            self.touch = None;
            self.show_scrollbar(app);
            return;
        }
        // An Up can arrive in the same Wayland batch as the timer expiry.
        if self.touch.as_ref().is_some_and(TouchGesture::should_long_press) {
            self.handle_touch_timeout(app);
        }
        if let Some(gesture) = self.touch.take() {
            if gesture.long_pressed || gesture.scrolling {
                return;
            }
            if !gesture.activated {
                self.handle_click(app, gesture.serial, gesture.last.0, gesture.last.1, false, false);
            }
            if !gesture.activated || view::viewport(&self.layout, self.active_view_mode()).contains(gesture.start.0, gesture.start.1) {
                self.handle_pointer_up(app, gesture.last.0, gesture.last.1, false);
            }
        }
    }

    pub(crate) fn handle_touch_cancel(&mut self, app: &mut App) {
        self.touch = None;
        self.scrollbar_drag = None;
        self.arm_key_wake(app);
        self.drag = None;
        self.clear_ghost(app);
        self.request_drag_repaint(app);
    }

    pub(crate) fn handle_touch_timeout(&mut self, app: &mut App) {
        if let Some(gesture) = self.touch.as_mut() {
            if gesture.should_long_press() {
                gesture.long_pressed = true;
                let (x, y) = gesture.last;
                self.arm_key_wake(app);
                self.handle_right_click(app, x, y);
            }
        }
    }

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
    fn queue_task(&mut self, app: &mut App, task: fs::Task) -> Option<u64> {
        if self.history_pending.is_some() {
            self.error = Some("Wait for Undo/Redo before starting another file operation".into());
            app.request_repaint(self.layout.status);
            return None;
        }
        self.task_id = self.task_id.wrapping_add(1).max(1);
        let id = self.task_id;
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.error = Some("Could not create worker wake channel".into());
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return None;
        };
        let progress = self.task_progress_sender.clone();
        let working = if matches!(&task, fs::Task::DeletePermanent { .. }) {
            "Deleting permanently..."
        } else {
            "Working..."
        };
        fs::spawn_task_with_progress(
            self.task_sender.clone(),
            wake,
            id,
            task,
            Some(progress),
        );
        self.task_progress = None;
        self.set_notice(Some(working.into()));
        self.error = None;
        app.request_repaint(self.layout.status);
        Some(id)
    }
    fn spawn_task(&mut self, app: &mut App, task: fs::Task) {
        let _ = self.queue_task(app, task);
    }
    pub(crate) fn handle_task_progress(&mut self, app: &mut App, progress: fs::TaskProgress) {
        self.task_progress = Some(progress);
        app.request_repaint(self.layout.status);
    }
    pub(crate) fn handle_task_result(&mut self, app: &mut App, result: fs::TaskResult) {
        let id = result.id;
        if self.task_progress.is_some_and(|progress| progress.id == id) {
            self.task_progress = None;
        }
        let is_error = result.result.is_err();
        let mut refreshed_history = result.undo;
        let (message, confirm_message) = match result.result {
            Ok(message) => (message, None),
            Err((path, error)) => match error.strip_prefix(fs::CONFIRM_DELETE_PREFIX) {
                Some(reason) => (reason.to_string(), Some(reason.to_string())),
                None => (format!("{}: {error}", path.display()), None),
            },
        };
        if self.drop_finish_id == Some(id) {
            self.drop_finish_id = None;
            app.finish_drop(!is_error);
        }
        if self.paste_cut_id == Some(id) {
            self.paste_cut_id = None;
            if !is_error {
                clipboard::clear();
                #[cfg(feature = "x11")]
                app.clear_clipboard();
                self.clipboard = None;
                app.request_repaint(self.layout.list);
            }
        }
        if let Some((pending_id, direction, position)) = self.history_pending.take() {
            if pending_id == id {
                if !is_error {
                    match direction {
                        HistoryDirection::Undo => {
                            if position < self.undo_stack.len() {
                                let op = self.undo_stack.remove(position);
                                self.redo_stack.push(op);
                            }
                        }
                        HistoryDirection::Redo => {
                            if position < self.redo_stack.len() {
                                let op = self.redo_stack.remove(position);
                                self.undo_stack.push(refreshed_history.take().unwrap_or(op));
                            }
                        }
                    }
                }
            } else {
                self.history_pending = Some((pending_id, direction, position));
            }
        }
        if let Some(op) = refreshed_history {
            self.undo_stack.push(op);
            self.redo_stack.clear();
        }
        if let Some(reason) = confirm_message {
            self.history_pending = None;
            self.error = None;
            self.set_notice(None);
            self.dialog = Some(Dialog {
                kind: DialogKind::ConfirmUndo,
                title: "Confirm Undo".into(),
                text: reason.clone(),
                error: None,
                lines: vec![
                    "The copied item was modified externally.".into(),
                    reason,
                    "Delete it anyway?".into(),
                ],
            });
            self.sync_overlay(app);
            app.request_repaint(self.layout.status);
            return;
        }
        if let Some(path) = self.current.clone() {
            self.request_load(app, path, Action::Reload);
        }
        if is_error {
            self.error = Some(message);
            self.set_notice(None);
        } else {
            self.set_notice(Some(message));
            self.error = None;
        }
        app.request_repaint(self.layout.status);
    }
    fn apply_history(&mut self, app: &mut App, direction: HistoryDirection) {
        if self.history_pending.is_some() {
            self.status_notice(app, "History operation already in progress");
            return;
        }
        let op = match direction {
            HistoryDirection::Undo => self.undo_stack.last().cloned(),
            HistoryDirection::Redo => self.redo_stack.last().cloned(),
        };
        let Some(op) = op else {
            self.status_notice(
                app,
                match direction {
                    HistoryDirection::Undo => "Nothing to undo",
                    HistoryDirection::Redo => "Nothing to redo",
                },
            );
            return;
        };
        let task = match direction {
            HistoryDirection::Undo => fs::Task::Undo { op },
            HistoryDirection::Redo => fs::Task::Redo { op },
        };
        if let Some(id) = self.queue_task(app, task) {
            let position = match direction {
                HistoryDirection::Undo => self.undo_stack.len() - 1,
                HistoryDirection::Redo => self.redo_stack.len() - 1,
            };
            self.history_pending = Some((id, direction, position));
        }
    }
    fn open_paths_default(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        let mut failed = false;
        for path in paths {
            match open_with_default(&path) {
                Ok(_) => {}
                Err(error) => {
                    self.error = Some(format!("Cannot open {}: {error}", path.display()));
                    self.set_notice(None);
                    failed = true;
                }
            }
        }
        if !failed {
            self.error = None;
            self.set_notice(Some("Opened with default application".into()));
        }
        app.request_repaint(self.layout.status);
    }
    fn open_app_chooser(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.default_apps = crate::default_apps::DefaultApps::load();
        let apps = self.default_apps.all_choices();
        if apps.is_empty() {
            self.error = Some("No applications found".into());
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return;
        }
        let text = if paths.len() == 1 {
            paths[0]
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            format!("{} items", paths.len())
        };
        self.dialog = Some(Dialog {
            kind: DialogKind::AppChooser {
                paths,
                apps,
                scroll: 0,
            },
            title: "Open With".into(),
            text,
            error: None,
            lines: Vec::new(),
        });
        self.sync_overlay(app);
    }
    fn open_run_program(&mut self, app: &mut App, path: PathBuf) {
        let mut command = Command::new(&path);
        if let Some(parent) = path.parent() {
            command.current_dir(parent);
        }
        match crate::default_apps::spawn_reaped(command) {
            Ok(_) => {
                self.set_notice(Some(format!("Started {}", path.display())));
                self.error = None;
            }
            Err(error) => self.error = Some(format!("Cannot run {}: {error}", path.display())),
        }
        app.request_repaint(self.layout.status);
    }
    fn place_at(&self, x: f64, y: f64) -> Option<usize> {
        (0..self.places.len()).find(|index| {
            self.layout.place_visible(*index)
                && self.layout.side_item_rect(*index).contains(x, y)
        })
    }
    fn open_with_submenu(&mut self, path: &Path, run_enabled: Option<bool>) -> Vec<MenuEntry> {
        self.default_apps = crate::default_apps::DefaultApps::load();
        let mut submenu = Vec::new();
        if let Some(label) = self.default_apps.default_app_label_for_path(path) {
            submenu.push(MenuEntry {
                id: MenuItemId::OpenDefault,
                label,
                enabled: true,
                submenu: false,
                separator: false,
                checked: None,
            });
        }
        submenu.push(MenuEntry {
            id: MenuItemId::OpenOther,
            label: "Other...".into(),
            enabled: true,
            submenu: false,
            separator: false,
            checked: None,
        });
        if let Some(enabled) = run_enabled {
            submenu.push(MenuEntry {
                id: MenuItemId::RunProgram,
                label: "Run as Program".into(),
                enabled,
                submenu: false,
                separator: false,
                checked: None,
            });
        }
        submenu
    }
    pub(crate) fn open_context_menu(&mut self, app: &mut App, x: f64, y: f64) {
        if self.dialog.is_some() || self.settings.is_some() {
            return;
        }
        if self.active_view_mode() == ViewMode::List
            && self.layout.header.contains(x, y)
        {
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target: MenuTarget::Header,
                paths: Vec::new(),
                dir: self.current.clone().unwrap_or_default(),
                items: menu_entries_header(),
                submenu: Vec::new(),
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
            self.sync_overlay(app);
            return;
        }
        if let Some(index) = self.place_at(x, y) {
            let path = self.places[index].path.clone();
            let target = if self.places[index].kind == crate::fs::PlaceKind::ThisPc {
                MenuTarget::ThisPc
            } else {
                MenuTarget::Place
            };
            let submenu = self.open_with_submenu(&path, None);
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target,
                dir: path.clone(),
                paths: vec![path],
                items: menu_entries_place(),
                submenu,
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
            self.sync_overlay(app);
            return;
        }
        if self.this_pc_view() && !self.recursive_search_active() {
            if let Some(row) = self.item_at(x, y) {
                if !self.selected.contains(&row) {
                    self.select_single(row);
                    self.selection_changed(app);
                }
                let Some(path) = self.view_path(row) else {
                    return;
                };
                let submenu = self.open_with_submenu(&path, None);
                self.menu = Some(Menu {
                    x: x as i32,
                    y: y as i32,
                    target: MenuTarget::Place,
                    dir: path.clone(),
                    paths: vec![path],
                    items: menu_entries_place(),
                    submenu,
                    submenu_open: false,
                    hover: None,
                    submenu_hover: None,
                });
                self.sync_overlay(app);
                return;
            }
            return;
        }
        let Some(dir) = self.current.clone() else {
            return;
        };
        if let Some(row) = self.item_at(x, y) {
            if !self.selected.contains(&row) {
                self.select_single(row);
                self.selection_changed(app);
            }
            let indices: Vec<usize> = self
                .selected
                .iter()
                .copied()
                .filter(|index| *index < self.view_len())
                .collect();
            if indices.is_empty() {
                return;
            }
            let paths: Vec<PathBuf> = indices
                .iter()
                .filter_map(|i| self.view_path(*i))
                .collect();
            if paths.is_empty() {
                return;
            }
            let run_enabled = indices.len() == 1 && self.view_executable(indices[0]);
            let submenu = self.open_with_submenu(&paths[0], Some(run_enabled));
            let in_trash = fs::is_in_trash(&dir);
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target: MenuTarget::Entries,
                paths,
                dir,
                items: menu_entries_files(in_trash),
                submenu,
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
        } else if view::viewport(&self.layout, self.active_view_mode()).contains(x, y) {
            let paste = self.clipboard.as_ref().is_some_and(|c| !c.paths.is_empty());
            let submenu = self.open_with_submenu(&dir, None);
            self.menu = Some(Menu {
                x: x as i32,
                y: y as i32,
                target: MenuTarget::Background,
                paths: vec![dir.clone()],
                dir,
                items: menu_entries_background(paste),
                submenu,
                submenu_open: false,
                hover: None,
                submenu_hover: None,
            });
        } else {
            return;
        }
        self.sync_overlay(app);
    }
    fn dialog_input(
        app: &mut App,
        title: &str,
        text: String,
        action: &'static str,
        purpose: InputPurpose,
    ) -> Dialog {
        let _ = app;
        Dialog {
            kind: DialogKind::Input { purpose, action },
            title: title.into(),
            text,
            error: None,
            lines: Vec::new(),
        }
    }
    fn activate_menu(&mut self, app: &mut App, id: MenuItemId) {
        let Some(menu) = self.menu.take() else { return };
        let paths = menu.paths.clone();
        let dir = menu.dir.clone();
        match id {
            MenuItemId::NewFolder => {
                let _ = dir;
                self.new_folder_dialog(app);
            }
            MenuItemId::NewWindow => {
                self.open_new_window(app);
            }
            MenuItemId::NewTab => {
                self.add_tab(app);
            }
            MenuItemId::Open => {
                if menu.target == MenuTarget::ThisPc {
                    self.navigate(app, this_pc_path(), Action::Normal);
                } else if let Some(path) = paths.first().cloned() {
                    self.navigate(app, path, Action::Normal);
                }
            }
            MenuItemId::OpenNewTab => {
                if menu.target == MenuTarget::ThisPc {
                    self.add_tab_at(app, this_pc_path());
                } else if let Some(path) = paths.first().cloned() {
                    self.add_tab_at(app, path);
                }
            }
            MenuItemId::OpenNewWindow => {
                if menu.target == MenuTarget::ThisPc {
                    self.open_new_window_at(app, None);
                } else if let Some(path) = paths.first().cloned() {
                    self.open_new_window_at(app, Some(&path));
                }
            }
            MenuItemId::OpenDefault => {
                self.open_paths_default(app, paths);
            }
            MenuItemId::OpenOther => {
                self.open_app_chooser(app, paths);
            }
            MenuItemId::RunProgram => {
                if let Some(path) = paths.first().cloned() {
                    self.open_run_program(app, path);
                }
            }
            MenuItemId::Paste => {
                self.paste_clipboard_into(app, dir);
            }
            MenuItemId::Cut | MenuItemId::Copy => {
                let paths: Vec<PathBuf> = if menu.target == MenuTarget::Entries {
                    paths
                } else {
                    Vec::new()
                };
                let mode = if id == MenuItemId::Cut {
                    ClipMode::Cut
                } else {
                    ClipMode::Copy
                };
                self.set_clipboard(app, mode, paths);
            }
            MenuItemId::MoveTo | MenuItemId::CopyTo => {
                let purpose = if id == MenuItemId::MoveTo {
                    InputPurpose::MoveTo { paths }
                } else {
                    InputPurpose::CopyTo { paths }
                };
                self.dialog = Some(Self::dialog_input(
                    app,
                    if id == MenuItemId::MoveTo {
                        "Move To"
                    } else {
                        "Copy To"
                    },
                    self.current_display.clone(),
                    if id == MenuItemId::MoveTo {
                        "Move Here"
                    } else {
                        "Copy Here"
                    },
                    purpose,
                ));
            }
            MenuItemId::Rename => {
                if let Some(from) = paths.first().cloned() {
                    self.start_inline_rename(app, from);
                }
            }
            MenuItemId::Compress => {
                let names: Vec<OsString> = if menu.target == MenuTarget::Entries {
                    if paths.len() == 1 {
                        paths[0]
                            .file_name()
                            .map(OsString::from)
                            .into_iter()
                            .collect()
                    } else {
                        paths
                            .iter()
                            .filter_map(|p| p.file_name().map(OsString::from))
                            .collect()
                    }
                } else {
                    dir.file_name().map(OsString::from).into_iter().collect()
                };
                let default = if names.len() == 1 {
                    format!("{}.tar.gz", names[0].to_string_lossy())
                } else {
                    "archive.tar.gz".into()
                };
                if names.is_empty() {
                    self.error = Some("Nothing to compress".into());
                    app.request_repaint(self.layout.status);
                } else {
                    self.dialog = Some(Self::dialog_input(
                        app,
                        "Compress (.tar.gz)",
                        default,
                        "Compress",
                        InputPurpose::Compress { dir, names },
                    ));
                }
            }
            MenuItemId::Restore => {
                if !paths.is_empty() {
                    self.spawn_task(app, fs::Task::Restore { paths });
                }
            }
            MenuItemId::Trash => {
                if !paths.is_empty() {
                    self.confirm_move_to_trash(app, paths);
                }
            }
            MenuItemId::DeletePermanent => {
                if !paths.is_empty() {
                    self.confirm_permanent_delete(app, paths);
                }
            }
            MenuItemId::OpenViewMenu | MenuItemId::OpenSortMenu => {}
            MenuItemId::ToggleColumnSize => {
                self.layout.columns.size = !self.layout.columns.size;
                self.columns_changed(app);
            }
            MenuItemId::ToggleColumnType => {
                self.layout.columns.kind = !self.layout.columns.kind;
                self.columns_changed(app);
            }
            MenuItemId::ToggleColumnModified => {
                self.layout.columns.modified = !self.layout.columns.modified;
                self.columns_changed(app);
            }
            MenuItemId::SortByName => self.sort_by(app, SortKey::Name),
            MenuItemId::SortBySize => self.sort_by(app, SortKey::Size),
            MenuItemId::SortByType => self.sort_by(app, SortKey::Type),
            MenuItemId::SortByModified => self.sort_by(app, SortKey::Modified),
            MenuItemId::SelectAll => {
                self.selected.clear();
                for index in 0..self.view_len() {
                    self.selected.insert(index);
                }
                self.cursor = (self.view_len() > 0).then_some(0);
                self.anchor = self.cursor;
                self.selection_changed(app);
            }
            MenuItemId::Properties => {
                if menu.target == MenuTarget::Background || paths.len() == 1 {
                    let path = paths.first().cloned().unwrap_or(dir);
                    self.prop_id = self.prop_id.wrapping_add(1).max(1);
                    if let Ok(wake) = self.wake_writer.try_clone() {
                        fs::spawn_properties(self.prop_sender.clone(), wake, self.prop_id, path);
                        self.set_notice(Some("Reading properties...".into()));
                        app.request_repaint(self.layout.status);
                    }
                } else {
                    let mut lines = vec![format!("Selected items: {}", paths.len())];
                    let mut total = 0u64;
                    for path in &paths {
                        if let Ok(meta) = std::fs::symlink_metadata(path) {
                            if meta.is_file() {
                                total = total.saturating_add(meta.len());
                            }
                        }
                    }
                    lines.push(format!("Total regular-file size: {total} bytes"));
                    for path in paths.iter().take(3) {
                        lines.push(
                            path.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        );
                    }
                    if paths.len() > 3 {
                        lines.push(format!("... and {} more", paths.len() - 3));
                    }
                    self.dialog = Some(Dialog {
                        kind: DialogKind::Properties,
                        title: "Properties".into(),
                        text: String::new(),
                        error: None,
                        lines,
                    });
                }
            }
        }
        self.sync_overlay(app);
    }
    fn submit_dialog(&mut self, app: &mut App) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let text = dialog.text.trim().to_string();
        let result = match &dialog.kind {
            DialogKind::AppChooser { .. } | DialogKind::Properties => {
                self.sync_overlay(app);
                return;
            }
            DialogKind::ConfirmUndo => {
                if self.history_pending.is_some() {
                    Err("History operation already in progress".to_string())
                } else if let Some(op) = self.undo_stack.last().cloned() {
                    if let Some(id) = self.queue_task(app, fs::Task::ForceUndo { op }) {
                        self.history_pending = Some((id, HistoryDirection::Undo, self.undo_stack.len() - 1));
                    }
                    Ok(())
                } else {
                    Err("Nothing to undo".to_string())
                }
            }
            DialogKind::Input { purpose, .. } => match purpose {
                InputPurpose::MoveTo { paths } | InputPurpose::CopyTo { paths } => {
                    let home = crate::sys::home_dir();
                    let raw = if text == "~" {
                        home.clone()
                    } else if let Some(rest) = text.strip_prefix("~/") {
                        home.join(rest)
                    } else {
                        PathBuf::from(&text)
                    };
                    let dest = if raw.is_absolute() {
                        raw
                    } else {
                        self.current.clone().unwrap_or(home).join(raw)
                    };
                    if !dest.is_dir() {
                        Err("Destination is not an existing directory".into())
                    } else {
                        let cut = matches!(
                            dialog.kind,
                            DialogKind::Input {
                                purpose: InputPurpose::MoveTo { .. },
                                ..
                            }
                        );
                        let task = fs::Task::Transfer {
                            paths: paths.clone(),
                            dest,
                            cut,
                        };
                        self.spawn_task(app, task);
                        Ok(())
                    }
                }
                InputPurpose::Compress { dir, names } => {
                    if text.is_empty() || text.contains('/') {
                        Err("Invalid archive name".into())
                    } else {
                        let archive = if Path::new(&text).is_absolute() {
                            PathBuf::from(&text)
                        } else {
                            dir.join(&text)
                        };
                        let task = fs::Task::Compress {
                            dir: dir.clone(),
                            names: names.clone(),
                            archive,
                        };
                        self.spawn_task(app, task);
                        Ok(())
                    }
                }
            },
        };
        match result {
            Ok(()) => {
                self.sync_overlay(app);
            }
            Err(message) => {
                dialog.error = Some(message);
                self.dialog = Some(dialog);
                self.sync_overlay(app);
            }
        }
    }
    pub(crate) fn request_load(&mut self, app: &mut App, path: PathBuf, action: Action) {
        self.tabs[self.active_tab].path = path.clone();
        self.pending_id = self.pending_id.wrapping_add(1).max(1);
        let id = self.pending_id;
        self.pending_action = action;
        self.loading = true;
        self.error = None;
        self.set_notice(None);
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.loading = false;
            self.error = Some("Could not create worker wake channel".into());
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
    fn refresh_path(&mut self, app: &mut App) {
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
            self.error = Some(format!("Could not save hidden files setting: {error}"));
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
    fn toggle_this_pc_folders(&mut self, app: &mut App) {
        self.this_pc_folders_expanded = !self.this_pc_folders_expanded;
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.last_click = None;
        self.refresh_drives(app);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    fn toggle_this_pc_drives(&mut self, app: &mut App) {
        self.this_pc_drives_expanded = !self.this_pc_drives_expanded;
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.last_click = None;
        self.refresh_drives(app);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    fn handle_this_pc_section_click(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        if !self.this_pc_view() {
            return false;
        }
        if self.recursive_search_active() {
            return true;
        }
        let viewport = view::viewport(&self.layout, ViewMode::ThisPc);
        if !viewport.contains(x, y) {
            return false;
        }
        let folders_rect = Rect::new(
            viewport.x,
            viewport.y - self.scroll,
            viewport.w,
            crate::view::THIS_PC_SECTION_H as u32,
        );
        if folders_rect.contains(x, y) {
            if !self.home_children.is_empty() {
                self.toggle_this_pc_folders(app);
            }
            return true;
        }
        let visible_folders = self.layout.this_pc_folders.min(self.entries.len());
        let cols = view::this_pc_columns(viewport, self.grid_zoom);
        let folder_rows = if visible_folders == 0 {
            0
        } else {
            (visible_folders + cols - 1) / cols
        };
        let drives_header_top = crate::view::THIS_PC_SECTION_H
            + folder_rows as i32 * view::this_pc_folder_height(self.grid_zoom);
        let drives_rect = Rect::new(
            viewport.x,
            viewport.y + drives_header_top - self.scroll,
            viewport.w,
            crate::view::THIS_PC_SECTION_H as u32,
        );
        if drives_rect.contains(x, y) {
            if !self.drives.is_empty() {
                self.toggle_this_pc_drives(app);
            }
            return true;
        }
        false
    }
    pub(crate) fn restore_this_pc(&mut self, app: &mut App) {
        self.current = Some(this_pc_path());
        self.current_display = "This PC".into();
        self.tabs[self.active_tab].path = this_pc_path();
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.scroll = 0;
        self.loading = false;
        self.editing = false;
        self.inline_edit = None;
        self.last_click = None;
        self.refresh_drives(app);
        self.remember_location();
        app.request_layout();
    }
    pub(crate) fn show_this_pc(&mut self, app: &mut App, action: Action) {
        if self.search.open {
            self.close_search(app);
        }
        self.pending_id = self.pending_id.wrapping_add(1).max(1);
        self.loading = false;
        self.close_popups(app);
        let target = this_pc_path();
        let old = self.current.take();
        match action {
            Action::Normal => {
                if let Some(old) = old {
                    if old != target {
                        self.back.push(old);
                        self.forward.clear();
                    }
                }
            }
            Action::Back => {
                if self.back.last().is_some_and(|path| path == &target) {
                    self.back.pop();
                }
                if let Some(old) = old.filter(|path| path != &target) {
                    self.forward.push(old);
                }
            }
            Action::Forward => {
                if self.forward.last().is_some_and(|path| path == &target) {
                    self.forward.pop();
                }
                if let Some(old) = old.filter(|path| path != &target) {
                    self.back.push(old);
                }
            }
            Action::Reload => {}
        }
        self.editing = false;
        self.inline_edit = None;
        self.restore_this_pc(app);
        self.invalidate_thumbnails(true);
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
    fn go_back(&mut self, app: &mut App) {
        if let Some(path) = self.back.last().cloned() {
            self.navigate(app, path, Action::Back);
        }
    }
    fn go_forward(&mut self, app: &mut App) {
        if let Some(path) = self.forward.last().cloned() {
            self.navigate(app, path, Action::Forward);
        }
    }
    fn go_up(&mut self, app: &mut App) {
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
                self.error = Some(format!("{}: {}", path.display(), error));
                app.request_repaint(self.layout.status);
                app.request_repaint(self.layout.top);
            }
        }
    }
    pub(crate) fn clamp_scroll(&mut self) {
        let content = view::content_height(&self.layout, self.active_view_mode(), self.view_len(), self.grid_zoom);
        let viewport_h = view::viewport(&self.layout, self.active_view_mode()).h as i32;
        let max = (content - viewport_h).max(0);
        self.scroll = self.scroll.clamp(0, max);
    }
    fn scroll_by(&mut self, delta: i32, app: &mut App) {
        let before = self.scroll;
        self.scroll = self.scroll.saturating_add(delta);
        self.clamp_scroll();
        if self.scroll != before {
            self.last_click = None;
            self.sync_thumbnails(app);
            app.request_repaint(self.layout.list);
            self.show_scrollbar(app);
        }
    }
    fn scrollbar_geometry(&self) -> Option<view::ScrollbarGeometry> {
        view::scrollbar(
            &self.layout,
            self.active_view_mode(),
            self.view_len(),
            self.grid_zoom,
        )
    }
    pub(crate) fn begin_scrollbar_drag(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        if self.scrollbar_visible_until.is_none() {
            return false;
        }
        let Some(geo) = self.scrollbar_geometry() else {
            return false;
        };
        let hit = Rect::new(
            geo.track.x - 4,
            geo.track.y,
            geo.track.w + 8,
            geo.track.h,
        );
        if !hit.contains(x, y) {
            return false;
        }
        let thumb = geo.thumb_rect(self.scroll);
        let grab_offset = if thumb.contains(x, y) {
            y.round() as i32 - thumb.y
        } else {
            geo.thumb_h / 2
        };
        self.scrollbar_drag = Some(ScrollbarDrag { grab_offset });
        self.apply_scrollbar_drag(app, y, geo);
        true
    }
    fn update_scrollbar_drag(&mut self, app: &mut App, y: f64) {
        let Some(drag) = self.scrollbar_drag else {
            return;
        };
        let Some(geo) = self.scrollbar_geometry() else {
            self.scrollbar_drag = None;
            return;
        };
        let thumb_y = y.round() as i32 - drag.grab_offset;
        let next = geo.scroll_for_thumb_y(thumb_y);
        if next != self.scroll {
            self.scroll = next;
            self.clamp_scroll();
            self.last_click = None;
            self.sync_thumbnails(app);
            app.request_repaint(self.layout.list);
            self.show_scrollbar(app);
        }
    }
    fn apply_scrollbar_drag(&mut self, app: &mut App, y: f64, geo: view::ScrollbarGeometry) {
        let Some(drag) = self.scrollbar_drag else {
            return;
        };
        let thumb_y = y.round() as i32 - drag.grab_offset;
        let next = geo.scroll_for_thumb_y(thumb_y);
        if next != self.scroll {
            self.scroll = next;
            self.clamp_scroll();
            self.last_click = None;
            self.sync_thumbnails(app);
            app.request_repaint(self.layout.list);
            self.show_scrollbar(app);
        }
    }
    pub(crate) fn ensure_visible(&mut self, app: &mut App, index: usize) {
        let before = self.scroll;
        let mode = self.active_view_mode();
        let top = view::item_top(&self.layout, mode, index, self.grid_zoom);
        let bottom = top + view::item_height(&self.layout, mode, index, self.grid_zoom);
        let view_top = self.scroll;
        let viewport_h = view::viewport(&self.layout, mode).h as i32;
        let view_bottom = view_top + viewport_h;
        if top < view_top {
            self.scroll = top;
        } else if bottom > view_bottom {
            self.scroll = bottom - viewport_h;
        }
        self.clamp_scroll();
        if self.scroll != before {
            self.show_scrollbar(app);
        }
    }
    pub(crate) fn selection_changed(&self, app: &mut App) {
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    pub(crate) fn select_single(&mut self, index: usize) {
        self.selected.clear();
        self.selected.insert(index);
        self.anchor = Some(index);
        self.cursor = Some(index);
    }
    pub(crate) fn select_range(&mut self, index: usize) {
        let anchor = self.anchor.unwrap_or(index);
        self.selected.clear();
        let (low, high) = if anchor <= index {
            (anchor, index)
        } else {
            (index, anchor)
        };
        for i in low..=high {
            self.selected.insert(i);
        }
        self.cursor = Some(index);
    }
    pub(crate) fn toggle(&mut self, index: usize) {
        if !self.selected.remove(&index) {
            self.selected.insert(index);
        }
        self.anchor = Some(index);
        self.cursor = Some(index);
    }
    pub(crate) fn open_entry(&mut self, app: &mut App, index: usize) {
        let Some(path) = self.view_path(index) else {
            return;
        };
        let name = self.view_display(index).unwrap_or("?").to_owned();
        if self.view_is_dir(index) {
            self.navigate(app, path, Action::Normal);
        } else if self.picker.as_ref().is_some_and(|picker| picker.save) {
            let len = name.chars().count();
            if let Some(picker) = self.picker.as_mut() {
                picker.name_edit.text = name;
                picker.name_edit.cursor = len;
                picker.name_edit.anchor = None;
                picker.name_focused = false;
            }
            if !self.selected.contains(&index) {
                self.select_single(index);
                self.selection_changed(app);
            }
            self.picker_accept(app);
        } else if let Some(directory) = self.picker.as_ref().map(|picker| picker.directory) {
            if directory {
                self.error = Some(format!("{name}: select a folder"));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
                return;
            }
            if !self.selected.contains(&index) {
                self.select_single(index);
                self.selection_changed(app);
            }
            self.picker_accept(app);
        } else if self.view_broken(index) {
            self.error = Some(format!("{name}: broken symbolic link"));
            app.request_repaint(self.layout.status);
        } else {
            match open_with_default(&path) {
                Ok(_) => {
                    self.error = None;
                    self.set_notice(Some(format!("Opened {name}")));
                }
                Err(error) => {
                    self.error = Some(format!("Cannot open {name}: {error}"));
                    self.set_notice(None);
                }
            }
            app.request_repaint(self.layout.status);
        }
    }
    fn columns_changed(&mut self, app: &mut App) {
        if let Err(error) = view::save_columns_preference(self.layout.columns) {
            self.error = Some(format!("Cannot save column settings: {error}"));
            app.request_repaint(self.layout.status);
        }
        self.last_click = None;
        self.clamp_scroll();
        app.request_repaint(self.layout.list);
        if self.trace {
            eprintln!(
                "rfiles columns size={} type={} modified={}",
                self.layout.columns.size,
                self.layout.columns.kind,
                self.layout.columns.modified
            );
        }
    }
    fn sort_by(&mut self, app: &mut App, key: SortKey) {
        if self.sort == key {
            self.descending = !self.descending;
        } else {
            self.sort = key;
            self.descending = false;
        }
        fs::sort_entries(Arc::<Vec<crate::fs::Entry>>::make_mut(&mut self.entries), self.sort, self.descending);
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.last_click = None;
        self.clamp_scroll();
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
        if self.trace {
            eprintln!(
                "rfiles sort key={} descending={}",
                match key {
                    SortKey::Name => "name",
                    SortKey::Size => "size",
                    SortKey::Type => "type",
                    SortKey::Modified => "modified",
                },
                self.descending
            );
        }
    }
    pub(crate) fn begin_edit(&mut self, app: &mut App) {
        if self.search.open {
            self.close_search(app);
        }
        self.last_click = None;
        self.editing = true;
        self.edit_text = self.current_display.clone();
        app.request_repaint(self.layout.top);
    }
    fn submit_edit(&mut self, app: &mut App) {
        let input = self.edit_text.trim().to_string();
        if input.is_empty() {
            self.editing = false;
            app.request_repaint(self.layout.top);
            return;
        }
        let home = crate::sys::home_dir();
        let raw = if input == "~" {
            home.clone()
        } else if let Some(rest) = input.strip_prefix("~/") {
            home.join(rest)
        } else {
            PathBuf::from(input)
        };
        let path = if raw.is_absolute() {
            raw
        } else {
            self.current
                .as_ref()
                .filter(|path| !is_this_pc_path(path))
                .unwrap_or(&home)
                .join(raw)
        };
        self.editing = false;
        self.navigate(app, path, Action::Normal);
    }
    pub(crate) fn move_cursor(&mut self, index: i32, extend: bool, app: &mut App) {
        let len = self.view_len();
        if len == 0 {
            return;
        }
        let index = index.max(0).min(len as i32 - 1) as usize;
        let extend = extend && self.picker.as_ref().is_none_or(|picker| picker.multiple);
        if extend {
            if self.anchor.is_none() {
                self.anchor = self.cursor.or(Some(index));
            }
            self.select_range(index);
        } else {
            self.select_single(index);
        }
        self.ensure_visible(app, index);
        self.sync_thumbnails(app);
        self.selection_changed(app);
    }
    pub(crate) fn item_at(&self, x: f64, y: f64) -> Option<usize> {
        view::item_at(
            &self.layout,
            self.active_view_mode(),
            x,
            y,
            self.scroll,
            self.view_len(),
            self.grid_zoom,
        )
    }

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
    fn target_name(&self, target: DropTarget) -> Option<&str> {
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
            self.error = None;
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
    fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected
            .iter()
            .filter_map(|index| self.view_path(*index))
            .collect()
    }
    pub(crate) fn set_notice(&mut self, notice: Option<String>) {
        self.notice_deadline = notice.as_ref().map(|_| {
            Instant::now()
                + Duration::from_secs(self.notice_timeout.clamp(
                    crate::view::MIN_NOTICE_TIMEOUT,
                    crate::view::MAX_NOTICE_TIMEOUT,
                ) as u64)
        });
        self.notice = notice;
    }
    pub(crate) fn status_notice(&mut self, app: &mut App, message: &str) {
        self.set_notice(Some(message.to_owned()));
        self.error = None;
        app.request_repaint(self.layout.status);
    }
    pub(crate) fn handle_notice_timeout(&mut self, app: &mut App) {
        if self.notice.is_none() {
            self.notice_deadline = None;
            return;
        }
        let Some(due) = self.notice_deadline else {
            return;
        };
        if Instant::now() >= due {
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        } else {
            self.arm_key_wake(app);
        }
    }
    fn set_clipboard(&mut self, app: &mut App, mode: ClipMode, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            self.status_notice(app, "Nothing selected");
            return;
        }
        let clip = Clipboard { mode, paths };
        if let Err(error) = clipboard::save(&clip) {
            self.error = Some(format!("Clipboard: {error}"));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return;
        }
        #[cfg(feature = "x11")]
        {
            let uris = fs::uri_list(&clip.paths);
            if !uris.is_empty() {
                app.set_clipboard_uri_list(&uris);
            }
        }
        self.clipboard = Some(clip);
        self.status_notice(
            app,
            match mode {
                ClipMode::Copy => "Copied selection",
                ClipMode::Cut => "Cut selection",
            },
        );
        app.request_repaint(self.layout.list);
    }
    pub(crate) fn clipboard_from_selection(&mut self, app: &mut App, mode: ClipMode) {
        if self.this_pc_view() {
            return;
        }
        let paths = self.selected_paths();
        self.set_clipboard(app, mode, paths);
    }
    fn paste_clipboard_into(&mut self, app: &mut App, dir: PathBuf) {
        let clip = clipboard::load().or_else(|| {
            #[cfg(feature = "x11")]
            {
                return app
                    .clipboard_uri_list()
                    .and_then(|bytes| clipboard::from_uri_list(&bytes));
            }
            #[cfg(not(feature = "x11"))]
            {
                None
            }
        });
        let Some(clip) = clip else {
            self.clipboard = None;
            self.status_notice(app, "Clipboard is empty");
            app.request_repaint(self.layout.list);
            return;
        };
        if clip.paths.is_empty() {
            self.clipboard = None;
            self.status_notice(app, "Clipboard is empty");
            app.request_repaint(self.layout.list);
            return;
        }
        let cut = clip.mode == ClipMode::Cut;
        self.clipboard = Some(clip.clone());
        let id = self.queue_task(
            app,
            fs::Task::Transfer {
                paths: clip.paths,
                dest: dir,
                cut,
            },
        );
        if cut {
            self.paste_cut_id = id;
        }
        app.request_repaint(self.layout.list);
    }
    pub(crate) fn paste_clipboard(&mut self, app: &mut App) {
        if self.this_pc_view() {
            return;
        }
        if let Some(dir) = self.current.clone() {
            self.paste_clipboard_into(app, dir);
        }
    }
    pub(crate) fn rename_selection(&mut self, app: &mut App) {
        if self.this_pc_view() {
            return;
        }
        let paths = self.selected_paths();
        if paths.len() != 1 {
            self.status_notice(app, "Select one item to rename");
            return;
        }
        self.start_inline_rename(app, paths[0].clone());
    }
    fn start_inline_rename(&mut self, app: &mut App, from: PathBuf) {
        let name = from
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(row) = (0..self.view_len())
            .find(|row| self.view_path(*row).as_deref() == Some(from.as_path()))
        {
            self.select_single(row);
            self.ensure_visible(app, row);
        }
        let len = name.chars().count();
        self.inline_edit = Some(InlineEdit {
            path: from,
            text: name,
            cursor: len,
            anchor: Some(0),
            selecting: false,
        });
        self.error = None;
        self.set_notice(None);
        self.last_click = None;
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    fn submit_inline_edit(&mut self, app: &mut App) -> bool {
        let Some(edit) = self.inline_edit.as_ref() else {
            return true;
        };
        let from = edit.path.clone();
        let text = edit.text.trim().to_string();
        if text.is_empty()
            || text == "."
            || text == ".."
            || text.contains('/')
            || text.contains('\0')
        {
            self.error = Some("Invalid name".into());
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return false;
        }
        let old = from
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if text == old {
            self.inline_edit = None;
            self.error = None;
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
            return true;
        }
        let Some(parent) = from.parent().map(Path::to_path_buf) else {
            self.error = Some("Invalid source path".into());
            app.request_repaint(self.layout.status);
            return false;
        };
        self.inline_edit = None;
        self.error = None;
        app.set_text_cursor(false);
        let task = fs::Task::Rename {
            from,
            to: parent.join(&text),
        };
        self.spawn_task(app, task);
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
        true
    }
    fn handle_inline_edit_key(
        &mut self,
        app: &mut App,
        code: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) {
        match code {
            1 => {
                self.inline_edit = None;
                self.error = None;
                app.set_text_cursor(false);
            }
            28 | 96 => {
                self.submit_inline_edit(app);
            }
            14 => {
                if let Some(edit) = self.inline_edit.as_mut() {
                    inline_backspace(edit);
                }
            }
            111 if !ctrl && !alt => {
                if let Some(edit) = self.inline_edit.as_mut() {
                    inline_delete_forward(edit);
                }
            }
            105 | 106 if !alt => {
                let delta = if code == 105 { -1 } else { 1 };
                if let Some(edit) = self.inline_edit.as_mut() {
                    if ctrl {
                        inline_move_word(edit, delta, shift);
                    } else {
                        inline_move_cursor(edit, delta as isize, shift);
                    }
                }
            }
            102 | 107 if !alt => {
                if let Some(edit) = self.inline_edit.as_mut() {
                    let len = edit.text.chars().count();
                    inline_move_to(edit, if code == 102 { 0 } else { len }, shift);
                }
            }
            22 if ctrl => {
                if let Some(edit) = self.inline_edit.as_mut() {
                    edit.text.clear();
                    edit.cursor = 0;
                    edit.anchor = None;
                }
            }
            30 if ctrl => {
                if let Some(edit) = self.inline_edit.as_mut() {
                    let len = edit.text.chars().count();
                    edit.anchor = Some(0);
                    edit.cursor = len;
                }
            }
            _ if !ctrl && !alt => {
                if let Some(ch) = self.text_char(code, shift) {
                    if let Some(edit) = self.inline_edit.as_mut() {
                        inline_insert_char(edit, ch);
                    }
                }
            }
            _ => {}
        }
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    pub(crate) fn inline_edit_at(&self, index: usize) -> Option<(String, usize, Option<usize>)> {
        let edit = self.inline_edit.as_ref()?;
        (self.view_path(index).as_deref() == Some(edit.path.as_path())).then(|| {
            (edit.text.clone(), edit.cursor, edit.anchor)
        })
    }
    pub(crate) fn inline_edit_rect(&self) -> Option<rgui_core::Rect> {
        let edit = self.inline_edit.as_ref()?;
        let row = (0..self.view_len())
            .find(|row| self.view_path(*row).as_deref() == Some(edit.path.as_path()))?;
        let scale = self.scale.max(1);
        let content_width = if self.view_mode == ViewMode::Grid {
            self.fonts
                .small
                .measure(&edit.text)
                .0
                .div_ceil(scale) as i32
                + 1
        } else {
            0
        };
        Some(view::inline_edit_rect(
            &self.layout,
            self.view_mode,
            row,
            self.scroll,
            self.grid_zoom,
            content_width,
        ))
    }
    fn inline_char_at(&self, x: f64) -> Option<usize> {
        let edit = self.inline_edit.as_ref()?;
        let rect = self.inline_edit_rect()?;
        let scale = self.scale.max(1);
        let font = if self.view_mode == ViewMode::Grid {
            self.fonts.small
        } else {
            self.fonts.body
        };
        let measure = |text: &str| font.measure(text).0.div_ceil(scale) as i32;
        let max_w = (rect.w as i32 - 10).max(0);
        let (first, last) = view::inline_text_window(
            &edit.text,
            edit.cursor,
            max_w,
            &measure,
            1,
        );
        let visible_w = measure(&edit.text[view::char_byte_index(&edit.text, first)
            ..view::char_byte_index(&edit.text, last)]);
        let draw_x = if self.view_mode == ViewMode::Grid {
            rect.x + ((rect.w as i32 - (visible_w + 1)) / 2).max(5)
        } else {
            rect.x + 5
        };
        let offset = (x.round() as i32 - draw_x).max(0);
        let start = view::char_byte_index(&edit.text, first);
        let mut best_index = first;
        let mut best_distance = i32::MAX;
        for index in first..=last {
            let end = view::char_byte_index(&edit.text, index);
            let width = measure(&edit.text[start..end]);
            let distance = (offset - width).abs();
            if distance < best_distance {
                best_distance = distance;
                best_index = index;
            }
        }
        Some(best_index)
    }
    fn begin_inline_selection(&mut self, app: &mut App, x: f64, extend: bool) {
        let Some(index) = self.inline_char_at(x) else {
            return;
        };
        if let Some(edit) = self.inline_edit.as_mut() {
            if extend {
                if edit.anchor.is_none() {
                    edit.anchor = Some(edit.cursor);
                }
            } else {
                edit.anchor = Some(index);
            }
            edit.cursor = index;
            edit.selecting = true;
        }
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    fn update_inline_selection(&mut self, app: &mut App, x: f64) {
        if let Some(index) = self.inline_char_at(x) {
            if let Some(edit) = self.inline_edit.as_mut() {
                edit.cursor = index;
            }
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
        }
    }
    pub(crate) fn new_folder_name(dir: &std::path::Path) -> String {
        for index in 1.. {
            let name = if index == 1 {
                "New Folder".to_string()
            } else {
                format!("New Folder {index}")
            };
            if std::fs::symlink_metadata(dir.join(&name)).is_err() {
                return name;
            }
        }
        unreachable!()
    }
    pub(crate) fn trash_selection(&mut self, app: &mut App) {
        if self.this_pc_view() {
            return;
        }
        let paths = self.selected_paths();
        if paths.is_empty() {
            self.status_notice(app, "Nothing selected");
            return;
        }
        if self.current.as_deref().is_some_and(fs::is_in_trash) {
            self.confirm_permanent_delete(app, paths);
            return;
        }
        self.confirm_move_to_trash(app, paths);
    }
    fn permanent_delete_selection(&mut self, app: &mut App) {
        if self.this_pc_view() {
            return;
        }
        let paths = self.selected_paths();
        if paths.is_empty() {
            self.status_notice(app, "Nothing selected");
            return;
        }
        self.confirm_permanent_delete(app, paths);
    }
    fn confirm_move_to_trash(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        self.confirm_action(app, paths, crate::confirm::ConfirmOperation::MoveToTrash);
    }
    fn confirm_permanent_delete(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        self.confirm_action(app, paths, crate::confirm::ConfirmOperation::DeletePermanently);
    }
    fn confirm_action(
        &mut self,
        app: &mut App,
        paths: Vec<PathBuf>,
        operation: crate::confirm::ConfirmOperation,
    ) {
        if self.pending_confirm.is_some() {
            return;
        }
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.error = Some("Could not create confirmation wake channel".into());
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return;
        };
        match crate::confirm::spawn_confirm_window(
            operation,
            paths.clone(),
            self.layout.width.max(1) as u32,
            self.layout.height.max(1) as u32,
            self.confirm_sender.clone(),
            wake,
        ) {
            Ok(()) => {
                self.pending_confirm =
                    Some(crate::confirm::PendingConfirm { paths, operation });
                // The confirmation child owns keyboard focus, so the parent
                // will not receive the Delete/Shift key release. Drop any
                // pending repeat now instead of replaying Delete afterwards.
                self.held_key = None;
                self.space_down = false;
                self.space_previewed = false;
                self.space_release_due = None;
                self.arm_key_wake(app);
                self.error = None;
                self.set_notice(Some("Waiting for confirmation...".into()));
            }
            Err(error) => {
                self.error = Some(format!("Cannot open confirmation window: {error}"));
                self.set_notice(None);
            }
        }
        app.request_repaint(self.layout.status);
    }
    pub(crate) fn handle_confirm_result(
        &mut self,
        app: &mut App,
        result: crate::confirm::ConfirmResult,
    ) {
        let Some(pending) = self.pending_confirm.take() else {
            return;
        };
        if result.confirmed && !pending.paths.is_empty() {
            let task = match pending.operation {
                crate::confirm::ConfirmOperation::MoveToTrash => {
                    fs::Task::Trash { paths: pending.paths }
                }
                crate::confirm::ConfirmOperation::DeletePermanently => {
                    fs::Task::DeletePermanent { paths: pending.paths }
                }
            };
            self.spawn_task(app, task);
        } else {
            self.error = None;
            self.set_notice(Some(
                match pending.operation {
                    crate::confirm::ConfirmOperation::MoveToTrash => "Move to Trash cancelled",
                    crate::confirm::ConfirmOperation::DeletePermanently => {
                        "Permanent deletion cancelled"
                    }
                }
                .into(),
            ));
            app.request_repaint(self.layout.status);
        }
    }
    fn new_folder_dialog(&mut self, app: &mut App) {
        if self.this_pc_view() {
            return;
        }
        let Some(dir) = self.current.clone() else {
            return;
        };
        if self.search.open {
            self.close_search(app);
        }
        let name = Self::new_folder_name(&dir);
        let target = dir.join(&name);
        let task = fs::Task::NewFolder {
            dir: dir.clone(),
            name,
        };
        if self.queue_task(app, task).is_some() {
            self.pending_inline_edit = Some(target);
        }
    }
    fn open_new_window(&mut self, app: &mut App) {
        let dir = self.current.clone();
        self.open_new_window_at(app, dir.as_deref());
    }
    fn open_new_window_at(&mut self, app: &mut App, dir: Option<&Path>) {
        let executable = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("rfiles"));
        let mut command = Command::new(executable);
        if let Some(dir) = dir {
            if is_this_pc_path(dir) {
                command.arg("--this-pc");
            } else {
                command.arg(dir);
            }
        }
        match crate::default_apps::spawn_reaped(command) {
            Ok(_) => self.status_notice(app, "Opened new window"),
            Err(error) => {
                self.error = Some(format!("Cannot open new window: {error}"));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
            }
        }
    }
    fn build_ghost(&self, drag: &DragState, rect: Rect) -> GhostIcon {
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
    fn update_ghost(&mut self, app: &mut App, x: f64, y: f64) {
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
    fn begin_external_drag(&mut self, app: &mut App, drag: DragState) {
        self.clear_ghost(app);
        if drag.active {
            let data = fs::uri_list(&drag.paths);
            if data.is_empty() {
                self.error = Some("Cannot export selection".into());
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
                    self.error = None;
                    self.exported = Some(drag.paths.clone());
                } else {
                    self.error = Some("Drag and drop unavailable".into());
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
    pub(crate) fn handle_drag_enter(&mut self, app: &mut App, x: f64, y: f64, accepts: bool) {
        if self.trace {
            eprintln!("rfiles dnd enter x={x:.1} y={y:.1} accepts={accepts}");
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
        if self.dialog.is_some() || self.menu.is_some() || self.settings.is_some() {
            self.set_notice(Some("Drop ignored while a dialog is open".into()));
            self.error = None;
            app.finish_drop(false);
            self.request_drag_repaint(app);
            return;
        }
        let paths = fs::parse_uri_list(text.as_bytes());
        if paths.is_empty() {
            self.error = Some("Unsupported drop data".into());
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
            self.error = None;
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
    pub(crate) fn handle_right_click(&mut self, app: &mut App, x: f64, y: f64) {
        if self.preview.is_some() {
            self.close_quick_preview(app);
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
            self.error = None;
            app.set_text_cursor(false);
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
            return;
        }
        self.menu = None;
        self.open_context_menu(app, x, y);
    }
    pub(crate) fn handle_pointer_move(&mut self, app: &mut App, x: f64, y: f64, ctrl: bool) {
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
    fn prepare_menu_submenu(&mut self, index: usize) {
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
    fn handle_menu_click(&mut self, app: &mut App, x: f64, y: f64) {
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
    fn handle_dialog_click(&mut self, app: &mut App, x: f64, y: f64) {
        let Some(dialog) = self.dialog.as_ref() else {
            return;
        };
        let rect = dialog_rect(&self.layout, dialog);
        let (cancel, ok) = dialog_buttons(&self.layout, dialog);
        if matches!(dialog.kind, DialogKind::AppChooser { .. }) {
            if !rect.contains(x, y) || cancel.contains(x, y) {
                self.dialog = None;
                self.sync_overlay(app);
                return;
            }
            let list = app_chooser_list_rect(&self.layout, dialog);
            if list.contains(x, y) {
                let scroll = match &dialog.kind {
                    DialogKind::AppChooser { scroll, .. } => *scroll,
                    _ => 0,
                };
                let row = ((y as i32 - list.y + scroll) / APP_CHOOSER_ROW_H).max(0) as usize;
                let choice = match &dialog.kind {
                    DialogKind::AppChooser { apps, .. } => apps.get(row).cloned(),
                    _ => None,
                };
                let paths = match &dialog.kind {
                    DialogKind::AppChooser { paths, .. } => paths.clone(),
                    _ => Vec::new(),
                };
                if let Some((id, _name)) = choice {
                    self.dialog = None;
                    self.sync_overlay(app);
                    match self.default_apps.launch(&id, &paths) {
                        Ok(name) => {
                            self.error = None;
                            self.set_notice(Some(format!("Opened with {name}")));
                        }
                        Err(error) => {
                            self.error = Some(error);
                            self.set_notice(None);
                        }
                    }
                    app.request_repaint(self.layout.status);
                }
            }
            return;
        }
        let is_properties = matches!(dialog.kind, DialogKind::Properties);
        if ok.contains(x, y) {
            if is_properties {
                self.dialog = None;
                self.sync_overlay(app);
            } else {
                self.submit_dialog(app);
            }
        } else if cancel.contains(x, y) || (is_properties && !rect.contains(x, y)) {
            self.dialog = None;
            self.sync_overlay(app);
        }
    }
    fn handle_menu_key(&mut self, app: &mut App, code: u32) {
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
    fn handle_dialog_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        let Some(dialog) = self.dialog.as_ref() else {
            return;
        };
        if matches!(dialog.kind, DialogKind::AppChooser { .. }) {
            if code == 1 {
                self.dialog = None;
                self.sync_overlay(app);
                return;
            }
            let step = match code {
                103 => -APP_CHOOSER_ROW_H,
                108 => APP_CHOOSER_ROW_H,
                104 => -APP_CHOOSER_ROW_H * 6,
                109 => APP_CHOOSER_ROW_H * 6,
                _ => 0,
            };
            if step != 0 {
                let count = match &dialog.kind {
                    DialogKind::AppChooser { apps, .. } => apps.len(),
                    _ => 0,
                };
                let max = app_chooser_max_scroll(&self.layout, dialog, count);
                let scroll = match &dialog.kind {
                    DialogKind::AppChooser { scroll, .. } => *scroll,
                    _ => 0,
                };
                let next = (scroll + step).clamp(0, max);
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
        if matches!(dialog.kind, DialogKind::Properties) {
            if code == 1 || code == 28 || code == 96 {
                self.dialog = None;
                self.sync_overlay(app);
            }
            return;
        }
        if matches!(dialog.kind, DialogKind::ConfirmUndo) {
            if code == 1 {
                self.dialog = None;
                self.sync_overlay(app);
            } else if code == 28 || code == 96 {
                self.submit_dialog(app);
            }
            return;
        }
        match code {
            1 => {
                self.dialog = None;
                self.sync_overlay(app);
            }
            28 | 96 => self.submit_dialog(app),
            14 => {
                if let Some(dialog) = self.dialog.as_mut() {
                    dialog.text.pop();
                }
                self.sync_overlay(app);
            }
            22 if ctrl => {
                if let Some(dialog) = self.dialog.as_mut() {
                    dialog.text.clear();
                }
                self.sync_overlay(app);
            }
            _ if !ctrl && !alt => {
                if let Some(ch) = self.text_char(code, shift) {
                    if let Some(dialog) = self.dialog.as_mut() {
                        dialog.text.push(ch);
                    }
                    self.sync_overlay(app);
                }
            }
            _ => {}
        }
    }
    pub(crate) fn handle_click(
        &mut self,
        app: &mut App,
        serial: u32,
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
    ) {
        self.drag = None;
        self.clear_ghost(app);
        self.cancel_marquee(app);
        if self.sidebar_focus.take().is_some() {
            app.request_repaint(self.layout.sidebar);
        }
        if self.preview.is_some() {
            self.close_quick_preview(app);
            return;
        }
        if self.settings.is_some() {
            self.handle_settings_click(app, x, y);
            return;
        }
        if self.dialog.is_some() {
            self.handle_dialog_click(app, x, y);
            return;
        }
        if self.menu.is_some() {
            self.handle_menu_click(app, x, y);
            return;
        }
        if self.search.open && self.search.universal {
            self.handle_universal_click(app, x, y);
            return;
        }
        if self.handle_picker_click(app, x, y) {
            return;
        }
        if self.inline_edit.is_some() {
            let inside = self
                .inline_edit_rect()
                .is_some_and(|rect| rect.contains(x, y));
            if inside {
                self.begin_inline_selection(app, x, shift);
                return;
            }
            if !self.submit_inline_edit(app) {
                return;
            }
        }
        if self.begin_scrollbar_drag(app, x, y) {
            return;
        }
        let single_picker = self.picker.as_ref().is_some_and(|picker| !picker.multiple);
        let (ctrl, shift) = if single_picker { (false, false) } else { (ctrl, shift) };
        if self.editing && !self.layout.path_rect().contains(x, y) {
            self.editing = false;
            app.request_repaint(self.layout.top);
        }
        if !self.window_bar.is_native() {
            use crate::titlebar::TitlebarAction;
            for action in self.titlebar.controls.clone() {
                let rect = self.titlebar.control_rect(&self.layout, action);
                if !rect.contains(x, y) {
                    continue;
                }
                match action {
                    TitlebarAction::Minimize => app.minimize(),
                    TitlebarAction::Maximize => app.toggle_maximize(),
                    TitlebarAction::Close => {
                        if self.picker.is_some() {
                            self.picker_cancel(app);
                        } else {
                            app.close();
                        }
                    }
                }
                return;
            }
        }
        if self.handle_tab_click(app, x, y) {
            return;
        }
        if self.handle_search_click(app, x, y) {
            return;
        }
        if self.layout.settings_rect().contains(x, y) {
            self.open_settings(app);
            return;
        }
        if self.layout.path_rect().contains(x, y) {
            if self.editing {
                return;
            }
            if self.this_pc_view() {
                return;
            }
            let target = self
                .path_hits
                .iter()
                .find(|(rect, _)| rect.contains(x, y))
                .map(|(_, path)| path.clone());
            match target {
                Some(path) if self.current.as_ref() != Some(&path) => {
                    self.navigate(app, path, Action::Normal);
                }
                _ => self.begin_edit(app),
            }
            return;
        }
        if self.layout.back_rect().contains(x, y) {
            self.go_back(app);
            return;
        }
        if self.layout.forward_rect().contains(x, y) {
            self.go_forward(app);
            return;
        }
        if self.layout.up_rect().contains(x, y) {
            self.go_up(app);
            return;
        }
        if self.layout.refresh_rect().contains(x, y) {
            self.refresh_path(app);
            return;
        }
        if self.handle_this_pc_section_click(app, x, y) {
            return;
        }
        if let Some(row) = self.item_at(x, y) {
            if self.try_open_space_click_preview(app, row) {
                return;
            }
            let now = Instant::now();
            let double = !ctrl
                && !shift
                && self.last_click.is_some_and(|(then, last, lx, ly)| {
                    last == row
                        && now.duration_since(then) < Duration::from_millis(350)
                        && (x - lx).abs() <= 6.0
                        && (y - ly).abs() <= 6.0
                });
            self.last_click = if double { None } else { Some((now, row, x, y)) };
            let mut collapse = None;
            if double {
                self.select_single(row);
                self.selection_changed(app);
                self.open_entry(app, row);
            } else if ctrl {
                self.toggle(row);
                self.selection_changed(app);
            } else if shift {
                self.select_range(row);
                self.ensure_visible(app, row);
                self.selection_changed(app);
            } else if self.selected.contains(&row) {
                collapse = Some(row);
            } else {
                self.select_single(row);
                self.selection_changed(app);
            }
            if !double {
                let paths: Vec<PathBuf> = self
                    .selected
                    .iter()
                    .filter_map(|index| self.view_path(*index))
                    .collect();
                if !self.this_pc_view() && !paths.is_empty() && self.picker.is_none() {
                    self.drag = Some(DragState {
                        paths,
                        primary_row: row,
                        serial,
                        start: (x, y),
                        active: false,
                        target: None,
                        copy: ctrl,
                        collapse,
                    });
                }
            }
            return;
        }
        if self.active_view_mode() == ViewMode::List && self.layout.header.contains(x, y) {
            if self.search.open {
                return;
            }
            if let Some(key) = self.layout.header_sort_key(x) {
                self.sort_by(app, key);
            }
            return;
        }
        if self.layout.sidebar.contains(x, y) {
            if let Some(index) = self
                .places
                .iter()
                .enumerate()
                .find(|(i, _)| self.layout.place_visible(*i) && self.layout.side_item_rect(*i).contains(x, y))
                .map(|(i, _)| i)
            {
                if self.layout.side_disclosure_rect(index).contains(x, y) {
                    match self.places[index].kind {
                        crate::fs::PlaceKind::Home if !self.home_children.is_empty() => {
                            self.toggle_home(app);
                            return;
                        }
                        crate::fs::PlaceKind::ThisPc if !self.partitions.is_empty() => {
                            self.toggle_disks(app);
                            return;
                        }
                        _ => {}
                    }
                }
                let path = if self.places[index].kind == crate::fs::PlaceKind::ThisPc {
                    this_pc_path()
                } else {
                    self.places[index].path.clone()
                };
                self.navigate(app, path, Action::Normal);
            }
            return;
        }
        if self.begin_marquee(app, x, y, ctrl, shift) {
            return;
        }
        if view::viewport(&self.layout, self.active_view_mode()).contains(x, y) && !self.selected.is_empty() {
            self.selected.clear();
            self.anchor = None;
            self.cursor = None;
            self.selection_changed(app);
        }
    }
    pub(crate) fn text_char(&self, code: u32, shift: bool) -> Option<char> {
        evdev_char(code, shift, self.caps_lock)
    }
    fn current_place_index(&self) -> Option<usize> {
        if self.this_pc_view() {
            self.places.iter().position(|place| place.kind == crate::fs::PlaceKind::ThisPc)
        } else {
            let current = self.current.as_ref()?;
            self.places.iter().position(|place| &place.path == current)
        }
    }
    fn ensure_sidebar_focus_visible(&mut self, app: &mut App, index: usize) {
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
    fn focus_sidebar(&mut self, app: &mut App) {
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
    fn handle_sidebar_key(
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
    pub(crate) fn handle_key_event(
        &mut self,
        app: &mut App,
        code: u32,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
        caps: bool,
    ) {
        self.caps_lock = caps;
        if code == 57 && self.handle_space_key_event(app, pressed, ctrl, shift, alt) {
            return;
        }
        if pressed {
            self.handle_key(app, code, ctrl, shift, alt);
            if self.key_repeatable(code, ctrl) {
                let next_due = Instant::now()
                    + Duration::from_millis(crate::key_repeat::REPEAT_DELAY_MS);
                self.held_key = Some(HeldKey {
                    code,
                    ctrl,
                    shift,
                    alt,
                    next_due,
                });
                self.arm_key_wake(app);
            } else if self.held_key.is_some_and(|held| held.code == code) {
                self.held_key = None;
                self.arm_key_wake(app);
            }
        } else if self.held_key.is_some_and(|held| held.code == code) {
            self.held_key = None;
            self.arm_key_wake(app);
        }
    }
    fn key_repeatable(&self, code: u32, ctrl: bool) -> bool {
        // Creating a window or folder is a one-shot action, even if the key
        // remains held (or its release is lost when the new window takes focus).
        // Delete is one-shot too: its confirmation window takes keyboard focus.
        !(ctrl && code == 49)
            && !matches!(code, 1 | 29 | 42 | 54 | 56 | 97 | 100 | 111 | 125 | 126)
    }
    pub(crate) fn arm_key_wake(&self, app: &mut App) {
        let mut deadline = self.held_key.map(|held| held.next_due);
        if let Some(due) = self.notice_deadline {
            deadline = Some(deadline.map_or(due, |current| current.min(due)));
        }
        if let Some(due) = self.space_release_due {
            deadline = Some(deadline.map_or(due, |current| current.min(due)));
        }
        if let Some(due) = self.scrollbar_visible_until {
            deadline = Some(deadline.map_or(due, |current| current.min(due)));
        }
        if let Some(gesture) = &self.touch {
            if !gesture.long_pressed
                && !gesture.scrolling
                && !gesture.activated
                && self.menu.is_none()
                && self.dialog.is_none()
                && self.settings.is_none()
            {
                let touch_deadline = gesture.started + Duration::from_millis(600);
                deadline = Some(deadline.map_or(touch_deadline, |due| due.min(touch_deadline)));
            }
        }
        app.set_wake_deadline(deadline);
    }
    fn show_scrollbar(&mut self, app: &mut App) {
        let now = Instant::now();
        let was_visible = self
            .scrollbar_visible_until
            .is_some_and(|deadline| deadline > now);
        self.scrollbar_visible_until = Some(now + Duration::from_millis(1200));
        if !was_visible {
            app.request_repaint(self.layout.list);
        }
        self.arm_key_wake(app);
    }

    pub(crate) fn handle_scrollbar_timeout(&mut self, app: &mut App) {
        let Some(deadline) = self.scrollbar_visible_until else {
            return;
        };
        let now = Instant::now();
        if self.scrollbar_drag.is_some() {
            self.scrollbar_visible_until = Some(now + Duration::from_millis(1200));
            self.arm_key_wake(app);
            return;
        }
        if now >= deadline {
            self.scrollbar_visible_until = None;
            self.arm_key_wake(app);
            app.request_repaint(self.layout.list);
        } else {
            self.arm_key_wake(app);
        }
    }

    pub(crate) fn handle_key_repeat_timeout(&mut self, app: &mut App) {
        if self.pending_confirm.is_some() {
            return;
        }
        let Some(held) = self.held_key else {
            return;
        };
        let now = Instant::now();
        if held.next_due > now {
            self.arm_key_wake(app);
            return;
        }
        self.handle_key(app, held.code, held.ctrl, held.shift, held.alt);
        if let Some(current) = self.held_key.as_mut() {
            if current.code == held.code {
                let rate = self.key_repeat_rate.max(1) as u64;
                current.next_due = Instant::now() + Duration::from_millis((1000 / rate).max(1));
            }
        }
        self.arm_key_wake(app);
    }
    pub(crate) fn handle_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        if self.preview.is_some() && self.handle_preview_key(app, code) {
            return;
        }
        if self.vim.command.is_some() {
            self.handle_vim_command_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.settings.is_some() {
            self.handle_settings_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.dialog.is_some() {
            self.handle_dialog_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.menu.is_some() {
            self.handle_menu_key(app, code);
            return;
        }
        if self.search.open && self.search.universal {
            self.handle_universal_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.picker.as_ref().is_some_and(|picker| picker.save && picker.name_focused)
            && self.handle_picker_name_key(app, code, ctrl, shift, alt)
        {
            return;
        }
        if self.inline_edit.is_some() {
            self.handle_inline_edit_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.picker.is_some() && !ctrl && !alt && code == 1 {
            self.picker_cancel(app);
            return;
        }
        if self.picker.is_some() {
            let blocked = (ctrl && !alt && matches!(code, 20 | 17 | 49 | 46 | 45 | 47 | 44 | 21))
                || (!ctrl && !alt && matches!(code, 60 | 111 | 139))
                || (shift && !ctrl && code == 68);
            if blocked {
                return;
            }
        }
        if ctrl && !alt {
            match code {
                20 => { self.add_tab(app); return; } // Ctrl+T
                17 => { self.close_tab(app, self.active_tab); return; } // Ctrl+W
                15 => { self.cycle_tab(app, shift); return; } // Ctrl+Tab
                _ => {}
            }
        }
        if ctrl && !alt && code == 33 {
            self.open_search(app); // Ctrl+F
            return;
        }
        if ctrl && !shift && !alt && code == 25 {
            self.open_universal_search(app); // Ctrl+P
            return;
        }
        if self.search.open && !self.editing {
            self.handle_search_key(app, code, ctrl, shift, alt);
            return;
        }
        if self.editing {
            self.handle_edit_key(app, code, ctrl, shift, alt);
            return;
        }
        if ctrl && !shift && !alt && code == 49 && self.picker.is_none() {
            self.focus_sidebar(app);
            return;
        }
        if self.sidebar_focus.is_some() && self.handle_sidebar_key(app, code, ctrl, shift, alt) {
            return;
        }
        if self.vim.enabled && self.picker.is_none() {
            if ctrl && !shift && !alt && (code == 22 || code == 32) {
                self.vim.cancel();
                let mode = self.active_view_mode();
                let step = view::half_page_step(&self.layout, mode, self.grid_zoom);
                let len = self.view_len();
                if len > 0 {
                    let last = len.saturating_sub(1) as i32;
                    let current = self.cursor.unwrap_or(0) as i32;
                    let next = if code == 22 {
                        current.saturating_sub(step)
                    } else {
                        current.saturating_add(step)
                    }
                    .clamp(0, last);
                    let extend = self.vim.mode != crate::vim::Mode::Normal;
                    self.move_cursor(next, extend, app);
                }
                app.request_repaint(self.layout.status);
                return;
            }
            // Classic shortcuts remain available in the hybrid profile.
            let classic = crate::vim::conventional_key(code, ctrl, alt);
            if classic || ctrl || alt {
                if code == 1 && !ctrl && !alt {
                    self.vim.mode = crate::vim::Mode::Normal;
                    app.request_repaint(self.layout.status);
                }
                self.vim.cancel();
            } else {
                let action = self.vim.feed(code, ctrl, shift, alt);
                if let Some(action) = action {
                    self.handle_vim_action(app, action);
                    app.request_repaint(self.layout.status);
                    return;
                }
                // Unknown plain keys and incomplete sequences do not trigger
                // conventional navigation while Vim is active.
                app.request_repaint(self.layout.status);
                return;
            }
        }
        if ctrl && code == 38 {
            self.begin_edit(app); // Ctrl+L
            return;
        }
        if ctrl && code == 35 {
            let show = !self.show_hidden; // Ctrl+H
            self.apply_show_hidden(app, show);
            return;
        }
        if ctrl && code == 30 {
            if self.picker.as_ref().is_some_and(|picker| !picker.multiple) {
                return;
            }
            self.selected.clear(); // Ctrl+A
            for i in 0..self.view_len() {
                self.selected.insert(i);
            }
            self.cursor = (self.view_len() > 0).then_some(0);
            self.anchor = self.cursor;
            self.selection_changed(app);
            return;
        }
        if ctrl && !shift && code == 46 {
            self.clipboard_from_selection(app, ClipMode::Copy); // Ctrl+C
            return;
        }
        if ctrl && !shift && code == 45 {
            self.clipboard_from_selection(app, ClipMode::Cut); // Ctrl+X
            return;
        }
        if ctrl && !shift && code == 47 {
            self.paste_clipboard(app); // Ctrl+V
            return;
        }
        if ctrl && shift && code == 49 {
            self.new_folder_dialog(app); // Ctrl+Shift+N
            return;
        }
        if ctrl && code == 44 && !alt {
            self.apply_history(
                app,
                if shift {
                    HistoryDirection::Redo
                } else {
                    HistoryDirection::Undo
                },
            ); // Ctrl+Z / Ctrl+Shift+Z
            return;
        }
        if ctrl && !shift && code == 21 && !alt {
            self.apply_history(app, HistoryDirection::Redo); // Ctrl+Y
            return;
        }
        if code == 60 && !ctrl && !alt {
            self.rename_selection(app); // F2
            return;
        }
        if code == 111 && !ctrl && !alt {
            if shift {
                self.permanent_delete_selection(app); // Shift+Delete
            } else {
                self.trash_selection(app); // Delete
            }
            return;
        }
        if (code == 14 && !ctrl && !alt) || (alt && code == 103) {
            self.go_up(app); // Backspace / Alt+Up
            return;
        }
        if alt && code == 105 {
            self.go_back(app); // Alt+Left
            return;
        }
        if alt && code == 106 {
            self.go_forward(app); // Alt+Right
            return;
        }
        if (code == 68 && shift) || code == 139 {
            let mode = self.active_view_mode();
            let viewport = view::viewport(&self.layout, mode);
            let x = viewport.x as f64 + 24.0;
            let y = if let Some(index) = self.cursor {
                let rect = view::item_rect(&self.layout, mode, index, self.scroll, self.grid_zoom);
                rect.y as f64 + (rect.h as f64 * 0.5)
            } else {
                viewport.y as f64 + 120.0
            };
            self.open_context_menu(app, x, y);
            return;
        }
        if ctrl || alt {
            return;
        }
        let mode = self.active_view_mode();
        let page = view::page_step(&self.layout, mode, self.grid_zoom);
        let current = self.cursor.unwrap_or(0) as i32;
        let last = self.view_len().saturating_sub(1) as i32;
        // Classic movement must still extend an active Vim visual range.
        let extend = shift
            || (self.vim.enabled && self.vim.mode != crate::vim::Mode::Normal);
        match code {
            1 => {
                if !self.selected.is_empty() {
                    self.selected.clear();
                    self.anchor = None;
                    self.cursor = None;
                    self.selection_changed(app);
                }
            }
            28 | 96 => {
                if let Some(index) = self.cursor.or_else(|| self.selected.iter().next().copied()) {
                    self.open_entry(app, index);
                }
            }
            63 => self.refresh_path(app), // F5
            103 | 108 | 105 | 106 if matches!(mode, ViewMode::Grid | ViewMode::ThisPc) => {
                if let Some(next) = view::grid_move(
                    &self.layout,
                    mode,
                    self.cursor.unwrap_or(0),
                    code,
                    self.view_len(),
                    self.grid_zoom,
                ) {
                    self.move_cursor(next as i32, extend, app);
                }
            }
            103 => self.move_cursor(current.saturating_sub(1), extend, app),
            108 => self.move_cursor(current.saturating_add(1), extend, app),
            105 => self.move_cursor(current.saturating_sub(1), extend, app),
            106 => self.move_cursor(current.saturating_add(1), extend, app),
            104 => self.move_cursor(current.saturating_sub(page), extend, app),
            109 => self.move_cursor(current.saturating_add(page), extend, app),
            102 => self.move_cursor(0, extend, app),
            107 => self.move_cursor(last, extend, app),
            57 => {
                if let Some(index) = self.cursor {
                    self.toggle(index);
                    self.selection_changed(app);
                }
            }
            _ => {}
        }
    }
    fn handle_vim_action(&mut self, app: &mut App, action: crate::vim::Action) {
        use crate::vim::Action as V;
        match action {
            V::Move(key, count) => {
                let mode = self.active_view_mode();
                if key == 35 && mode == ViewMode::List {
                    self.go_up(app);
                    return;
                }
                if key == 38 && mode == ViewMode::List {
                    if let Some(index) = self.cursor { self.open_entry(app, index); }
                    return;
                }
                let cols = match mode {
                    ViewMode::Grid => view::grid_columns(
                        view::viewport(&self.layout, mode), self.grid_zoom,
                    ),
                    ViewMode::ThisPc => view::this_pc_columns(
                        view::viewport(&self.layout, mode), self.grid_zoom,
                    ),
                    ViewMode::List => 1,
                };
                if let Some(index) = crate::vim::destination(
                    mode, self.cursor.unwrap_or(0), self.view_len(), cols, key, count,
                ) {
                    self.move_cursor(index.min(i32::MAX as usize) as i32, self.vim.mode != crate::vim::Mode::Normal, app);
                }
            }
            V::First => self.move_cursor(0, self.vim.mode != crate::vim::Mode::Normal, app),
            V::Last(Some(n)) => self.move_cursor(
                n.saturating_sub(1).min(i32::MAX as usize) as i32,
                self.vim.mode != crate::vim::Mode::Normal,
                app,
            ),
            V::Last(None) => self.move_cursor(
                self.view_len().saturating_sub(1).min(i32::MAX as usize) as i32,
                self.vim.mode != crate::vim::Mode::Normal,
                app,
            ),
            V::Parent => self.go_up(app),
            V::Open => {
                if let Some(index) = self.cursor { self.open_entry(app, index); }
            }
            V::Copy(n) | V::Cut(n) => {
                if n > 1 && self.selected.len() <= 1 && self.view_len() > 0 {
                    let first = self.cursor.unwrap_or(0);
                    let last = first.saturating_add(n - 1).min(self.view_len() - 1);
                    self.anchor = Some(first);
                    self.select_range(last);
                    self.selection_changed(app);
                }
                self.clipboard_from_selection(app, if matches!(action, V::Copy(_)) {
                    ClipMode::Copy
                } else { ClipMode::Cut });
            }
            V::Paste => self.paste_clipboard(app),
            V::Trash => self.trash_selection(app),
            V::Rename => self.rename_selection(app),
            V::Refresh => self.refresh_path(app),
            V::ViewList => self.apply_view_mode(app, ViewMode::List),
            V::ViewGrid => self.apply_view_mode(app, ViewMode::Grid),
            V::NextTab(Some(n)) => {
                if n > 0 { self.switch_tab(app, n - 1); }
            }
            V::NextTab(None) => self.cycle_tab(app, false),
            V::PreviousTab => self.cycle_tab(app, true),
            V::Undo => self.apply_history(app, HistoryDirection::Undo),
            V::Redo => self.apply_history(app, HistoryDirection::Redo),
            V::Search => self.open_search(app),
            V::Command => {
                self.vim.mode = crate::vim::Mode::Command;
                self.vim.command = Some(String::new());
                self.vim.history_index = self.vim.history.len();
                app.request_repaint(self.layout.status);
            }
            V::Visual | V::VisualLine => {
                let target = match action {
                    V::Visual => crate::vim::Mode::Visual,
                    _ => crate::vim::Mode::VisualLine,
                };
                if self.vim.mode == target {
                    self.vim.mode = crate::vim::Mode::Normal;
                } else {
                    self.vim.mode = target;
                    self.anchor = self.cursor;
                }
                app.request_repaint(self.layout.status);
            }
            V::ToggleSelection => {
                if let Some(index) = self.cursor {
                    self.toggle(index);
                    self.selection_changed(app);
                }
            }
        }
    }
    fn handle_vim_command_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        match code {
            1 => { self.vim.command = None; self.vim.mode = crate::vim::Mode::Normal; self.vim.cancel(); }
            28 | 96 => {
                let command = self.vim.command.take().unwrap_or_default();
                self.vim.mode = crate::vim::Mode::Normal;
                if !command.is_empty() {
                    if self.vim.history.last() != Some(&command) {
                        self.vim.history.push(command.clone());
                    }
                    self.vim.history_index = self.vim.history.len();
                    self.execute_vim_command(app, &command);
                }
            }
            14 if !ctrl && !alt => {
                if let Some(command) = &mut self.vim.command { command.pop(); }
            }
            103 | 108 if !ctrl && !alt => {
                let len = self.vim.history.len();
                let index = if code == 103 {
                    self.vim.history_index.saturating_sub(1)
                } else { self.vim.history_index.saturating_add(1).min(len) };
                self.vim.history_index = index;
                self.vim.command = Some(self.vim.history.get(index).cloned().unwrap_or_default());
            }
            _ if !ctrl && !alt => {
                if let Some(ch) = self.text_char(code, shift) {
                    if let Some(command) = &mut self.vim.command {
                        if command.len() < 4096 { command.push(ch); }
                    }
                }
            }
            _ => {}
        }
        app.request_repaint(self.layout.status);
    }
    fn command_dir(&self) -> Option<PathBuf> {
        let current = self.current.as_ref()?;
        if is_this_pc_path(current) {
            return None;
        }
        Some(normalize_command_path(current))
    }
    fn resolve_command_path(&self, arg: &str) -> Option<PathBuf> {
        if arg.is_empty() {
            return self.command_dir();
        }
        if arg == "~" {
            return Some(crate::sys::home_dir());
        }
        if let Some(rest) = arg.strip_prefix("~/") {
            return Some(normalize_command_path(&crate::sys::home_dir().join(rest)));
        }
        let path = PathBuf::from(arg);
        if path.is_absolute() {
            Some(normalize_command_path(&path))
        } else {
            Some(normalize_command_path(&self.command_dir()?.join(path)))
        }
    }
    fn execute_vim_command(&mut self, app: &mut App, command: &str) {
        let (verb, arg) = crate::vim::commands::parse(command);
        match verb {
            "icons" => crate::icon_commands::execute(self, app, arg),
            "cd" => {
                if arg == "-" {
                    self.go_back(app);
                } else if let Some(path) = self.resolve_command_path(arg) {
                    if path.is_dir() {
                        self.navigate(app, path, Action::Normal);
                    } else {
                        self.status_notice(app, &format!("cd: not a directory: {}", path.display()));
                    }
                } else {
                    self.status_notice(app, "cd: no current directory");
                }
            }
            "home" => self.navigate(app, crate::sys::home_dir(), Action::Normal),
            "root" => self.navigate(app, PathBuf::from(std::path::MAIN_SEPARATOR.to_string()), Action::Normal),
            "pwd" => {
                let text = self
                    .command_dir()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default();
                self.status_notice(app, &text);
            }
            "refresh" | "reload" => self.refresh_path(app),
            "mkdir" => {
                if self.this_pc_view() {
                    self.status_notice(app, "Cannot create folders in This PC");
                } else if self.command_dir().is_none() {
                    self.status_notice(app, "mkdir: no current directory");
                } else if arg.is_empty() || Path::new(arg).file_name().is_none_or(|name| name != arg)
                    || matches!(arg, "." | "..") {
                    self.status_notice(app, "mkdir requires one folder name");
                } else if let Some(dir) = self.command_dir() {
                    self.queue_task(app, fs::Task::NewFolder { dir, name: arg.to_owned() });
                }
            }
            "touch" => {
                if arg.is_empty()
                    || arg.ends_with('/')
                    || arg.contains('\0')
                    || Path::new(arg).components().any(|part| {
                        matches!(part, std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_))
                    })
                    || Path::new(arg).file_name().is_none()
                    || matches!(arg, "." | "..")
                {
                    self.status_notice(app, "touch requires a file name");
                } else if self.this_pc_view() {
                    self.status_notice(app, "Cannot create files in This PC");
                } else if let Some(dir) = self.command_dir() {
                    self.queue_task(
                        app,
                        fs::Task::NewFile {
                            dir,
                            name: arg.to_owned(),
                        },
                    );
                } else {
                    self.status_notice(app, "touch: no current directory");
                }
            }
            "rename" => {
                if arg.is_empty() {
                    self.rename_selection(app);
                } else if Path::new(arg).file_name().is_none_or(|name| name != arg)
                    || matches!(arg, "." | "..") {
                    self.status_notice(app, "rename requires one file name");
                } else if let [from] = self.selected_paths().as_slice() {
                    if let Some(parent) = from.parent() {
                        self.queue_task(app, fs::Task::Rename { from: from.clone(), to: parent.join(arg) });
                    }
                } else {
                    self.status_notice(app, "Select one item to rename");
                }
            }
            "copy" | "move" => {
                if arg.is_empty() {
                    self.status_notice(app, "Destination required");
                } else if let Some(dest) = self.resolve_command_path(arg) {
                    let paths = self.selected_paths();
                    if paths.is_empty() {
                        self.status_notice(app, "Nothing selected");
                    } else {
                        self.complete_drop(app, paths, dest, verb == "move");
                    }
                } else {
                    self.status_notice(app, &format!("{verb}: no current directory"));
                }
            }
            "trash" => self.trash_selection(app),
            "open" => {
                if let Some(index) = self.cursor { self.open_entry(app, index); }
            }
            "properties" => {
                let base = self.selected_paths().first().cloned().or_else(|| self.command_dir());
                if let Some(path) = base {
                    self.prop_id = self.prop_id.wrapping_add(1).max(1);
                    if let Ok(wake) = self.wake_writer.try_clone() {
                        fs::spawn_properties(self.prop_sender.clone(), wake, self.prop_id, path);
                        self.status_notice(app, "Reading properties...");
                    }
                }
            }
            "tabnew" => {
                if let Some(path) = self.resolve_command_path(arg) {
                    self.add_tab_at(app, path);
                } else {
                    self.status_notice(app, "tabnew: no current directory");
                }
            }
            "tabclose" | "q" | "quit" => self.close_tab(app, self.active_tab),
            "tabonly" => {
                while self.tabs.len() > 1 {
                    let other = if self.active_tab == 0 { 1 } else { 0 };
                    self.close_tab(app, other);
                }
            }
            "tabnext" => self.cycle_tab(app, false),
            "tabprevious" => self.cycle_tab(app, true),
            "tabfirst" => self.switch_tab(app, 0),
            "tablast" => self.switch_tab(app, self.tabs.len().saturating_sub(1)),
            "set" => match arg {
                "vim" | "novim" => {
                    let enabled = arg == "vim";
                    match crate::vim::config::save(enabled) {
                        Ok(()) => { self.vim.enabled = enabled; self.status_notice(app, if enabled { "Vim hybrid enabled" } else { "Vim disabled" }); }
                        Err(error) => self.status_notice(app, &format!("Vim preference: {error}")),
                    }
                }
                "list" => self.apply_view_mode(app, ViewMode::List),
                "grid" => self.apply_view_mode(app, ViewMode::Grid),
                "hidden" | "nohidden" => {
                    self.apply_show_hidden(app, arg == "hidden");
                }
                _ => self.status_notice(app, "Unknown setting"),
            },
            "terminal" => {
                self.default_apps = crate::default_apps::DefaultApps::load();
                let cwd = self
                    .command_dir()
                    .filter(|dir| dir.is_dir())
                    .unwrap_or_else(crate::sys::home_dir);
                match self.default_apps.launch_terminal(&cwd) {
                    Ok(_) => self.status_notice(app, "Terminal opened"),
                    Err(error) => self.status_notice(app, &error),
                }
            }
            _ => self.status_notice(app, "Unknown command"),
        }
    }
    fn handle_picker_name_key(
        &mut self,
        app: &mut App,
        code: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> bool {
        let handled = match code {
            1 => {
                self.picker_cancel(app);
                return true;
            }
            28 | 96 => {
                self.picker_accept(app);
                return true;
            }
            15 => {
                if let Some(picker) = self.picker.as_mut() {
                    picker.name_focused = false;
                }
                true
            }
            14 => {
                if let Some(picker) = self.picker.as_mut() {
                    inline_backspace(&mut picker.name_edit);
                }
                true
            }
            111 if !ctrl && !alt => {
                if let Some(picker) = self.picker.as_mut() {
                    inline_delete_forward(&mut picker.name_edit);
                }
                true
            }
            105 | 106 if !alt => {
                let delta = if code == 105 { -1 } else { 1 };
                if let Some(picker) = self.picker.as_mut() {
                    if ctrl {
                        inline_move_word(&mut picker.name_edit, delta, shift);
                    } else {
                        inline_move_cursor(&mut picker.name_edit, delta as isize, shift);
                    }
                }
                true
            }
            102 | 107 if !alt => {
                if let Some(picker) = self.picker.as_mut() {
                    let len = picker.name_edit.text.chars().count();
                    inline_move_to(&mut picker.name_edit, if code == 102 { 0 } else { len }, shift);
                }
                true
            }
            22 if ctrl => {
                if let Some(picker) = self.picker.as_mut() {
                    picker.name_edit.text.clear();
                    picker.name_edit.cursor = 0;
                    picker.name_edit.anchor = None;
                }
                true
            }
            30 if ctrl => {
                if let Some(picker) = self.picker.as_mut() {
                    let len = picker.name_edit.text.chars().count();
                    picker.name_edit.anchor = Some(0);
                    picker.name_edit.cursor = len;
                }
                true
            }
            103 | 104 | 108 | 109 => false,
            _ if !ctrl && !alt => self.text_char(code, shift).is_some_and(|ch| {
                if let Some(picker) = self.picker.as_mut() {
                    inline_insert_char(&mut picker.name_edit, ch);
                }
                true
            }),
            _ => false,
        };
        if handled {
            self.error = None;
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        }
        handled
    }
    fn handle_edit_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
        match code {
            1 => {
                self.editing = false;
            }
            28 | 96 => {
                self.submit_edit(app);
                return;
            }
            14 => {
                self.edit_text.pop();
            }
            22 if ctrl => self.edit_text.clear(), // Ctrl+U
            _ if !ctrl && !alt => {
                if let Some(ch) = self.text_char(code, shift) {
                    self.edit_text.push(ch);
                }
            }
            _ => {}
        }
        app.request_repaint(self.layout.top);
    }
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
    fn scroll_sidebar_by(&mut self, app: &mut App, delta: i32) {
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
    fn toggle_home(&mut self, app: &mut App) {
        if self.home_expanded {
            self.places.retain(|place| !place.kind.is_home_child());
        } else if let Some(index) = self.places.iter().position(|place| place.kind == crate::fs::PlaceKind::Home) {
            self.places.splice(index + 1..index + 1, self.home_children.iter().cloned());
        }
        self.home_expanded = !self.home_expanded;
        self.finish_sidebar_toggle(app);
    }
    fn toggle_disks(&mut self, app: &mut App) {
        if self.disks_expanded {
            self.places.retain(|place| place.kind != crate::fs::PlaceKind::Partition);
        } else {
            self.places.extend(self.partitions.iter().cloned());
        }
        self.disks_expanded = !self.disks_expanded;
        self.finish_sidebar_toggle(app);
    }
    fn finish_sidebar_toggle(&mut self, app: &mut App) {
        self.layout.sidebar_scroll = self.layout.sidebar_scroll
            .clamp(0, self.layout.sidebar_max_scroll(self.places.len()));
        app.request_repaint(self.layout.sidebar);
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


fn inline_selection(edit: &InlineEdit) -> Option<(usize, usize)> {
    let anchor = edit.anchor?;
    let (start, end) = if anchor <= edit.cursor {
        (anchor, edit.cursor)
    } else {
        (edit.cursor, anchor)
    };
    (start != end).then_some((start, end))
}

fn inline_delete_selection(edit: &mut InlineEdit) -> bool {
    let Some((start, end)) = inline_selection(edit) else {
        return false;
    };
    let from = view::char_byte_index(&edit.text, start);
    let to = view::char_byte_index(&edit.text, end);
    edit.text.replace_range(from..to, "");
    edit.cursor = start;
    edit.anchor = None;
    true
}

fn inline_insert_char(edit: &mut InlineEdit, ch: char) {
    inline_delete_selection(edit);
    let at = view::char_byte_index(&edit.text, edit.cursor);
    edit.text.insert(at, ch);
    edit.cursor += 1;
    edit.anchor = None;
}

fn inline_backspace(edit: &mut InlineEdit) {
    if inline_delete_selection(edit) {
        return;
    }
    if edit.cursor > 0 {
        let previous = edit.cursor - 1;
        let from = view::char_byte_index(&edit.text, previous);
        let to = view::char_byte_index(&edit.text, edit.cursor);
        edit.text.replace_range(from..to, "");
        edit.cursor = previous;
    }
}

fn inline_delete_forward(edit: &mut InlineEdit) {
    if inline_delete_selection(edit) {
        return;
    }
    let len = edit.text.chars().count();
    if edit.cursor < len {
        let from = view::char_byte_index(&edit.text, edit.cursor);
        let to = view::char_byte_index(&edit.text, edit.cursor + 1);
        edit.text.replace_range(from..to, "");
    }
}

fn inline_move_to(edit: &mut InlineEdit, target: usize, extend: bool) {
    let len = edit.text.chars().count();
    let target = target.min(len);
    if extend {
        if edit.anchor.is_none() {
            edit.anchor = Some(edit.cursor);
        }
    } else {
        edit.anchor = None;
    }
    edit.cursor = target;
}

fn inline_move_cursor(edit: &mut InlineEdit, delta: isize, extend: bool) {
    let len = edit.text.chars().count() as isize;
    let target = (edit.cursor as isize + delta).clamp(0, len) as usize;
    inline_move_to(edit, target, extend);
}

fn inline_move_word(edit: &mut InlineEdit, direction: isize, extend: bool) {
    let chars: Vec<char> = edit.text.chars().collect();
    let len = chars.len() as isize;
    let mut pos = edit.cursor as isize;
    if direction < 0 {
        if pos > 0 {
            pos -= 1;
            while pos > 0 && chars[pos as usize].is_whitespace() {
                pos -= 1;
            }
            while pos > 0 && !chars[(pos - 1) as usize].is_whitespace() {
                pos -= 1;
            }
        }
    } else {
        while pos < len && chars[pos as usize].is_whitespace() {
            pos += 1;
        }
        while pos < len && !chars[pos as usize].is_whitespace() {
            pos += 1;
        }
    }
    inline_move_to(edit, pos as usize, extend);
}

fn normalize_command_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !normalized.pop() && !path.is_absolute() {
                    normalized.push("..");
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    if normalized.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        normalized
    }
}

pub(crate) fn evdev_char(code: u32, shift: bool, caps: bool) -> Option<char> {
    let (plain, shifted) = match code {
        2 => ('1', '!'),
        3 => ('2', '@'),
        4 => ('3', '#'),
        5 => ('4', '$'),
        6 => ('5', '%'),
        7 => ('6', '^'),
        8 => ('7', '&'),
        9 => ('8', '*'),
        10 => ('9', '('),
        11 => ('0', ')'),
        12 => ('-', '_'),
        13 => ('=', '+'),
        16 => ('q', 'Q'),
        17 => ('w', 'W'),
        18 => ('e', 'E'),
        19 => ('r', 'R'),
        20 => ('t', 'T'),
        21 => ('y', 'Y'),
        22 => ('u', 'U'),
        23 => ('i', 'I'),
        24 => ('o', 'O'),
        25 => ('p', 'P'),
        26 => ('[', '{'),
        27 => (']', '}'),
        30 => ('a', 'A'),
        31 => ('s', 'S'),
        32 => ('d', 'D'),
        33 => ('f', 'F'),
        34 => ('g', 'G'),
        35 => ('h', 'H'),
        36 => ('j', 'J'),
        37 => ('k', 'K'),
        38 => ('l', 'L'),
        39 => (';', ':'),
        40 => ('\'', '"'),
        41 => ('`', '~'),
        43 => ('\\', '|'),
        44 => ('z', 'Z'),
        45 => ('x', 'X'),
        46 => ('c', 'C'),
        47 => ('v', 'V'),
        48 => ('b', 'B'),
        49 => ('n', 'N'),
        50 => ('m', 'M'),
        51 => (',', '<'),
        52 => ('.', '>'),
        53 => ('/', '?'),
        57 => (' ', ' '),
        _ => return None,
    };
    let use_shift = if plain.is_ascii_alphabetic() {
        shift ^ caps
    } else {
        shift
    };
    Some(if use_shift { shifted } else { plain })
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
        fn evdev_text_mapping_supports_paths_and_shift() {
        assert_eq!(evdev_char(53, false, false), Some('/'));
        assert_eq!(evdev_char(53, true, false), Some('?'));
        assert_eq!(evdev_char(20, true, false), Some('T'));
        assert_eq!(evdev_char(20, false, true), Some('T'));
        assert_eq!(evdev_char(20, true, true), Some('t'));
        assert_eq!(evdev_char(53, false, true), Some('/'));
        assert_eq!(evdev_char(43, false, false), Some('\\'));
        assert_eq!(evdev_char(29, false, false), None);
    }
    #[test]
    fn command_paths_are_normalized_from_current_directory() {
        assert_eq!(
            normalize_command_path(Path::new("/home/user/docs/../projects/./rfiles")),
            PathBuf::from("/home/user/projects/rfiles")
        );
        assert_eq!(
            normalize_command_path(Path::new("/../..")),
            PathBuf::from("/")
        );
    }
}
