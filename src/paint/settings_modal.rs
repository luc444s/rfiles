use super::*;
pub(crate) fn draw_settings_dropdown(
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    rect: Rect,
    label: &str,
    open: bool,
) {
    p.rounded_border(
        rect.x,
        rect.y,
        rect.w as i32,
        rect.h as i32,
        0,
        1,
        if open { ACCENT } else { BORDER },
        if open { SELECT } else { FIELD },
    );
    p.text_fit(
        &fonts.body,
        rect.x + 14,
        rect.y + 21,
        label,
        (rect.w as i32 - 46).max(1),
        TEXT,
    );
    draw_svg_icon(
        p,
        ICON_CHEVRON_DOWN,
        (rect.x + rect.w as i32 - 18) as f32,
        rect.y as f32 + 16.0,
        16.0,
        2.0,
        TEXT,
    );
}

pub(crate) fn draw_settings_modal(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
    let Some(modal) = state.settings.clone() else {
        return;
    };
    let r = settings::modal_rect(&state.layout);
    let surface = p.palette.surface;
    p.rounded_border(r.x, r.y, r.w as i32, r.h as i32, 0, 1, BORDER, surface);
    p.text(&fonts.title, r.x + 24, r.y + 32, "Settings", TEXT);
    let subtitle = if modal.section == settings::SettingsSection::Appearance {
        match modal.theme_tab {
            settings::ThemeTab::Themes => "Themes",
            settings::ThemeTab::Colors => "Themes / Colors",
            settings::ThemeTab::Icons => "Themes / Icons",
        }
    } else {
        modal.section.label()
    };
    p.text(&fonts.small, r.x + 24, r.y + 51, subtitle, MUTED);
    let close = settings::close_rect(r);
    p.rounded(close.x, close.y, close.w as i32, close.h as i32, 0, FIELD);
    draw_x(
        p,
        close.x as f32 + close.w as f32 / 2.0,
        close.y as f32 + close.h as f32 / 2.0,
        13.0,
        MUTED,
    );
    p.fill(
        r.x + 16,
        r.y + settings::HEADER_H - 6,
        r.w.saturating_sub(32) as i32,
        1,
        BORDER,
    );
    for (index, section) in settings::SettingsSection::ALL.into_iter().enumerate() {
        let item = settings::nav_item_rect(r, index);
        let active = if section == settings::SettingsSection::Appearance {
            modal.section == section && modal.theme_tab == settings::ThemeTab::Themes
        } else {
            section == modal.section
        };
        if active {
            p.rounded(item.x, item.y, item.w as i32, item.h as i32, 0, SELECT);
            p.rounded_border(
                item.x,
                item.y,
                item.w as i32,
                item.h as i32,
                0,
                1,
                ACCENT,
                SELECT,
            );
        }
        p.text_fit(
            &fonts.body,
            item.x + 16,
            item.y + 22,
            section.label(),
            item.w as i32 - 24,
            if active { TEXT } else { MUTED },
        );
    }
    for tab in [settings::ThemeTab::Colors, settings::ThemeTab::Icons] {
        let item = settings::theme_subitem_rect(r, tab);
        let active = modal.section == settings::SettingsSection::Appearance
            && modal.theme_tab == tab;
        if active {
            p.rounded(item.x, item.y, item.w as i32, item.h as i32, 0, SELECT);
            p.rounded_border(
                item.x,
                item.y,
                item.w as i32,
                item.h as i32,
                0,
                1,
                ACCENT,
                SELECT,
            );
        }
        p.text_fit(
            &fonts.small,
            item.x + 12,
            item.y + 21,
            tab.label(),
            item.w as i32 - 16,
            if active { TEXT } else { MUTED },
        );
    }

    let clip = settings::content_clip_rect(r);
    p.fill(clip.x, clip.y, 1, clip.h as i32, BORDER);
    let scale = p.scale;
    let saved_region_y = p.region.y;
    p.canvas.clip(Rect::new(
        ((clip.x - p.region.x) * scale as i32).max(0),
        ((clip.y - p.region.y) * scale as i32).max(0),
        clip.w.saturating_mul(scale),
        clip.h.saturating_mul(scale),
    ));
    p.region.y = r.y + modal.scroll();
    match modal.section {
        settings::SettingsSection::Appearance => {
            match modal.theme_tab {
                settings::ThemeTab::Themes => draw_settings_section_appearance(state, p, fonts, &modal, r),
                settings::ThemeTab::Colors => draw_settings_colors(state, p, fonts, &modal, r),
                settings::ThemeTab::Icons => draw_settings_icons(state, p, fonts, &modal, r),
            }
        }
        settings::SettingsSection::View => draw_settings_section_view(state, p, fonts, r),
        settings::SettingsSection::Thumbnails => {
            draw_settings_section_thumbnails(state, p, fonts, r)
        }
        settings::SettingsSection::Apps => draw_settings_section_apps(state, p, fonts, r),
        settings::SettingsSection::Window => draw_settings_section_window(state, p, fonts, r),
        settings::SettingsSection::Update => draw_settings_section_updates(state, p, fonts, r),
    }
    p.region.y = saved_region_y;
    p.canvas.clip(Rect::new(
        0,
        0,
        p.region.w.saturating_mul(scale),
        p.region.h.saturating_mul(scale),
    ));
    if modal.section == settings::SettingsSection::Appearance
        && modal.theme_tab == settings::ThemeTab::Icons
    {
        if modal.icon_editor {
            draw_settings_icon_editor(state, p, fonts, &modal, r);
        }
        if let Some(dialog) = modal.icon_color.as_ref() {
            draw_settings_icon_color(p, fonts, dialog, r);
        }
    }
    let max_page = if modal.section == settings::SettingsSection::Appearance {
        settings::tab_max_scroll(r, modal.theme_tab)
    } else { settings::max_scroll(r, modal.section) };
    if max_page > 0 {
        let track_top = clip.y + 8;
        let track_h = (clip.h as i32 - 16).max(1);
        let thumb_h = (track_h as i64 * clip.h as i64 / (clip.h as i64 + max_page as i64))
            .clamp(24, track_h as i64) as i32;
        let travel = (track_h - thumb_h).max(0);
        let thumb_y = track_top + modal.scroll() * travel / max_page.max(1);
        p.rounded(r.x + r.w as i32 - 10, track_top, 3, track_h, 0, FIELD);
        p.rounded(r.x + r.w as i32 - 10, thumb_y, 3, thumb_h, 0, ACCENT);
    }
    let done = settings::done_rect(r);
    p.fill(
        r.x + 20,
        done.y - 12,
        r.w.saturating_sub(40) as i32,
        1,
        BORDER,
    );
    #[cfg(not(windows))]
    {
        let default_button = settings::default_button_rect(r);
        p.rounded(
            default_button.x,
            default_button.y,
            default_button.w as i32,
            default_button.h as i32,
            0,
            FIELD,
        );
        let default_label = "Set as default";
        let default_w = p.text_width(&fonts.body, default_label);
        p.text(
            &fonts.body,
            default_button.x + (default_button.w as i32 - default_w) / 2,
            default_button.y + 20,
            default_label,
            TEXT,
        );
    }
    p.rounded(done.x, done.y, done.w as i32, done.h as i32, 0, ACCENT);
    let done_w = p.text_width(&fonts.body, "Done");
    p.text_on_accent(
        &fonts.body,
        done.x + (done.w as i32 - done_w) / 2,
        done.y + 20,
        "Done",
    );
    let appearance_scroll = modal.theme_tab_scroll[settings::ThemeTab::Themes.index()];
    if modal.theme_dropdown_open {
        let total = crate::theme::Theme::count();
        let popup = settings::theme_popup_rect(&state.layout, r, modal.scroll(), total);
        p.rounded_border(
            popup.x,
            popup.y,
            popup.w as i32,
            popup.h as i32,
            0,
            1,
            BORDER,
            surface,
        );
        for row in 0..total.min(settings::ICON_POPUP_ROWS) {
            let index = modal.theme_list_offset + row;
            let Some(theme) = crate::theme::Theme::at(index) else { break; };
            let option = settings::icon_popup_option_rect(popup, row);
            if theme == state.theme {
                p.rounded(option.x, option.y, option.w as i32, option.h as i32, 0, SELECT);
            }
            let palette = theme.palette();
            p.circle(option.x + 12, option.y + 8, 10, palette.accent);
            p.text_fit(
                &fonts.body,
                option.x + 32,
                option.y + 19,
                theme.label(),
                option.w as i32 - 42,
                TEXT,
            );
        }
    }
    if modal.font_dropdown_open {
        let popup = settings::font_popup_rect(
            &state.layout,
            r,
            appearance_scroll,
            crate::font::FontChoice::ALL.len(),
        );
        p.rounded_border(
            popup.x,
            popup.y,
            popup.w as i32,
            popup.h as i32,
            0,
            1,
            BORDER,
            surface,
        );
        let search = settings::font_popup_search_rect(popup);
        p.rounded_border(
            search.x,
            search.y,
            search.w as i32,
            search.h as i32,
            0,
            1,
            ACCENT,
            FIELD,
        );
        let search_text = if modal.font_search.is_empty() {
            "Search fonts...".to_string()
        } else {
            format!("{}|", modal.font_search)
        };
        p.text_fit(
            &fonts.small,
            search.x + 10,
            search.y + 19,
            &search_text,
            search.w as i32 - 20,
            if modal.font_search.is_empty() {
                MUTED
            } else {
                TEXT
            },
        );
        let matches = settings::filtered_fonts(&modal.font_search);
        if matches.is_empty() {
            p.text(&fonts.small, popup.x + 14, search.y + 43, "No fonts", MUTED);
        }
        for (index, choice) in matches.into_iter().enumerate() {
            let row = settings::font_popup_option_rect(popup, index);
            if state.font_choice == choice {
                p.rounded(row.x, row.y, row.w as i32, row.h as i32, 0, SELECT);
            }
            p.text_fit(
                &fonts.body,
                row.x + 12,
                row.y + 19,
                choice.label(),
                row.w as i32 - 24,
                TEXT,
            );
        }
    }
    if modal.icon_dropdown_open {
        let total = settings::icon_option_count(&modal);
        let popup = settings::icon_popup_rect_tab(&state.layout, r, modal.scroll(), total, modal.theme_tab);
        p.rounded_border(
            popup.x,
            popup.y,
            popup.w as i32,
            popup.h as i32,
            0,
            1,
            BORDER,
            surface,
        );
        let selected_index = settings::icon_selected_index(&modal);
        for row in 0..total.min(settings::ICON_POPUP_ROWS) {
            let index = modal.icon_list_offset + row;
            let label = if index == 0 {
                "Native".to_string()
            } else {
                modal.icon_packs[index - 1]
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            };
            let option = settings::icon_popup_option_rect(popup, row);
            if index == selected_index {
                p.rounded(option.x, option.y, option.w as i32, option.h as i32, 0, SELECT);
            }
            p.text_fit(
                &fonts.body,
                option.x + 12,
                option.y + 19,
                &label,
                option.w as i32 - 24,
                TEXT,
            );
        }
    }
}
