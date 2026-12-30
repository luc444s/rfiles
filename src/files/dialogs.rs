use super::*;

impl Files {
    pub(super) fn submit_dialog(&mut self, app: &mut App) {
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
    pub(super) fn handle_dialog_click(&mut self, app: &mut App, x: f64, y: f64) {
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
                            self.set_error(None);
                            self.set_notice(Some(format!("Opened with {name}")));
                        }
                        Err(error) => {
                            self.set_error(Some(error));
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
    pub(super) fn handle_dialog_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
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
}
