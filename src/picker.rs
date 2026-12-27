//! File selection mode used by the xdg-desktop-portal FileChooser backend and
//! by `rfiles --picker`. A picker is a normal rfiles window restricted to
//! navigation and selection; on accept it writes a `text/uri-list` to the
//! requested output path and closes itself.

use crate::fs;
use crate::state::*;
use rgui_wayland::App;
use std::path::PathBuf;

#[derive(Clone)]
pub(crate) struct Picker {
    pub(crate) output: PathBuf,
    pub(crate) multiple: bool,
    pub(crate) directory: bool,
    pub(crate) title: String,
    pub(crate) accept_label: String,
    /// `None` while open, `Some(true)` after accepting, `Some(false)` on cancel.
    pub(crate) finished: Option<bool>,
}

impl Picker {
    pub(crate) fn new(
        output: PathBuf,
        multiple: bool,
        directory: bool,
        title: Option<String>,
        accept_label: Option<String>,
    ) -> Self {
        let title = title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| if directory { "Select Folder".into() } else { "Select File".into() });
        let accept_label = accept_label
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| if directory { "Select Folder".into() } else { "Open".into() });
        Self {
            output,
            multiple,
            directory,
            title,
            accept_label,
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
        let output = picker.output.clone();
        let mut paths: Vec<PathBuf> = self
            .selected
            .iter()
            .filter_map(|index| self.view_path(*index))
            .collect();
        if directory {
            if paths.is_empty() && self.selected.is_empty() {
                if let Some(current) = self.current.clone() {
                    paths.push(current);
                }
            } else {
                paths.retain(|path| path.is_dir());
            }
            if paths.is_empty() {
                self.error = Some("Select a folder".into());
                self.notice = None;
                app.request_repaint(self.layout.status);
                return;
            }
        } else {
            paths.retain(|path| !path.is_dir());
            if paths.is_empty() {
                self.error = Some("Select a file".into());
                self.notice = None;
                app.request_repaint(self.layout.status);
                return;
            }
        }
        if !multiple {
            paths.truncate(1);
        }
        let encoded = fs::uri_list(&paths);
        if let Err(error) = std::fs::write(&output, encoded) {
            self.error = Some(format!("Cannot save selection: {error}"));
            self.notice = None;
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
        false
    }
}
