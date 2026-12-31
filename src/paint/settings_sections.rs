use super::*;
pub(crate) fn draw_settings_icons(
    _state: &Files,p: &mut Painter<'_, '_>,fonts: &Fonts,
    modal: &settings::SettingsModal,r: Rect,
) {
    use settings::icons as i;
    let pack = i::pack(r);
    let selected = settings::icon_selected_index(modal);
    let name = if selected == 0 { "Native" } else {
        modal.icon_packs[selected-1].file_name().and_then(|n|n.to_str()).unwrap_or("Unknown")
    };
    draw_settings_dropdown(p,fonts,pack,name,modal.icon_dropdown_open);
    for (index,label) in ["New pack","Import pack...","Delete pack","Geometrize native set...","Restore Native"].iter().enumerate() {
        let rect = i::action(r,index);
        let rect = if index >= 3 {
            Rect::new(settings::content_x(r)+(index as i32-3)*206,settings::content_y(r)+980,198,32)
        } else { rect };
        p.rounded(rect.x,rect.y,rect.w as i32,rect.h as i32,0,FIELD);
        p.text_fit(&fonts.small,rect.x+8,rect.y+20,label,rect.w as i32-12,TEXT);
    }
    for index in 0..25 {
        let rect = i::tile(r,index);
        p.rounded(rect.x,rect.y,rect.w as i32,rect.h as i32,0,
            if index == modal.icon_role { SELECT } else { FIELD });
        if index == 24 {
            for step in (0..rect.w as i32).step_by(12) {
                p.fill(rect.x+step,rect.y,(rect.w as i32-step).min(6),1,ACCENT);
                p.fill(rect.x+step,rect.y+rect.h as i32-1,(rect.w as i32-step).min(6),1,ACCENT);
            }
            for step in (0..rect.h as i32).step_by(12) {
                p.fill(rect.x,rect.y+step,1,(rect.h as i32-step).min(6),ACCENT);
                p.fill(rect.x+rect.w as i32-1,rect.y+step,1,(rect.h as i32-step).min(6),ACCENT);
            }
            p.text(&fonts.title,rect.x+rect.w as i32/2-7,rect.y+48,"+",ACCENT);
            p.text_fit(&fonts.small,rect.x+8,rect.y+87,"Add SVG",rect.w as i32-16,TEXT);
            continue;
        }
        let effective = crate::external_icons::draw_gallery(p,rect.x+rect.w as i32/2-23,rect.y+8,46,index);
        if !effective {
            if index == 0 {
                draw_grid_icon(p,rect.x+rect.w as i32/2,rect.y+10,44,"",true,false,false);
            } else if index < 14 {
                use crate::file_icons::FileIconKind as K;
                let kind = [K::Archive,K::Code,K::Config,K::Doc,K::Docx,K::Generic,K::Pdf,
                    K::Ppt,K::Pptx,K::Txt,K::Xls,K::Xlsx,K::Image][index-1];
                crate::file_icons::draw(p,rect.x+rect.w as i32/2-22,rect.y+10,44,kind,false,false);
            } else {
                use crate::fs::PlaceKind as K;
                let kind = [K::Home,K::Desktop,K::Documents,K::Downloads,K::Pictures,
                    K::Music,K::Videos,K::RecycleBin,K::ThisPc,K::Partition][index-14];
                draw_side_icon(p,rect.x+rect.w as i32/2-8,rect.y+22,kind);
            }
        } else {
            p.circle(rect.x+rect.w as i32-11,rect.y+5,6,ACCENT);
        }
        p.text_fit(&fonts.small,rect.x+5,rect.y+83,crate::custom_icons::ROLES[index],rect.w as i32-10,TEXT);
    }
    let editor = i::editor(r);
    p.rounded(editor.x,editor.y,editor.w as i32,editor.h as i32,0,FIELD);
    p.text(&fonts.body,editor.x+12,editor.y+26,crate::custom_icons::ROLES[modal.icon_role],TEXT);
    if !crate::external_icons::draw_gallery(p,editor.x+24,editor.y+34,96,modal.icon_role) {
        if modal.icon_role == 0 {
            draw_grid_icon(p,editor.x+72,editor.y+40,88,"",true,false,false);
        } else if modal.icon_role < 14 {
            use crate::file_icons::FileIconKind as K;
            let kind = [K::Archive,K::Code,K::Config,K::Doc,K::Docx,K::Generic,K::Pdf,
                K::Ppt,K::Pptx,K::Txt,K::Xls,K::Xlsx,K::Image][modal.icon_role-1];
            crate::file_icons::draw(p,editor.x+28,editor.y+40,88,kind,false,false);
        } else {
            use crate::fs::PlaceKind as K;
            let kind = [K::Home,K::Desktop,K::Documents,K::Downloads,K::Pictures,
                K::Music,K::Videos,K::RecycleBin,K::ThisPc,K::Partition][modal.icon_role-14];
            draw_side_icon(p,editor.x+64,editor.y+72,kind);
        }
    }
    for (index,label) in ["Replace SVG","Original","Theme text color","Single color","Map colors","Geometrize","Restore native"].iter().enumerate() {
        let rect = i::editor_action(r,index);
        p.rounded(rect.x,rect.y,rect.w as i32,rect.h as i32,0,SELECT);
        p.text_fit(&fonts.small,rect.x+8,rect.y+21,label,rect.w as i32-12,TEXT);
    }
}

