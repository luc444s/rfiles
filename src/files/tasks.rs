use super::*;

impl Files {
    pub(super) fn queue_task(&mut self, app: &mut App, task: fs::Task) -> Option<u64> {
        if self.history_pending.is_some() {
            self.set_error(Some("Wait for Undo/Redo before starting another file operation".into()));
            app.request_repaint(self.layout.status);
            return None;
        }
        self.task_id = self.task_id.wrapping_add(1).max(1);
        let id = self.task_id;
        let Ok(wake) = self.wake_writer.try_clone() else {
            self.set_error(Some("Could not create worker wake channel".into()));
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
        self.set_error(None);
        app.request_repaint(self.layout.status);
        Some(id)
    }
    pub(super) fn spawn_task(&mut self, app: &mut App, task: fs::Task) {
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
            self.set_error(None);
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
            self.set_error(Some(message));
            self.set_notice(None);
        } else {
            self.set_notice(Some(message));
            self.set_error(None);
        }
        app.request_repaint(self.layout.status);
    }
    pub(super) fn apply_history(&mut self, app: &mut App, direction: HistoryDirection) {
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
}
