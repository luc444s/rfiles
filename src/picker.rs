//! File selection mode used by the xdg-desktop-portal FileChooser backend and
//! by `rfiles --picker`. A picker is a normal rfiles window restricted to
//! navigation and selection; on accept it writes a `text/uri-list` to the
//! requested output path and closes itself.

use crate::fs;
use crate::state::*;
use crate::gui::App;
use crate::wake::WakeWriter;
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::Sender,
    },
};

static PICKER_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Default)]
pub(crate) struct PickResult {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) error: Option<String>,
}

fn picker_executable() -> Result<PathBuf, String> {
    let path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/proc/self/exe"));
    // After `cargo install-rfiles`, a running process still points to the old
    // unlinked inode; use the newly installed file at the original path.
    if let Some(original) = path.to_str().and_then(|path| path.strip_suffix(" (deleted)")) {
        let replacement = PathBuf::from(original);
        if replacement.is_file() {
            return Ok(replacement);
        }
    }
    if path.is_file() {
        Ok(path)
    } else {
        let fallback = PathBuf::from("/proc/self/exe");
        fallback
            .is_file()
            .then_some(fallback)
            .ok_or_else(|| "rfiles executable is unavailable".into())
    }
}

pub(crate) fn spawn_picker(
    title: &str,
    accept_label: &str,
    start_dir: Option<PathBuf>,
    sender: Sender<PickResult>,
    wake: WakeWriter,
) -> Result<(), String> {
    let executable = picker_executable()?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let sequence = PICKER_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let output = runtime.join(format!(
        "rfiles-internal-picker-{}-{}.uri",
        std::process::id(),
        sequence
    ));
    let _ = std::fs::remove_file(&output);
    let mut command = Command::new(executable);
    command
        .arg("--picker")
        .arg("--output")
        .arg(&output)
        .arg("--title")
        .arg(title)
        .arg("--accept-label")
        .arg(accept_label)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = start_dir.filter(|dir| dir.is_dir()) {
        command.arg(dir);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot launch rfiles picker: {error}"))?;
    std::thread::spawn(move || {
        let result = match child.wait() {
            Ok(status) if status.success() => match std::fs::read(&output) {
                Ok(data) => PickResult {
                    paths: fs::parse_uri_list(&data),
                    error: None,
                },
                Err(error) => PickResult {
                    paths: Vec::new(),
                    error: Some(format!("picker did not return a selection: {error}")),
                },
            },
            Ok(status) if status.code() == Some(1) || status.code().is_none() => {
                PickResult::default()
            }
            Ok(status) => PickResult {
                paths: Vec::new(),
                error: Some(format!("picker failed: {status}")),
            },
            Err(error) => PickResult {
                paths: Vec::new(),
                error: Some(format!("picker wait failed: {error}")),
            },
        };
        let _ = std::fs::remove_file(&output);
        let _ = sender.send(result);
        let mut wake = &wake;
        let _ = wake.write(&[1]);
    });
    Ok(())
}

#[derive(Clone)]
pub(crate) struct Picker {
    pub(crate) output: PathBuf,
    pub(crate) multiple: bool,
    pub(crate) directory: bool,
    pub(crate) save: bool,
    pub(crate) title: String,
    pub(crate) accept_label: String,
    pub(crate) name_edit: InlineEdit,
    pub(crate) name_focused: bool,
    /// `None` while open, `Some(true)` after accepting, `Some(false)` on cancel.
    pub(crate) finished: Option<bool>,
}

impl Picker {
    pub(crate) fn new(
        output: PathBuf,
        multiple: bool,
        directory: bool,
        save: bool,
        current_name: Option<String>,
        title: Option<String>,
        accept_label: Option<String>,
    ) -> Self {
        let title = title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| {
                if save {
                    "Save File".into()
                } else if directory {
                    "Select Folder".into()
                } else {
                    "Select File".into()
                }
            });
        let accept_label = accept_label
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| {
                if save {
                    "Save".into()
                } else if directory {
                    "Select Folder".into()
                } else {
                    "Open".into()
                }
            });
        let text = if save {
            current_name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "Untitled".into())
        } else {
            String::new()
        };
        let cursor = text.chars().count();
        Self {
            output,
            multiple,
            directory,
            save,
            title,
            accept_label,
            name_edit: InlineEdit {
                path: PathBuf::new(),
                text,
                cursor,
                anchor: save.then_some(0),
                selecting: false,
            },
            name_focused: save,
            finished: None,
        }
    }
}

impl Files {
    pub(crate) fn picker_cancel(&mut self, app: &mut App) {
        if let Some(picker) = self.picker.as_mut() {
            picker.finished = Some(false);
        }
        app.close();
    }

    pub(crate) fn picker_accept(&mut self, app: &mut App) {
        let Some(picker) = self.picker.as_ref() else {
            return;
        };
        let directory = picker.directory;
        let multiple = picker.multiple;
        let save = picker.save;
        let name = picker.name_edit.text.trim().to_string();
        let output = picker.output.clone();
        let mut paths: Vec<PathBuf> = self
            .selected
            .iter()
            .filter_map(|index| self.view_path(*index))
            .collect();
        if save {
            if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
                self.set_error(Some("Enter a valid file name".into()));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
                return;
            }
            let Some(current) = self.current.clone() else {
                self.set_error(Some("Choose a folder".into()));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
                return;
            };
            let target = current.join(&name);
            if target.exists() {
                self.set_error(Some(format!("Already exists: {name}")));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
                return;
            }
            paths = vec![target];
        } else if directory {
            if paths.is_empty() && self.selected.is_empty() {
                if let Some(current) = self.current.clone() {
                    paths.push(current);
                }
            } else {
                paths.retain(|path| path.is_dir());
            }
            if paths.is_empty() {
                self.set_error(Some("Select a folder".into()));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
                return;
            }
        } else {
            paths.retain(|path| !path.is_dir());
            if paths.is_empty() {
                self.set_error(Some("Select a file".into()));
                self.set_notice(None);
                app.request_repaint(self.layout.status);
                return;
            }
        }
        if !multiple {
            paths.truncate(1);
        }
        let encoded = fs::uri_list(&paths);
        if let Err(error) = std::fs::write(&output, encoded) {
            self.set_error(Some(format!("Cannot save selection: {error}")));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return;
        }
        if let Some(picker) = self.picker.as_mut() {
            picker.finished = Some(true);
        }
        app.close();
    }

    pub(crate) fn handle_picker_click(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        if self.picker.is_none() {
            return false;
        }
        let accept = self.layout.picker_accept_rect();
        let cancel = self.layout.picker_cancel_rect();
        if accept.contains(x, y) {
            self.picker_accept(app);
            return true;
        }
        if cancel.contains(x, y) {
            self.picker_cancel(app);
            return true;
        }
        if let Some(picker) = self.picker.as_mut() {
            if picker.save {
                let field = self.layout.picker_name_rect();
                if field.contains(x, y) {
                    picker.name_focused = true;
                    let len = picker.name_edit.text.chars().count();
                    picker.name_edit.cursor = len;
                    picker.name_edit.anchor = Some(0);
                    self.set_error(None);
                    app.request_repaint(self.layout.status);
                    return true;
                }
                if picker.name_focused {
                    picker.name_focused = false;
                    app.request_repaint(self.layout.status);
                }
            }
        }
        false
    }
}
