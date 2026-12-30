use super::*;
use super::helpers::*;

impl Files {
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
    pub(super) fn start_inline_rename(&mut self, app: &mut App, from: PathBuf) {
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
        self.set_error(None);
        self.set_notice(None);
        self.last_click = None;
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
    }
    pub(super) fn submit_inline_edit(&mut self, app: &mut App) -> bool {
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
            self.set_error(Some("Invalid name".into()));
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
            self.set_error(None);
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
            return true;
        }
        let Some(parent) = from.parent().map(Path::to_path_buf) else {
            self.set_error(Some("Invalid source path".into()));
            app.request_repaint(self.layout.status);
            return false;
        };
        self.inline_edit = None;
        self.set_error(None);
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
    pub(super) fn handle_inline_edit_key(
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
                self.set_error(None);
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
    pub(super) fn inline_char_at(&self, x: f64) -> Option<usize> {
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
    pub(super) fn begin_inline_selection(&mut self, app: &mut App, x: f64, extend: bool) {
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
    pub(super) fn update_inline_selection(&mut self, app: &mut App, x: f64) {
        if let Some(index) = self.inline_char_at(x) {
            if let Some(edit) = self.inline_edit.as_mut() {
                edit.cursor = index;
            }
            app.request_repaint(self.layout.list);
            app.request_repaint(self.layout.status);
        }
    }
}