fn draw_color_marker(
    p: &mut Painter<'_, '_>,
    x: f32,
    y: f32,
    fill: rgui_core::Color,
) {
    let cx = x.round() as i32;
    let cy = y.round() as i32;
    p.rounded(cx - 5, cy - 5, 11, 11, 0, rgui_core::Color::rgb(255, 255, 255));
    p.rounded(cx - 4, cy - 4, 9, 9, 0, rgui_core::Color::rgb(0, 0, 0));
    p.rounded(cx - 3, cy - 3, 7, 7, 0, fill);
}

fn draw_hue_marker(p: &mut Painter<'_, '_>, hue: Rect, h: f32) {
    let x = hue.x + (h.rem_euclid(1.0) * (hue.w.saturating_sub(1)) as f32).round() as i32;
    let top = hue.y - 3;
    let height = hue.h as i32 + 6;
    p.fill(x - 2, top, 5, height, rgui_core::Color::rgb(255, 255, 255));
    p.fill(x - 1, top + 1, 3, height - 2, rgui_core::Color::rgb(0, 0, 0));
}

pub(crate) fn draw_settings_icon_color(
    p: &mut Painter<'_, '_>,fonts: &Fonts,dialog: &settings::IconColorDialog,r: Rect,
) {
    let rect = settings::icons::dialog(r);
    p.rounded_border(rect.x,rect.y,rect.w as i32,rect.h as i32,0,1,ACCENT,p.palette.surface);
    p.text(&fonts.body,rect.x+18,rect.y+26,
        if dialog.mode == 3 { "Map colors" } else { "Single color" },TEXT);
    if dialog.mode == 3 {
        p.text_fit(&fonts.body,rect.x+18,rect.y+80,&dialog.source,rect.w as i32-40,TEXT);
        p.text_fit(&fonts.body,rect.x+18,rect.y+126,&dialog.target,rect.w as i32-40,TEXT);
        p.text(&fonts.small,rect.x+18,rect.y+160,"Click source to cycle; destination: hex or theme role",MUTED);
    } else {
        let value = crate::theme::colors::parse_hex(&dialog.hex).unwrap_or(rgui_core::Color::rgb(88,166,224));
        let (h,s,v) = settings::colors::to_hsv(value);
        for row in 0..12 {
            for column in 0..20 {
                p.fill(rect.x+18+column*8,rect.y+52+row*8,8,8,
                    settings::colors::from_hsv(h,column as f32/19.0,1.0-row as f32/11.0));
            }
        }
        for column in 0..40 {
            p.fill(rect.x+18+column*4,rect.y+158,4,14,
                settings::colors::from_hsv(column as f32/40.0,1.0,1.0));
        }
        let sv = Rect::new(rect.x+18, rect.y+52, 160, 96);
        draw_color_marker(
            p,
            sv.x as f32 + s * 159.0,
            sv.y as f32 + (1.0 - v) * 95.0,
            value,
        );
        draw_hue_marker(p, Rect::new(rect.x+18, rect.y+158, 160, 14), h);
        p.rounded(rect.x+188,rect.y+52,80,52,0,value);
        p.text(&fonts.body,rect.x+188,rect.y+142,&dialog.hex,TEXT);
    }
    p.text_fit(&fonts.small,rect.x+18,rect.y+232,&dialog.error,rect.w as i32-40,p.palette.error);
    for (index,label) in ["Apply","Cancel"].iter().enumerate() {
        let button = settings::icons::dialog_button(r,index);
        p.rounded(button.x,button.y,button.w as i32,button.h as i32,0,SELECT);
        p.text(&fonts.body,button.x+10,button.y+23,label,TEXT);
    }
}

