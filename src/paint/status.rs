use super::*;
pub(crate) fn draw_status(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if l.status.h == 0
        || !p.intersects(l.status.x, l.status.y, l.status.w as i32, l.status.h as i32)
    {
        return;
    }
    let baseline = l.status.y + (l.status.h as i32 - 9).max(17);
    if let Some(command) = state.vim.command.as_deref() {
        let mut text = StackString::new();
        let _ = write!(&mut text, ":{command}");
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            text.as_str(),
            l.width - 20,
            TEXT,
        );
        return;
    }
    if state.vim.enabled && state.picker.is_none() && state.task_progress.is_none() {
        let label = match state.vim.mode {
            crate::vim::Mode::Normal => "NORMAL",
            crate::vim::Mode::Visual => "VISUAL",
            crate::vim::Mode::VisualLine => "VISUAL LINE",
            crate::vim::Mode::Command => "COMMAND",
        };
        let mut status = StackString::new();
        let _ = write!(&mut status, "{label}");
        if let Some(count) = state.vim.pending_count() {
            let _ = write!(&mut status, " {count}");
        }
        let _ = write!(&mut status, " {}", state.vim.pending_label());
        let width = p.text_width(&fonts.status, status.as_str());
        p.text(
            &fonts.status,
            l.width - width - 10,
            baseline,
            status.as_str(),
            TEXT,
        );
    }
    if let Some(progress) = state.task_progress {
        let bar_w = 200.min((l.width - 24).max(40));
        let bar_x = l.width - 10 - bar_w;
        let bar_y = l.status.y + (l.status.h as i32 - 10).max(0) / 2;
        let label_w = (bar_x - l.status.x - 18).max(0);
        let mut label = StackString::new();
        let _ = write!(
            &mut label,
            "Deleting permanently... {}/{}",
            progress.current,
            progress.total
        );
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            label.as_str(),
            label_w,
            TEXT,
        );
        p.rounded(bar_x, bar_y, bar_w, 10, 0, FIELD);
        let fraction = if progress.total == 0 {
            0.0
        } else {
            (progress.current.min(progress.total) as f32) / (progress.total as f32)
        };
        let fill_w = ((bar_w as f32 * fraction).round() as i32).clamp(0, bar_w);
        if fill_w > 0 {
            p.rounded(bar_x, bar_y, fill_w, 10, 0, ACCENT);
        }
        return;
    }
    if let Some(picker) = &state.picker {
        let cancel = l.picker_cancel_rect();
        let accept = l.picker_accept_rect();
        let row_baseline = l.status.y + l.status.h as i32 / 2 + 5;
        if picker.save {
            let field = l.picker_name_rect();
            let subtle = subtle_border(p);
            let border = if state.error.is_some() {
                Color::rgb(170, 52, 52)
            } else if picker.name_focused {
                ACCENT
            } else {
                subtle
            };
            p.rounded_border(
                field.x,
                field.y,
                field.w as i32,
                field.h as i32,
                0,
                1,
                border,
                FIELD,
            );
            let text_x = field.x + 10;
            let text_w = (field.w as i32 - 20).max(0);
            if let Some(error) = &state.error {
                p.text_fit(
                    &fonts.body,
                    text_x,
                    field.y + 21,
                    error,
                    text_w,
                    Color::rgb(170, 52, 52),
                );
            } else {
                let edit = &picker.name_edit;
                let all_selected = edit.anchor == Some(0)
                    && edit.cursor == edit.text.chars().count()
                    && !edit.text.is_empty();
                if picker.name_focused && all_selected {
                    let width = p.text_width(&fonts.body, &edit.text).min(text_w);
                    p.rounded(
                        text_x - 2,
                        field.y + 6,
                        width + 4,
                        field.h as i32 - 12,
                        0,
                        SELECT,
                    );
                }
                p.text_fit(&fonts.body, text_x, field.y + 21, &edit.text, text_w, TEXT);
                if picker.name_focused && !all_selected {
                    let byte_end = crate::view::char_byte_index(&edit.text, edit.cursor);
                    let (prefix, _) = p.fit(&fonts.body, &edit.text[..byte_end], text_w);
                    let cursor_x = text_x + p.text_width(&fonts.body, prefix);
                    p.fill(cursor_x, field.y + 8, 1, field.h as i32 - 16, ACCENT);
                }
            }
        } else {
            let selected = state.selected.len();
            let mut text = StackString::new();
            if let Some(error) = &state.error {
                let _ = write!(&mut text, "{error}");
            } else if selected == 0 {
                if picker.directory {
                    let _ = write!(&mut text, "Choose a folder");
                } else if picker.multiple {
                    let _ = write!(&mut text, "Select one or more files");
                } else {
                    let _ = write!(&mut text, "Select a file");
                }
            } else if selected == 1 {
                if let Some(index) = state.selected.iter().next().copied() {
                    let _ = write!(
                        &mut text,
                        "Selected: {}",
                        state.view_display(index).unwrap_or("")
                    );
                }
            } else {
                let _ = write!(&mut text, "{selected} files selected");
            }
            let text_right = cancel.x - 12;
            p.text_fit(
                &fonts.body,
                l.status.x + 14,
                row_baseline,
                text.as_str(),
                (text_right - (l.status.x + 14)).max(0),
                if state.error.is_some() {
                    Color::rgb(170, 52, 52)
                } else {
                    TEXT
                },
            );
        }
        p.rounded_border(
            cancel.x,
            cancel.y,
            cancel.w as i32,
            cancel.h as i32,
            0,
            1,
            BORDER,
            FIELD,
        );
        let cancel_w = p.text_width(&fonts.body, "Cancel");
        p.text(
            &fonts.body,
            cancel.x + (cancel.w as i32 - cancel_w) / 2,
            cancel.y + 21,
            "Cancel",
            TEXT,
        );
        p.rounded(
            accept.x,
            accept.y,
            accept.w as i32,
            accept.h as i32,
            0,
            ACCENT,
        );
        let (label, _) = p.fit(&fonts.body, &picker.accept_label, accept.w as i32 - 16);
        let label_w = p.text_width(&fonts.body, label);
        p.text_on_accent(
            &fonts.body,
            accept.x + (accept.w as i32 - label_w) / 2,
            accept.y + 21,
            label,
        );
        return;
    }
    if let Some(hint) = state.drag_hint() {
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            &hint,
            l.width - 20,
            TEXT,
        );
        return;
    }
    if state.search.open && !state.search.universal {
        if let Some(error) = &state.search.error {
            p.text_fit(
                &fonts.status,
                l.status.x + 10,
                baseline,
                error,
                l.width - 20,
                Color::rgb(170, 52, 52),
            );
            return;
        }
        if state.search.query.is_empty() {
            let count = state.entries.len();
            let word = if count == 1 { "item" } else { "items" };
            let mut text = StackString::new();
            let _ = write!(&mut text, "{count} {word}  |  Type to search recursively");
            p.text(
                &fonts.status,
                l.status.x + 10,
                baseline,
                text.as_str(),
                MUTED,
            );
            return;
        }
        if state.search.searching {
            p.text(
                &fonts.status,
                l.status.x + 10,
                baseline,
                "Searching...",
                MUTED,
            );
            return;
        }
        let count = state.view_len();
        let selected = state.selected.len();
        let word = if count == 1 { "result" } else { "results" };
        let mut text = StackString::new();
        if selected == 0 {
            let _ = write!(&mut text, "{count} {word}");
        } else {
            let _ = write!(&mut text, "{count} {word}  |  {selected} selected");
        }
        p.text(
            &fonts.status,
            l.status.x + 10,
            baseline,
            text.as_str(),
            MUTED,
        );
        return;
    }
    let mut text = StackString::new();
    if let Some(error) = &state.error {
        let _ = write!(&mut text, "{error}");
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            text.as_str(),
            l.width - 20,
            Color::rgb(170, 52, 52),
        );
        return;
    }
    if state.loading {
        p.text(
            &fonts.status,
            l.status.x + 10,
            baseline,
            "Loading...",
            MUTED,
        );
        return;
    }
    if let Some(notice) = &state.notice {
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            notice,
            l.width - 20,
            TEXT,
        );
        return;
    }
    let selected = state.selected.len();
    if state.this_pc_view() {
        let folders = state.home_children.len();
        let drives = state.drives.len();
        let _ = write!(
            &mut text,
            "{folders} {}, {drives} {}",
            if folders == 1 { "folder" } else { "folders" },
            if drives == 1 { "drive" } else { "drives" }
        );
        if selected > 0 {
            let _ = write!(&mut text, "  |  {selected} selected");
        }
        p.text(
            &fonts.status,
            l.status.x + 10,
            baseline,
            text.as_str(),
            MUTED,
        );
        return;
    }
    let count = state.entries.len();
    let item_word = if count == 1 { "item" } else { "items" };
    if selected == 0 {
        let _ = write!(&mut text, "{count} {item_word}");
    } else {
        let _ = write!(&mut text, "{count} {item_word}  |  {selected} selected");
    }
    p.text(
        &fonts.status,
        l.status.x + 10,
        baseline,
        text.as_str(),
        MUTED,
    );
}
