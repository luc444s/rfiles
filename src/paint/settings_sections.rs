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
}

pub(crate) fn draw_settings_icon_editor(
    _state: &Files, p: &mut Painter<'_, '_>, fonts: &Fonts,
    modal: &settings::SettingsModal, r: Rect,
) {
    use settings::icons as i;
    let editor = i::editor(r);
    p.rounded_border(editor.x, editor.y, editor.w as i32, editor.h as i32, 0, 2,
        ACCENT, p.palette.surface);
    let role = modal.icon_role;
    p.text(&fonts.body, editor.x + 20, editor.y + 32,
        crate::custom_icons::ROLES[role], TEXT);
    let close = i::editor_close(r);
    p.rounded(close.x, close.y, close.w as i32, close.h as i32, 0, FIELD);
    p.text_fit(&fonts.small, close.x + 11, close.y + 21, "X", close.w as i32 - 16, TEXT);
    let preview = Rect::new(editor.x + 22, editor.y + 48, 124, 132);
    p.rounded(preview.x, preview.y, preview.w as i32, preview.h as i32, 0, FIELD);
    if !crate::external_icons::draw_gallery(
        p, preview.x + 16, preview.y + 18, 92, role,
    ) {
        if role == 0 {
            draw_grid_icon(p, preview.x + 62, preview.y + 24, 88, "", true, false, false);
        } else if role < 14 {
            use crate::file_icons::FileIconKind as K;
            let kind = [K::Archive,K::Code,K::Config,K::Doc,K::Docx,K::Generic,K::Pdf,
                K::Ppt,K::Pptx,K::Txt,K::Xls,K::Xlsx,K::Image][role - 1];
            crate::file_icons::draw(p, preview.x + 18, preview.y + 24, 88, kind, false, false);
        } else {
            use crate::fs::PlaceKind as K;
            let kind = [K::Home,K::Desktop,K::Documents,K::Downloads,K::Pictures,
                K::Music,K::Videos,K::RecycleBin,K::ThisPc,K::Partition][role - 14];
            draw_side_icon(p, preview.x + 54, preview.y + 56, kind);
        }
    }
    let info_x = preview.x + preview.w as i32 + 20;
    p.text(&fonts.small, info_x, editor.y + 78, "Icon options", MUTED);
    p.text_fit(&fonts.body, info_x, editor.y + 104,
        crate::custom_icons::ROLES[role], editor.x + editor.w as i32 - info_x - 20, TEXT);
    for (index,label) in ["Replace SVG","Original","Theme text color","Single color",
        "Map colors","Geometrize","Restore native"].iter().enumerate() {
        let rect = i::editor_action(r, index);
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, SELECT);
        p.rounded_border(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, 1, BORDER, SELECT);
        p.text_fit(&fonts.small, rect.x + 10, rect.y + 22, label, rect.w as i32 - 16, TEXT);
    }
}

