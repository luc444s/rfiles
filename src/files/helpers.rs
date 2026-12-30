use super::*;

pub(super) fn inline_selection(edit: &InlineEdit) -> Option<(usize, usize)> {
    let anchor = edit.anchor?;
    let (start, end) = if anchor <= edit.cursor {
        (anchor, edit.cursor)
    } else {
        (edit.cursor, anchor)
    };
    (start != end).then_some((start, end))
}

pub(super) fn inline_delete_selection(edit: &mut InlineEdit) -> bool {
    let Some((start, end)) = inline_selection(edit) else {
        return false;
    };
    let from = view::char_byte_index(&edit.text, start);
    let to = view::char_byte_index(&edit.text, end);
    edit.text.replace_range(from..to, "");
    edit.cursor = start;
    edit.anchor = None;
    true
}

pub(super) fn inline_insert_char(edit: &mut InlineEdit, ch: char) {
    inline_delete_selection(edit);
    let at = view::char_byte_index(&edit.text, edit.cursor);
    edit.text.insert(at, ch);
    edit.cursor += 1;
    edit.anchor = None;
}

pub(super) fn inline_backspace(edit: &mut InlineEdit) {
    if inline_delete_selection(edit) {
        return;
    }
    if edit.cursor > 0 {
        let previous = edit.cursor - 1;
        let from = view::char_byte_index(&edit.text, previous);
        let to = view::char_byte_index(&edit.text, edit.cursor);
        edit.text.replace_range(from..to, "");
        edit.cursor = previous;
    }
}

pub(super) fn inline_delete_forward(edit: &mut InlineEdit) {
    if inline_delete_selection(edit) {
        return;
    }
    let len = edit.text.chars().count();
    if edit.cursor < len {
        let from = view::char_byte_index(&edit.text, edit.cursor);
        let to = view::char_byte_index(&edit.text, edit.cursor + 1);
        edit.text.replace_range(from..to, "");
    }
}

pub(super) fn inline_move_to(edit: &mut InlineEdit, target: usize, extend: bool) {
    let len = edit.text.chars().count();
    let target = target.min(len);
    if extend {
        if edit.anchor.is_none() {
            edit.anchor = Some(edit.cursor);
        }
    } else {
        edit.anchor = None;
    }
    edit.cursor = target;
}

pub(super) fn inline_move_cursor(edit: &mut InlineEdit, delta: isize, extend: bool) {
    let len = edit.text.chars().count() as isize;
    let target = (edit.cursor as isize + delta).clamp(0, len) as usize;
    inline_move_to(edit, target, extend);
}

pub(super) fn inline_move_word(edit: &mut InlineEdit, direction: isize, extend: bool) {
    let chars: Vec<char> = edit.text.chars().collect();
    let len = chars.len() as isize;
    let mut pos = edit.cursor as isize;
    if direction < 0 {
        if pos > 0 {
            pos -= 1;
            while pos > 0 && chars[pos as usize].is_whitespace() {
                pos -= 1;
            }
            while pos > 0 && !chars[(pos - 1) as usize].is_whitespace() {
                pos -= 1;
            }
        }
    } else {
        while pos < len && chars[pos as usize].is_whitespace() {
            pos += 1;
        }
        while pos < len && !chars[pos as usize].is_whitespace() {
            pos += 1;
        }
    }
    inline_move_to(edit, pos as usize, extend);
}

pub(super) fn normalize_command_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !normalized.pop() && !path.is_absolute() {
                    normalized.push("..");
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    if normalized.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        normalized
    }
}

pub(crate) fn evdev_char(code: u32, shift: bool, caps: bool) -> Option<char> {
    let (plain, shifted) = match code {
        2 => ('1', '!'),
        3 => ('2', '@'),
        4 => ('3', '#'),
        5 => ('4', '$'),
        6 => ('5', '%'),
        7 => ('6', '^'),
        8 => ('7', '&'),
        9 => ('8', '*'),
        10 => ('9', '('),
        11 => ('0', ')'),
        12 => ('-', '_'),
        13 => ('=', '+'),
        16 => ('q', 'Q'),
        17 => ('w', 'W'),
        18 => ('e', 'E'),
        19 => ('r', 'R'),
        20 => ('t', 'T'),
        21 => ('y', 'Y'),
        22 => ('u', 'U'),
        23 => ('i', 'I'),
        24 => ('o', 'O'),
        25 => ('p', 'P'),
        26 => ('[', '{'),
        27 => (']', '}'),
        30 => ('a', 'A'),
        31 => ('s', 'S'),
        32 => ('d', 'D'),
        33 => ('f', 'F'),
        34 => ('g', 'G'),
        35 => ('h', 'H'),
        36 => ('j', 'J'),
        37 => ('k', 'K'),
        38 => ('l', 'L'),
        39 => (';', ':'),
        40 => ('\'', '"'),
        41 => ('`', '~'),
        43 => ('\\', '|'),
        44 => ('z', 'Z'),
        45 => ('x', 'X'),
        46 => ('c', 'C'),
        47 => ('v', 'V'),
        48 => ('b', 'B'),
        49 => ('n', 'N'),
        50 => ('m', 'M'),
        51 => (',', '<'),
        52 => ('.', '>'),
        53 => ('/', '?'),
        57 => (' ', ' '),
        _ => return None,
    };
    let use_shift = if plain.is_ascii_alphabetic() {
        shift ^ caps
    } else {
        shift
    };
    Some(if use_shift { shifted } else { plain })
}
