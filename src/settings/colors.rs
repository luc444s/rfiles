use super::*;

pub(crate) fn header(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 8,
        content_w(modal) as u32,
        34,
    )
}
pub(crate) fn new_theme(modal: Rect) -> Rect {
    let head = header(modal);
    Rect::new(head.x + 146, head.y, 108, 30)
}
pub(crate) fn reset(modal: Rect) -> Rect {
    let head = header(modal);
    Rect::new(head.x + 262, head.y, 126, 30)
}
pub(crate) fn json_toggle(modal: Rect) -> Rect {
    let head = header(modal);
    Rect::new(head.x + head.w as i32 - 148, head.y, 148, 30)
}
pub(crate) fn json_editor(modal: Rect) -> Rect {
    Rect::new(
        content_x(modal),
        content_y(modal) + 52,
        content_w(modal) as u32,
        420,
    )
}
pub(crate) fn json_apply(modal: Rect) -> Rect {
    Rect::new(content_x(modal), content_y(modal) + 486, 126, 32)
}
pub(crate) fn json_save(modal: Rect) -> Rect {
    Rect::new(content_x(modal) + 138, content_y(modal) + 486, 132, 32)
}
pub(crate) fn role(modal: Rect, index: usize) -> Rect {
    let width = (content_w(modal) - 10) / 2;
    Rect::new(
        content_x(modal) + (index % 2) as i32 * (width + 10),
        content_y(modal) + 52 + (index / 2) as i32 * 35,
        width as u32,
        31,
    )
}
pub(crate) fn sv(modal: Rect) -> Rect {
    Rect::new(content_x(modal), content_y(modal) + 494, 160, 96)
}
pub(crate) fn hue(modal: Rect) -> Rect {
    Rect::new(content_x(modal), content_y(modal) + 600, 160, 14)
}
pub(crate) fn slider(modal: Rect, channel: usize) -> Rect {
    Rect::new(
        content_x(modal) + 184,
        content_y(modal) + 504 + channel as i32 * 35,
        (content_w(modal) - 194).max(1) as u32,
        22,
    )
}
pub(crate) fn hex(modal: Rect) -> Rect {
    Rect::new(content_x(modal), content_y(modal) + 639, 144, 32)
}
pub(crate) fn apply(modal: Rect) -> Rect {
    Rect::new(content_x(modal) + 154, content_y(modal) + 639, 94, 32)
}
pub(crate) fn revert(modal: Rect) -> Rect {
    Rect::new(content_x(modal) + 258, content_y(modal) + 639, 94, 32)
}

pub(crate) fn json_scroll_track(editor: Rect) -> Rect {
    Rect::new(
        editor.x + editor.w as i32 - 13,
        editor.y + 8,
        8,
        (editor.h as i32 - 16).max(1) as u32,
    )
}

pub(crate) fn json_scroll_thumb(
    editor: Rect,
    lines: usize,
    scroll: usize,
) -> (Rect, usize, usize) {
    let visible = (((editor.h as i32 - 16) / 18).max(1)) as usize;
    let max_scroll = lines.saturating_sub(visible);
    let track = json_scroll_track(editor);
    let thumb_h = (track.h as i64 * visible as i64 / lines.max(1) as i64)
        .clamp(24, track.h as i64) as i32;
    let travel = (track.h as i32 - thumb_h).max(0);
    let thumb_y = if max_scroll == 0 {
        track.y
    } else {
        track.y + (scroll.min(max_scroll) as i32 * travel / max_scroll as i32)
    };
    (
        Rect::new(track.x, thumb_y, track.w, thumb_h as u32),
        max_scroll,
        visible,
    )
}

pub(crate) fn json_cursor_at(
    editor: Rect,
    x: f64,
    y: f64,
    text: &str,
    scroll: usize,
) -> usize {
    let lines: Vec<&str> = text.split('\n').collect();
    let visible = (((editor.h as i32 - 16) / 18).max(1)) as usize;
    let scroll = scroll.min(lines.len().saturating_sub(visible));
    let row = (scroll + ((y - editor.y as f64 - 8.0).max(0.0) / 18.0).floor() as usize)
        .min(lines.len().saturating_sub(1));
    let column = ((x - editor.x as f64 - 10.0).max(0.0) / 7.0).floor() as usize;
    let mut cursor = 0;
    for (index, line) in lines.iter().enumerate() {
        if index == row {
            cursor += column.min(line.chars().count());
            break;
        }
        cursor += line.chars().count() + 1;
    }
    cursor
}

