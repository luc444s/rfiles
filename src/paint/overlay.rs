use super::*;
pub(crate) fn paint_overlay(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
    if state.preview.is_some() {
        draw_quick_preview(state, p, fonts);
        return;
    }
    if state.search.open && state.search.universal {
        draw_universal_search(state, p, fonts);
        return;
    }
    if state.settings.is_some() {
        draw_settings_modal(state, p, fonts);
        return;
    }
    if let Some(menu) = &state.menu {
        let (main, sub) = menu_rects(menu, &state.layout);
        let draw_box = |p: &mut Painter<'_, '_>,
                        r: Rect,
                        items: &[MenuEntry],
                        hover: Option<usize>| {
            p.rounded_border(
                r.x,
                r.y,
                r.w as i32,
                r.h as i32,
                0,
                1,
                BORDER,
                p.palette.surface,
            );
            let mut yy = r.y + 4;
            for (index, item) in items.iter().enumerate() {
                if hover == Some(index) && item.enabled {
                    p.rounded(r.x + 4, yy, r.w as i32 - 8, MENU_ITEM_H, 0, SELECT);
                }
                let color = if item.enabled { TEXT } else { FAINT };
                let label_x = if let Some(checked) = item.checked {
                    let cx = r.x + 16;
                    let cy = yy + MENU_ITEM_H / 2;
                    let background = if hover == Some(index) && item.enabled {
                        p.palette.select
                    } else {
                        p.palette.surface
                    };
                    p.circle(cx - 6, cy - 6, 12, color);
                    p.circle(cx - 4, cy - 4, 8, background);
                    if checked {
                        p.circle(cx - 3, cy - 3, 6, p.palette.accent);
                    }
                    r.x + 30
                } else {
                    r.x + 12
                };
                let reserved = if item.submenu { 34 } else { 20 }
                    + if item.checked.is_some() { 18 } else { 0 };
                p.text_fit(
                    &fonts.body,
                    label_x,
                    yy + 19,
                    &item.label,
                    (r.w as i32 - reserved - (label_x - r.x)).max(0),
                    color,
                );
                if item.submenu {
                    let cx = r.x + r.w as i32 - 14;
                    let cy = yy + MENU_ITEM_H / 2;
                    draw_svg_icon(
                        p,
                        ICON_CHEVRON_RIGHT,
                        cx as f32,
                        cy as f32,
                        14.0,
                        2.0,
                        color,
                    );
                }
                yy += MENU_ITEM_H;
                if item.separator {
                    p.fill(r.x + 8, yy + 3, r.w as i32 - 16, 1, BORDER);
                    yy += MENU_SEP_H;
                }
            }
        };
        draw_box(p, main, &menu.items, menu.hover);
        if let Some(sub) = sub {
            draw_box(p, sub, &menu.submenu, menu.submenu_hover);
        }
        return;
    }
    let Some(dialog) = &state.dialog else { return };
    let r = dialog_rect(&state.layout, dialog);
    p.rounded_border(
        r.x,
        r.y,
        r.w as i32,
        r.h as i32,
        0,
        1,
        BORDER,
        p.palette.surface,
    );
    p.text(&fonts.title, r.x + 18, r.y + 30, &dialog.title, TEXT);
    let (cancel, ok) = dialog_buttons(&state.layout, dialog);
    if let DialogKind::AppChooser { apps, scroll, .. } = &dialog.kind {
        p.text_fit(
            &fonts.small,
            r.x + 18,
            r.y + 50,
            &dialog.text,
            r.w as i32 - 36,
            MUTED,
        );
        let list = app_chooser_list_rect(&state.layout, dialog);
        let mut shown = 0usize;
        for (index, (_, name)) in apps.iter().enumerate() {
            let row_y = list.y + index as i32 * APP_CHOOSER_ROW_H - *scroll;
            if row_y + APP_CHOOSER_ROW_H <= list.y || row_y >= list.y + list.h as i32 {
                continue;
            }
            shown += 1;
            p.rounded(
                list.x,
                row_y + 1,
                list.w as i32,
                APP_CHOOSER_ROW_H - 4,
                0,
                FIELD,
            );
            p.text_fit(
                &fonts.body,
                list.x + 12,
                row_y + 20,
                name,
                list.w as i32 - 24,
                TEXT,
            );
        }
        let max_scroll = app_chooser_max_scroll(&state.layout, dialog, apps.len());
        if max_scroll > 0 && list.h > 0 {
            let track_top = list.y;
            let track_h = list.h as i32;
            let content_h = (apps.len() as i32 * APP_CHOOSER_ROW_H).max(1);
            let thumb_h = (track_h * track_h / (content_h + max_scroll)).clamp(24, track_h);
            let travel = (track_h - thumb_h).max(0);
            let thumb_y = track_top + (*scroll * travel / max_scroll.max(1));
            p.rounded(r.x + r.w as i32 - 18, track_top, 3, track_h, 0, FIELD);
            p.rounded(r.x + r.w as i32 - 18, thumb_y, 3, thumb_h, 0, ACCENT);
        }
        let _ = shown;
        p.rounded(
            cancel.x,
            cancel.y,
            cancel.w as i32,
            cancel.h as i32,
            0,
            FIELD,
        );
        p.text(&fonts.body, cancel.x + 26, cancel.y + 19, "Cancel", TEXT);
        return;
    }
    let is_props = matches!(dialog.kind, DialogKind::Properties);
    let is_confirm = matches!(dialog.kind, DialogKind::ConfirmUndo);
    if is_props || is_confirm {
        let mut y = r.y + 58;
        for line in &dialog.lines {
            if y > ok.y - 14 {
                break;
            }
            p.text_fit(
                &fonts.small,
                r.x + 18,
                y,
                line,
                r.w as i32 - 36,
                if is_confirm && y == r.y + 58 {
                    Color::rgb(170, 52, 52)
                } else {
                    TEXT
                },
            );
            y += 19;
        }
        if let Some(error) = &dialog.error {
            p.text_fit(
                &fonts.small,
                r.x + 18,
                y,
                error,
                r.w as i32 - 36,
                Color::rgb(170, 52, 52),
            );
        }
    } else {
        let field = Rect::new(r.x + 18, r.y + 48, r.w.saturating_sub(36), 28);
        let field_bg = p.palette.surface;
        p.rounded(
            field.x,
            field.y,
            field.w as i32,
            field.h as i32,
            0,
            field_bg,
        );
        p.rounded_border(
            field.x,
            field.y,
            field.w as i32,
            field.h as i32,
            0,
            1,
            ACCENT,
            field_bg,
        );
        let mut cutoff = 0;
        let cursor = "|";
        while p.text_width(&fonts.body, &dialog.text[cutoff..]) + p.text_width(&fonts.body, cursor)
            > field.w as i32 - 16
        {
            let Some((offset, ch)) = dialog.text[cutoff..].char_indices().next() else {
                break;
            };
            cutoff += offset + ch.len_utf8();
        }
        let mut stack = StackString::new();
        let _ = write!(&mut stack, "{}|", &dialog.text[cutoff..]);
        p.text(&fonts.body, field.x + 8, field.y + 19, stack.as_str(), TEXT);
        if let Some(error) = &dialog.error {
            p.text_fit(
                &fonts.small,
                r.x + 18,
                r.y + 94,
                error,
                r.w as i32 - 36,
                Color::rgb(170, 52, 52),
            );
        }
    }
    p.rounded(
        cancel.x,
        cancel.y,
        cancel.w as i32,
        cancel.h as i32,
        0,
        FIELD,
    );
    p.text(&fonts.body, cancel.x + 26, cancel.y + 19, "Cancel", TEXT);
    p.rounded(ok.x, ok.y, ok.w as i32, ok.h as i32, 0, ACCENT);
    let action = match &dialog.kind {
        DialogKind::Properties | DialogKind::AppChooser { .. } => "Close",
        DialogKind::ConfirmUndo => "Delete Anyway",
        DialogKind::Input { action, .. } => *action,
    };
    let aw = p.text_width(&fonts.body, action);
    p.text_on_accent(
        &fonts.body,
        ok.x + (ok.w as i32 - aw) / 2,
        ok.y + 19,
        action,
    );
}
