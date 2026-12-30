use super::*;
pub(crate) fn draw_grid_icon(
    p: &mut Painter<'_, '_>,
    cx: i32,
    top: i32,
    size: i32,
    name: &str,
    is_dir: bool,
    is_symlink: bool,
    broken: bool,
) {
    let x = cx - size / 2;
    if !is_dir {
        if let Some(kind) = crate::file_icons::kind_for_name(name) {
            crate::file_icons::draw(p, x, top, size, kind, is_symlink, broken);
            return;
        }
    }
    if is_dir {
        if !crate::external_icons::draw_folder(p, x, top, size) {
            p.rounded(
                x + size / 16,
                top + size / 10,
                size * 17 / 32,
                size * 10 / 32,
                0,
                FOLDER_TAB,
            );
            p.rounded(x, top + size / 4, size, size * 22 / 32, 0, FOLDER);
            p.rounded(
                x + size / 8,
                top + size * 9 / 32,
                size * 24 / 32,
                (size / 32).max(2),
                0,
                FOLDER_TAB,
            );
        }
    } else {
        p.rounded(
            x + size * 5 / 32,
            top + size / 32,
            size * 22 / 32,
            size * 29 / 32,
            0,
            PAPER_EDGE,
        );
        p.rounded(
            x + size * 7 / 32,
            top + size * 3 / 32,
            size * 18 / 32,
            size * 25 / 32,
            0,
            PAPER,
        );
        let line = (size / 32).max(1);
        p.fill(
            x + size * 10 / 32,
            top + size * 9 / 32,
            size * 12 / 32,
            line,
            PAPER_EDGE,
        );
        p.fill(
            x + size * 10 / 32,
            top + size * 14 / 32,
            size * 12 / 32,
            line,
            PAPER_EDGE,
        );
        p.fill(
            x + size * 10 / 32,
            top + size * 19 / 32,
            size * 8 / 32,
            line,
            PAPER_EDGE,
        );
    }
    if is_symlink {
        let badge = (size * 12 / 32).max(10);
        let bx = x + size - badge * 3 / 4;
        let by = top + size - badge * 3 / 4;
        p.circle(
            bx,
            by,
            badge,
            if broken {
                Color::rgb(210, 86, 86)
            } else {
                ACCENT
            },
        );
        let dot = (badge / 3).max(3);
        p.rounded(
            bx + (badge - dot) / 2,
            by + (badge - dot) / 2,
            dot,
            dot,
            0,
            PAPER,
        );
    }
}

pub(crate) fn draw_inline_textbox(
    p: &mut Painter<'_, '_>,
    font: &Strike<'_>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    text: &str,
    cursor: usize,
    anchor: Option<usize>,
    center_text: bool,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let field_bg = p.palette.surface;
    p.rounded_border(x, y, w, h, 0, 1, ACCENT, field_bg);
    let max_w = (w - 10).max(0);
    let caret_w = 1;
    let (first, last) =
        view::inline_text_window(text, cursor, max_w, |s| p.text_width(font, s), caret_w);
    let start = view::char_byte_index(text, first);
    let end = view::char_byte_index(text, last);
    let visible = &text[start..end];
    let visible_w = p.text_width(font, visible);
    let draw_x = if center_text {
        x + ((w - (visible_w + caret_w)) / 2).max(5)
    } else {
        x + 5
    };
    let baseline = y + h - 7;
    if let Some(anchor) = anchor {
        let (sel_start, sel_end) = if anchor <= cursor {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        let from = sel_start.max(first).min(last);
        let to = sel_end.max(first).min(last);
        if to > from {
            let from_byte = view::char_byte_index(text, from);
            let to_byte = view::char_byte_index(text, to);
            let x0 = draw_x + p.text_width(font, &text[start..from_byte]);
            let x1 = draw_x + p.text_width(font, &text[start..to_byte]);
            p.fill(x0, y + 4, (x1 - x0).max(1), h - 8, SELECT);
        }
    }
    p.text(font, draw_x, baseline, visible, TEXT);
    let cursor = cursor.clamp(first, last);
    let cursor_byte = view::char_byte_index(text, cursor);
    let caret_x = draw_x + p.text_width(font, &text[start..cursor_byte]);
    p.fill(caret_x, y + 4, caret_w, h - 8, TEXT);
}
