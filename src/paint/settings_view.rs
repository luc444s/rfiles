use super::*;
pub(crate) fn draw_settings_section_view(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    r: Rect,
) {
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::view_label_y(r),
        "VIEW & KEYBOARD",
        TEXT,
    );
    for (index, mode) in [ViewMode::List, ViewMode::Grid].into_iter().enumerate() {
        let rect = settings::view_button_rect(r, index);
        let selected = state.view_mode == mode;
        p.rounded(
            rect.x,
            rect.y,
            rect.w as i32,
            rect.h as i32,
            0,
            if selected { SELECT } else { FIELD },
        );
        if selected {
            p.rounded_border(
                rect.x,
                rect.y,
                rect.w as i32,
                rect.h as i32,
                0,
                1,
                ACCENT,
                SELECT,
            );
        }
        let svg = match mode {
            ViewMode::List => ICON_LIST,
            ViewMode::Grid | ViewMode::ThisPc => ICON_LAYOUT_GRID,
        };
        let label = mode.label();
        let label_w = p.text_width(&fonts.body, label);
        let content_w = 16 + 8 + label_w;
        let start_x = rect.x + (rect.w as i32 - content_w) / 2;
        draw_svg_icon(
            p,
            svg,
            start_x as f32 + 8.0,
            rect.y as f32 + 16.0,
            16.0,
            2.0,
            TEXT,
        );
        p.text(&fonts.body, start_x + 24, rect.y + 21, label, TEXT);
    }
    let vim_rect = settings::view_button_rect(r, 2);
    p.rounded(
        vim_rect.x,
        vim_rect.y,
        vim_rect.w as i32,
        vim_rect.h as i32,
        0,
        if state.vim.enabled { SELECT } else { FIELD },
    );
    if state.vim.enabled {
        p.rounded_border(
            vim_rect.x,
            vim_rect.y,
            vim_rect.w as i32,
            vim_rect.h as i32,
            0,
            1,
            ACCENT,
            SELECT,
        );
    }
    let vim_label = if state.vim.enabled {
        "Vim ON"
    } else {
        "Vim OFF"
    };
    let vim_width = p.text_width(&fonts.body, vim_label);
    p.text(
        &fonts.body,
        vim_rect.x + (vim_rect.w as i32 - vim_width) / 2,
        vim_rect.y + 21,
        vim_label,
        TEXT,
    );
    p.fill(
        settings::content_x(r),
        settings::view::hidden_label_y(r) - 16,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::hidden_label_y(r),
        "HIDDEN FILES",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::view::hidden_label_y(r),
        "Show dotfiles and hidden items",
        300,
        MUTED,
    );
    let hidden_row = settings::view::hidden_row_rect(r);
    p.text(
        &fonts.body,
        hidden_row.x,
        hidden_row.y + 21,
        "Show hidden files",
        TEXT,
    );
    let hidden_switch = settings::view::hidden_switch_rect(r);
    let hidden_on = state.show_hidden;
    let state_label = if hidden_on { "Yes" } else { "No" };
    let state_w = p.text_width(&fonts.body, state_label);
    p.text(
        &fonts.body,
        hidden_switch.x - 10 - state_w,
        hidden_row.y + 21,
        state_label,
        if hidden_on { TEXT } else { MUTED },
    );
    p.rounded_border(
        hidden_switch.x,
        hidden_switch.y,
        hidden_switch.w as i32,
        hidden_switch.h as i32,
        11,
        1,
        if hidden_on { ACCENT } else { BORDER },
        if hidden_on { ACCENT } else { FIELD },
    );
    let knob_d = 14;
    let knob_x = if hidden_on {
        hidden_switch.x + hidden_switch.w as i32 - knob_d - 4
    } else {
        hidden_switch.x + 4
    };
    p.circle(
        knob_x,
        hidden_switch.y + ((hidden_switch.h as i32 - knob_d) / 2),
        knob_d,
        if hidden_on {
            p.palette.on_accent
        } else {
            p.palette.surface
        },
    );
    p.fill(
        settings::content_x(r),
        settings::view::scroll_label_y(r) - 16,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::scroll_label_y(r),
        "SCROLL SPEED",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::view::scroll_label_y(r),
        "Pixels moved per wheel notch",
        300,
        MUTED,
    );
    let speed_minus = settings::scroll_minus_rect(r);
    let speed_value = settings::scroll_value_rect(r);
    let speed_plus = settings::scroll_plus_rect(r);
    for rect in [speed_minus, speed_plus] {
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, FIELD);
    }
    p.text(&fonts.body, speed_minus.x + 10, speed_minus.y + 19, "-", TEXT);
    p.text(&fonts.body, speed_plus.x + 9, speed_plus.y + 19, "+", TEXT);
    let mut speed_text = StackString::new();
    let _ = write!(&mut speed_text, "{} px", state.scroll_speed);
    let speed_w = p.text_width(&fonts.small, speed_text.as_str());
    p.text(
        &fonts.small,
        speed_value.x + (speed_value.w as i32 - speed_w) / 2,
        speed_value.y + 18,
        speed_text.as_str(),
        TEXT,
    );
    p.fill(
        settings::content_x(r),
        settings::view::repeat_label_y(r) - 16,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::repeat_label_y(r),
        "KEY REPEAT",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::view::repeat_label_y(r),
        "Actions per second while holding a key",
        300,
        MUTED,
    );
    let repeat_minus = settings::repeat_minus_rect(r);
    let repeat_value = settings::repeat_value_rect(r);
    let repeat_plus = settings::repeat_plus_rect(r);
    for rect in [repeat_minus, repeat_plus] {
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, FIELD);
    }
    p.text(&fonts.body, repeat_minus.x + 10, repeat_minus.y + 19, "-", TEXT);
    p.text(&fonts.body, repeat_plus.x + 9, repeat_plus.y + 19, "+", TEXT);
    let mut repeat_text = StackString::new();
    let _ = write!(&mut repeat_text, "{} /s", state.key_repeat_rate);
    let repeat_w = p.text_width(&fonts.small, repeat_text.as_str());
    p.text(
        &fonts.small,
        repeat_value.x + (repeat_value.w as i32 - repeat_w) / 2,
        repeat_value.y + 18,
        repeat_text.as_str(),
        TEXT,
    );
    p.fill(
        settings::content_x(r),
        settings::view::notice_label_y(r) - 16,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::notice_label_y(r),
        "NOTIFICATION TIMEOUT",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::view::notice_label_y(r),
        "Seconds before status notifications disappear",
        320,
        MUTED,
    );
    let notice_minus = settings::notice_minus_rect(r);
    let notice_value = settings::notice_value_rect(r);
    let notice_plus = settings::notice_plus_rect(r);
    for rect in [notice_minus, notice_plus] {
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, FIELD);
    }
    p.text(&fonts.body, notice_minus.x + 10, notice_minus.y + 19, "-", TEXT);
    p.text(&fonts.body, notice_plus.x + 9, notice_plus.y + 19, "+", TEXT);
    let mut notice_text = StackString::new();
    let _ = write!(&mut notice_text, "{} s", state.notice_timeout);
    let notice_w = p.text_width(&fonts.small, notice_text.as_str());
    p.text(
        &fonts.small,
        notice_value.x + (notice_value.w as i32 - notice_w) / 2,
        notice_value.y + 18,
        notice_text.as_str(),
        TEXT,
    );
}