pub(crate) fn json_selection_range(
    text: &str,
    anchor: Option<usize>,
    cursor: usize,
) -> Option<(usize, usize)> {
    let len = text.chars().count();
    let cursor = cursor.min(len);
    let anchor = anchor?.min(len);
    (anchor != cursor).then_some((anchor.min(cursor), anchor.max(cursor)))
}

pub(crate) fn json_replace_range(
    text: &mut String,
    start: usize,
    end: usize,
    replacement: &str,
    cursor: &mut usize,
) {
    let start_byte = text
        .char_indices()
        .nth(start)
        .map_or(text.len(), |(index, _)| index);
    let end_byte = text
        .char_indices()
        .nth(end)
        .map_or(text.len(), |(index, _)| index);
    text.replace_range(start_byte..end_byte.max(start_byte), replacement);
    *cursor = start + replacement.chars().count();
}

pub(crate) fn json_menu_rect(modal: Rect, position: (i32, i32), items: usize) -> Rect {
    let width = 150;
    let height = 8 + items as i32 * 30;
    let min_x = modal.x + 8;
    let max_x = (modal.x + modal.w as i32 - width - 8).max(min_x);
    let min_y = modal.y + 8;
    let max_y = (modal.y + modal.h as i32 - height - 8).max(min_y);
    Rect::new(
        position.0.clamp(min_x, max_x),
        position.1.clamp(min_y, max_y),
        width as u32,
        height as u32,
    )
}

pub(crate) fn json_menu_item(menu: Rect, index: usize) -> Rect {
    Rect::new(
        menu.x + 4,
        menu.y + 4 + index as i32 * 30,
        menu.w.saturating_sub(8),
        28,
    )
}

pub(crate) fn from_hsv(h: f32, s: f32, v: f32) -> rgui_core::Color {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let offset = v - c;
    rgui_core::Color::rgb(
        ((r + offset) * 255.0).round() as u8,
        ((g + offset) * 255.0).round() as u8,
        ((b + offset) * 255.0).round() as u8,
    )
}
pub(crate) fn to_hsv(color: rgui_core::Color) -> (f32, f32, f32) {
    let (r, g, b) = (
        color.r as f32 / 255.0,
        color.g as f32 / 255.0,
        color.b as f32 / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    (h / 6.0, if max == 0.0 { 0.0 } else { delta / max }, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrips_primary_colors_and_tiles_fit() {
        for color in [
            rgui_core::Color::rgb(255, 0, 0),
            rgui_core::Color::rgb(0, 255, 0),
            rgui_core::Color::rgb(0, 0, 255),
        ] {
            let (h, s, v) = to_hsv(color);
            assert_eq!(from_hsv(h, s, v), color);
        }
        let modal = Rect::new(0, 0, 760, 720);
        assert!(
            role(modal, 21).x + role(modal, 21).w as i32 <= content_x(modal) + content_w(modal)
        );
        let right = content_x(modal) + content_w(modal);
        for rect in [new_theme(modal), reset(modal), json_toggle(modal)] {
            assert!(rect.x >= content_x(modal) && rect.x + rect.w as i32 <= right);
        }
        assert!(new_theme(modal).x + (new_theme(modal).w as i32) < reset(modal).x);
        assert!(reset(modal).x + (reset(modal).w as i32) < json_toggle(modal).x);
        let mut text = "abcd\nef".to_owned();
        let mut cursor = 2;
        json_replace_range(&mut text, 1, 3, "XY", &mut cursor);
        assert_eq!(text, "aXYd\nef");
        assert_eq!(cursor, 3);
        assert_eq!(json_selection_range(&text, Some(1), 4), Some((1, 4)));
        assert_eq!(json_selection_range(&text, Some(3), 3), None);
        let editor = json_editor(modal);
        let cursor = json_cursor_at(editor, editor.x as f64 + 10.0 + 14.0,
            editor.y as f64 + 8.0, "abc\ndef", 0);
        assert_eq!(cursor, 2);
        let menu = json_menu_rect(modal, (9999, 9999), 4);
        assert!(menu.x + menu.w as i32 <= modal.x + modal.w as i32);
        assert!(menu.y + menu.h as i32 <= modal.y + modal.h as i32);
    }
}