fn blend_color(a: rgui_core::Color, b: rgui_core::Color, t: f32) -> rgui_core::Color {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    rgui_core::Color::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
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
    p.text_fit(&fonts.body, header.x, header.y + 20, state.theme.label(), 138, TEXT);
    let new_theme = c::new_theme(r);
    p.rounded(new_theme.x, new_theme.y, new_theme.w as i32, new_theme.h as i32, 0, FIELD);
    p.text_fit(&fonts.small, new_theme.x + 8, new_theme.y + 20, "New theme",
        new_theme.w as i32 - 12, TEXT);
    let reset = c::reset(r);
    p.rounded(reset.x, reset.y, reset.w as i32, reset.h as i32, 0, FIELD);
    p.text_fit(&fonts.small, reset.x + 8, reset.y + 20, "Reset to theme",
        reset.w as i32 - 12, TEXT);
    let toggle = c::json_toggle(r);
    p.rounded(toggle.x, toggle.y, toggle.w as i32, toggle.h as i32, 0, FIELD);
    if modal.color_json_mode {
        p.rounded(toggle.x + 3, toggle.y + 3, toggle.w as i32 - 6, toggle.h as i32 - 6, 0, SELECT);
        p.rounded_border(toggle.x, toggle.y, toggle.w as i32, toggle.h as i32, 0, 1, ACCENT, SELECT);
    }
    p.text_fit(&fonts.small, toggle.x + 10, toggle.y + 20, "JSON mode",
        toggle.w as i32 - 52, TEXT);
    p.text_fit_right(&fonts.small, toggle.x + toggle.w as i32 - 10, toggle.y + 20,
        if modal.color_json_mode { "On" } else { "Off" }, 34,
        if modal.color_json_mode { ACCENT } else { MUTED });
    if modal.color_json_mode {
        let editor = c::json_editor(r);
        p.rounded_border(editor.x, editor.y, editor.w as i32, editor.h as i32, 0, 1,
            if modal.color_json_focus { ACCENT } else { BORDER }, FIELD);
        let lines: Vec<&str> = modal.color_json_text.split('\n').collect();
        let cursor = modal.color_json_cursor.min(modal.color_json_text.chars().count());
        let before: String = modal.color_json_text.chars().take(cursor).collect();
        let cursor_line = before.chars().filter(|ch| *ch == '\n').count();
        let cursor_col = before.rsplit('\n').next().map_or(0, |line| line.chars().count());
        let visible = (((editor.h as i32 - 16) / 18).max(1)) as usize;
        let max_scroll = lines.len().saturating_sub(visible);
        let scroll = modal.color_json_scroll.min(max_scroll);
        let selection = crate::settings::colors::json_selection_range(
            &modal.color_json_text,
            modal.color_json_anchor,
            cursor,
        );
        let mut line_starts = Vec::with_capacity(lines.len());
        let mut char_offset = 0;
        for line in &lines {
            line_starts.push(char_offset);
            char_offset += line.chars().count() + 1;
        }
        for row in 0..visible {
            let line_index = scroll + row;
            let Some(line) = lines.get(line_index) else { break; };
            let y = editor.y + 20 + row as i32 * 18;
            let line_start = line_starts[line_index];
            let line_len = line.chars().count();
            if let Some((sel_start, sel_end)) = selection {
                if sel_end > line_start && sel_start <= line_start + line_len {
                    let from = sel_start.saturating_sub(line_start).min(line_len);
                    let to = sel_end.saturating_sub(line_start).min(line_len);
                    let prefix_from: String = line.chars().take(from).collect();
                    let prefix_to: String = line.chars().take(to).collect();
                    let x1 = editor.x + 10 + p.text_width(&fonts.small, &prefix_from);
                    let mut width = p.text_width(&fonts.small, &prefix_to)
                        + editor.x + 10 - x1;
                    if to == line_len && sel_end > line_start + line_len {
                        width += 5;
                    }
                    if width < 2 && sel_start < line_start + line_len + 1 {
                        width = 4;
                    }
                    let selection_color = blend_color(p.palette.field, p.palette.accent, 0.42);
                    p.fill(x1, y - 10, width.max(2), 14, selection_color);
                }
            }
            p.text_fit(&fonts.small, editor.x + 10, y, line, editor.w as i32 - 26, TEXT);
            if modal.color_json_focus && line_index == cursor_line {
                let prefix: String = line.chars().take(cursor_col).collect();
                let x = editor.x + 10 + p.text_width(&fonts.small, &prefix);
                p.fill(x, y - 10, 2, 14, ACCENT);
            }
        }
        if lines.len() > visible {
            let track = c::json_scroll_track(editor);
            let (thumb, _, _) = c::json_scroll_thumb(editor, lines.len(), scroll);
            p.rounded(track.x, track.y, track.w as i32, track.h as i32, 4, FIELD);
            p.rounded_border(track.x, track.y, track.w as i32, track.h as i32, 4, 1,
                BORDER, FIELD);
            p.rounded(thumb.x, thumb.y, thumb.w as i32, thumb.h as i32, 4, ACCENT);
        }
        let apply = c::json_apply(r);
        let save = c::json_save(r);
        p.rounded(apply.x, apply.y, apply.w as i32, apply.h as i32, 0, SELECT);
        p.text_fit(&fonts.small, apply.x + 8, apply.y + 21, "Apply colors",
            apply.w as i32 - 12, TEXT);
        p.rounded(save.x, save.y, save.w as i32, save.h as i32, 0, SELECT);
        p.text_fit(&fonts.small, save.x + 8, save.y + 21, "Save theme",
            save.w as i32 - 12, TEXT);
        let note_x = save.x + save.w as i32 + 14;
        let note_w = (settings::content_x(r) + settings::content_w(r) - note_x).max(1);
        if modal.color_json_error.is_empty() {
            p.text_fit(&fonts.small, note_x, apply.y + 21,
                "Ctrl+S saves local JSON", note_w, MUTED);
        } else {
            p.text_fit(&fonts.small, note_x, apply.y + 21,
                &modal.color_json_error, note_w, p.palette.error);
        }
        if let Some(position) = modal.color_json_menu {
            let menu = crate::settings::colors::json_menu_rect(r, position, 4);
            p.rounded_border(menu.x, menu.y, menu.w as i32, menu.h as i32, 0, 1,
                ACCENT, p.palette.surface);
            for (index, label) in ["Cut", "Copy", "Paste", "Select all"].iter().enumerate() {
                let item = crate::settings::colors::json_menu_item(menu, index);
                p.text_fit(&fonts.small, item.x + 10, item.y + 20, label,
                    item.w as i32 - 16, TEXT);
            }
        }
        return;
    }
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
    p.text(&fonts.body,settings::content_x(r),settings::content_y(r)+469,
        crate::theme::Palette::ROLES[modal.color_role],TEXT);
    p.rounded(settings::content_x(r)+120, settings::content_y(r)+449,40,36,0,selected);
    p.text_fit(&fonts.body,settings::content_x(r)+184,settings::content_y(r)+469,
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
    draw_settings_dropdown(
        p,
        fonts,
        settings::appearance::theme_control_rect(r),
        state.theme.label(),
        modal.theme_dropdown_open,
    );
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
        p.text(&fonts.small,settings::content_x(r),settings::content_y(r)+254,"Custom colors active",TEXT);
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
