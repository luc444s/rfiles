use super::*;
use super::helpers::*;

impl Files {
    pub(super) fn handle_picker_name_key(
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
            self.set_error(None);
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        }
        handled
    }
    pub(super) fn handle_edit_key(&mut self, app: &mut App, code: u32, ctrl: bool, shift: bool, alt: bool) {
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
}
