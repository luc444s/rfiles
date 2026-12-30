use super::*;
pub(crate) fn draw_settings_section_appearance(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    modal: &settings::SettingsModal,
    r: Rect,
) {
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::appearance::theme_label_y(r),
        "THEME",
        TEXT,
    );
    if crate::theme::Theme::count() > settings::THEME_ROWS {
        p.text_fit_right(
            &fonts.small,
            settings::content_x(r) + settings::content_w(r),
            settings::appearance::theme_label_y(r),
            "Scroll to see more",
            180,
            MUTED,
        );
    }
    let list = settings::theme_list_rect(r);
    p.rounded(list.x, list.y, list.w as i32, list.h as i32, 0, FIELD);
    for row in 0..settings::THEME_ROWS {
        let Some(theme) = crate::theme::Theme::at(modal.theme_scroll + row) else {
            break;
        };
        let rect = settings::theme_row_rect(r, row);
        let selected = theme == state.theme;
        let inner = Rect::new(
            rect.x + 4,
            rect.y + 2,
            rect.w.saturating_sub(8),
            rect.h.saturating_sub(4),
        );
        if selected {
            p.rounded(inner.x, inner.y, inner.w as i32, inner.h as i32, 0, SELECT);
        }
        let palette = theme.palette();
        p.rounded(rect.x + 8, rect.y + 4, 22, 22, 0, palette.side);
        p.circle(rect.x + 14, rect.y + 10, 10, palette.accent);
        p.text_fit(
            &fonts.body,
            rect.x + 38,
            rect.y + 20,
            theme.label(),
            rect.w as i32 - 50,
            TEXT,
        );
    }
    draw_svg_icon(
        p,
        ICON_TYPE,
        settings::content_x(r) as f32 + 8.0,
        settings::appearance::font_label_y(r) as f32 - 5.0,
        14.0,
        2.0,
        TEXT,
    );
    p.text(
        &fonts.small,
        settings::content_x(r) + 20,
        settings::appearance::font_label_y(r),
        "FONT",
        TEXT,
    );
    draw_settings_dropdown(
        p,
        fonts,
        settings::font_control_rect(r),
        state.font_choice.label(),
        modal.font_dropdown_open,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::appearance::icon_label_y(r),
        "ICON PACK (BETA)",
        TEXT,
    );
    let selected = settings::icon_selected_index(modal);
    let label = if selected == 0 {
        "Native".to_string()
    } else {
        modal.icon_packs[selected - 1]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    draw_settings_dropdown(
        p,
        fonts,
        settings::icon_control_rect(r),
        &label,
        modal.icon_dropdown_open,
    );
}

pub(crate) fn draw_settings_section_thumbnails(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    r: Rect,
) {
    let config = state.thumbnails.config();
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::thumbnails::thumbnails_label_y(r),
        "THUMBNAILS",
        TEXT,
    );
    for (index, quality) in crate::rthumb::config::ThumbnailQuality::ALL
        .into_iter()
        .enumerate()
    {
        let rect = settings::thumb_button_rect(r, index);
        let selected = config.quality == quality;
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
        let label = quality.label();
        let width = p.text_width(&fonts.small, label);
        p.text(
            &fonts.small,
            rect.x + (rect.w as i32 - width) / 2,
            rect.y + 20,
            label,
            TEXT,
        );
    }
    let toggle = settings::disk_toggle_rect(r);
    let disk_on = config.disk_cache;
    p.rounded(
        toggle.x,
        toggle.y,
        toggle.w as i32,
        toggle.h as i32,
        0,
        if disk_on { SELECT } else { FIELD },
    );
    if disk_on {
        p.rounded_border(
            toggle.x,
            toggle.y,
            toggle.w as i32,
            toggle.h as i32,
            0,
            1,
            ACCENT,
            SELECT,
        );
    }
    let disk_label = if disk_on {
        "Disk cache: On"
    } else {
        "Disk cache: Off"
    };
    p.text(
        &fonts.small,
        toggle.x + 12,
        toggle.y + 18,
        disk_label,
        TEXT,
    );
    let minus = settings::disk_minus_rect(r);
    let plus = settings::disk_plus_rect(r);
    let value = settings::disk_value_rect(r);
    for rect in [minus, plus] {
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, FIELD);
    }
    p.text(&fonts.body, minus.x + 10, minus.y + 19, "-", TEXT);
    p.text(&fonts.body, plus.x + 9, plus.y + 19, "+", TEXT);
    let mi_b = config.disk_cache_bytes_clamped() / (1024 * 1024);
    let mut stack = StackString::new();
    let _ = write!(&mut stack, "{mi_b} MiB");
    let bw = p.text_width(&fonts.small, stack.as_str());
    p.text(
        &fonts.small,
        value.x + (value.w as i32 - bw) / 2,
        value.y + 18,
        stack.as_str(),
        if disk_on { TEXT } else { MUTED },
    );
}

pub(crate) fn draw_settings_section_apps(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    r: Rect,
) {
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::apps::apps_label_y(r),
        "DEFAULT APPS",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::apps::apps_label_y(r),
        "Click a row to change",
        180,
        MUTED,
    );
    let app_rows = crate::default_apps::CATEGORIES.len() + 1;
    for index in 0..app_rows {
        let row = settings::app_row_rect(r, index);
        p.rounded(row.x, row.y, row.w as i32, row.h as i32, 0, FIELD);
        let (label, app, has_choices) = if index < crate::default_apps::CATEGORIES.len() {
            (
                crate::default_apps::CATEGORIES[index].label,
                state.default_apps.default_label(index),
                state.default_apps.has_choices(index),
            )
        } else {
            (
                "Terminal",
                state.default_apps.terminal_label(),
                state.default_apps.has_terminal_choices(),
            )
        };
        p.text(&fonts.small, row.x + 10, row.y + 18, label, TEXT);
        p.text_fit_right(
            &fonts.body,
            row.x + row.w as i32 - 12,
            row.y + 19,
            &app,
            (row.w as i32 - 145).max(1),
            if app == "Not set" || !has_choices {
                MUTED
            } else {
                TEXT
            },
        );
    }
}
