use super::*;

impl Files {
    pub(super) fn dialog_input(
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
    pub(super) fn activate_menu(&mut self, app: &mut App, id: MenuItemId) {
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
                    self.set_error(Some("Nothing to compress".into()));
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
}