pub(crate) fn draw_settings_colors(
    state: &Files, p: &mut Painter<'_, '_>, fonts: &Fonts,
    modal: &settings::SettingsModal, r: Rect,
) {
    use settings::colors as c;
    let header = c::header(r);
    p.text_fit(&fonts.body, header.x, header.y + 20, state.theme.label(), 160, TEXT);
    let reset = c::reset(r);
    p.rounded(reset.x, reset.y, reset.w as i32, reset.h as i32, 0, FIELD);
    p.text_fit(&fonts.small, reset.x + 6, reset.y + 20, "Reset to theme", reset.w as i32 - 10, TEXT);
    for (index,name) in crate::theme::Palette::ROLES.iter().enumerate() {
        let rect = c::role(r,index);
        p.rounded(rect.x,rect.y,rect.w as i32,rect.h as i32,0,
            if modal.color_role == index { SELECT } else { FIELD });
        let color = state.palette.get(index).unwrap();
        p.rounded(rect.x+5,rect.y+5,22,20,0,color);
        p.text_fit(&fonts.small,rect.x+34,rect.y+20,name,rect.w as i32-120,TEXT);
        let mut hex = [0u8; 7];
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        hex[0] = b'#';
        for (channel,value) in [color.r,color.g,color.b].into_iter().enumerate() {
            hex[1+channel*2] = DIGITS[(value >> 4) as usize];
            hex[2+channel*2] = DIGITS[(value & 15) as usize];
        }
        p.text_fit_right(&fonts.small,rect.x+rect.w as i32-7,rect.y+20,
            std::str::from_utf8(&hex).unwrap(),72,MUTED);
    }
    let selected = state.palette.get(modal.color_role).unwrap();
    p.text(&fonts.body,settings::content_x(r),settings::content_y(r)+505,
        crate::theme::Palette::ROLES[modal.color_role],TEXT);
    p.rounded(settings::content_x(r)+120, settings::content_y(r)+485,40,36,0,selected);
    p.text_fit(&fonts.body,settings::content_x(r)+184,settings::content_y(r)+505,
        "Example text / selected role",settings::content_w(r)-184,selected);
    let sv = c::sv(r);
    let h = modal.color_hue;
    // Coarse fixed grid: bounded work, no allocation while painting.
    for yy in 0..12 {
        for xx in 0..20 {
            p.fill(sv.x+xx*8,sv.y+yy*8,8,8,c::from_hsv(h,xx as f32/19.0,1.0-yy as f32/11.0));
        }
    }
    let (_, selected_s, selected_v) = c::to_hsv(selected);
    draw_color_marker(
        p,
        sv.x as f32 + selected_s * (sv.w.saturating_sub(1)) as f32,
        sv.y as f32 + (1.0 - selected_v) * (sv.h.saturating_sub(1)) as f32,
        selected,
    );
    let hue = c::hue(r);
    for xx in 0..40 { p.fill(hue.x+xx*4,hue.y,4,14,c::from_hsv(xx as f32/40.0,1.0,1.0)); }
    draw_hue_marker(p, hue, h);
    for (index,value) in [selected.r,selected.g,selected.b].into_iter().enumerate() {
        let rect = c::slider(r,index);
        p.rounded(rect.x,rect.y,rect.w as i32,rect.h as i32,0,FIELD);
        if modal.color_keyboard_control == index+3 {
            p.rounded_border(rect.x,rect.y,rect.w as i32,rect.h as i32,0,1,ACCENT,FIELD);
        }
        p.fill(rect.x+2,rect.y+2,((rect.w as i32-4)*value as i32/255).max(1),rect.h as i32-4,ACCENT);
        p.text(&fonts.small,rect.x+6,rect.y+16,["R","G","B"][index],TEXT);
    }
    for (rect,label) in [(c::hex(r),if modal.color_hex_focus { modal.color_hex.as_str() } else { "Hex #RRGGBB" }),
        (c::apply(r),"Apply"),(c::revert(r),"Revert")] {
        p.rounded(rect.x,rect.y,rect.w as i32,rect.h as i32,0,FIELD);
        p.text_fit(&fonts.small,rect.x+8,rect.y+21,label,rect.w as i32-12,TEXT);
    }
}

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
    let manage = settings::appearance::manage_rect(r);
    p.rounded(manage.x,manage.y,manage.w as i32,manage.h as i32,0,FIELD);
    p.text(&fonts.small,manage.x+10,manage.y+20,"Manage...",TEXT);
    if state.palette.get(0) != state.theme.palette().get(0)
        || (1..22).any(|index|state.palette.get(index)!=state.theme.palette().get(index)) {
        p.text(&fonts.small,settings::content_x(r),settings::content_y(r)+416,"Custom colors active",TEXT);
        for (rect,label) in [(settings::appearance::colors_edit_rect(r),"Edit"),
            (settings::appearance::colors_reset_rect(r),"Reset")] {
            p.rounded(rect.x,rect.y,rect.w as i32,rect.h as i32,0,FIELD);
            p.text(&fonts.small,rect.x+12,rect.y+20,label,TEXT);
        }
    }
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
