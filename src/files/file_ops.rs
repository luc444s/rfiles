use super::*;

impl Files {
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
    pub(super) fn permanent_delete_selection(&mut self, app: &mut App) {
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
    pub(super) fn confirm_move_to_trash(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        self.confirm_action(app, paths, crate::confirm::ConfirmOperation::MoveToTrash);
    }
    pub(super) fn confirm_permanent_delete(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        self.confirm_action(app, paths, crate::confirm::ConfirmOperation::DeletePermanently);
    }
    pub(super) fn confirm_action(
        &mut self,
        app: &mut App,
        paths: Vec<PathBuf>,
        operation: crate::confirm::ConfirmOperation,
    ) {
        if self.pending_confirm.is_some() {
            return;
        }
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.set_error(Some("Could not create confirmation wake channel".into()));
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
                self.set_error(None);
                self.set_notice(Some("Waiting for confirmation...".into()));
            }
            Err(error) => {
                self.set_error(Some(format!("Cannot open confirmation window: {error}")));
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
            self.set_error(None);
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
    pub(super) fn new_folder_dialog(&mut self, app: &mut App) {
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
    pub(super) fn open_new_window(&mut self, app: &mut App) {
        let dir = self.current.clone();
        self.open_new_window_at(app, dir.as_deref());
    }
    pub(super) fn open_new_window_at(&mut self, app: &mut App, dir: Option<&Path>) {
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
                self.set_error(Some(format!("Cannot open new window: {error}")));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
            }
        }
    }
}
