use super::*;
pub(crate) fn paint_wrapped_text(
    p: &mut Painter<'_, '_>,
    font: &Strike<'_>,
    x: i32,
    mut y: i32,
    text: &str,
    max_w: i32,
    line_h: i32,
    max_y: i32,
    color: Color,
) -> i32 {
    let mut line = String::new();
    for word in text.split_whitespace() {
        if line.is_empty() {
            line.push_str(word);
            continue;
        }
        let old_len = line.len();
        line.push(' ');
        line.push_str(word);
        if p.text_width(font, &line) > max_w {
            line.truncate(old_len);
            if y <= max_y {
                p.text_fit(font, x, y, &line, max_w, color);
            }
            y += line_h;
            line.clear();
            line.push_str(word);
        }
    }
    if !line.is_empty() {
        if y <= max_y {
            p.text_fit(font, x, y, &line, max_w, color);
        }
        y += line_h;
    }
    y
}

pub(crate) fn paint_confirm_window(
    state: &ConfirmState,
    canvas: &mut Canvas<'_>,
    region: Rect,
    scale: u32,
) {
    let palette = state.theme.palette();
    let mut p = Painter {
        canvas,
        region: Rect::new(0, 0, region.w, region.h),
        scale,
        palette,
    };
    let w = region.w as i32;
    let h = region.h as i32;
    p.fill(0, 0, w, h, LIST_BG);
    p.border_rect(0, 0, w, h, 1, BORDER);

    let (yes, no) = confirm_buttons(Rect::new(0, 0, region.w, region.h));
    let content_bottom = yes.y - 10;

    // Compact folder/file icon with the red deletion cross.
    let icon_x = 22;
    let icon_y = 28;
    if state.is_dir {
        p.rounded(icon_x + 7, icon_y + 2, 27, 11, 0, FOLDER_TAB);
        p.rounded(icon_x, icon_y + 9, 54, 40, 0, FOLDER);
        p.rounded(icon_x + 3, icon_y + 12, 48, 31, 0, Color::rgb(240, 197, 96));
    } else {
        p.rounded(icon_x + 11, icon_y + 2, 32, 46, 0, PAPER_EDGE);
        p.rounded(icon_x + 13, icon_y + 4, 28, 42, 0, PAPER);
        p.fill(icon_x + 19, icon_y + 13, 16, 2, PAPER_EDGE);
        p.fill(icon_x + 19, icon_y + 19, 16, 2, PAPER_EDGE);
    }
    let cross_x = if state.is_dir { icon_x + 35 } else { icon_x + 30 };
    let cross_y = icon_y + 29;
    draw_x(&mut p, cross_x as f32, cross_y as f32, 26.0, Color::rgb(210, 86, 86));

    let text_x = 92;
    let text_w = (w - text_x - 20).max(0);
    let question_bottom = paint_wrapped_text(
        &mut p,
        &state.fonts.body,
        text_x,
        48,
        &state.question,
        text_w,
        20,
        content_bottom,
        TEXT,
    );
    let mut detail_y = question_bottom + 11;
    if !state.item_name.is_empty() && detail_y <= content_bottom {
        p.text_fit(
            &state.fonts.body,
            text_x,
            detail_y,
            &state.item_name,
            text_w,
            TEXT,
        );
        detail_y += 22;
    }
    if let Some(created) = &state.created {
        if detail_y <= content_bottom {
            p.text_fit(
                &state.fonts.body,
                text_x,
                detail_y,
                created,
                text_w,
                TEXT,
            );
        }
    }

    let draw_button = |p: &mut Painter<'_, '_>, rect: Rect, label: &str, focused: bool| {
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, p.palette.surface);
        p.rounded_border(
            rect.x,
            rect.y,
            rect.w as i32,
            rect.h as i32,
            0,
            if focused { 2 } else { 1 },
            if focused { ACCENT } else { BORDER },
            p.palette.surface,
        );
        let width = p.text_width(&state.fonts.body, label);
        p.text(
            &state.fonts.body,
            rect.x + (rect.w as i32 - width) / 2,
            rect.y + 20,
            label,
            TEXT,
        );
    };
    draw_button(&mut p, yes, "Yes", state.focused == ConfirmButton::Yes);
    draw_button(&mut p, no, "No", state.focused == ConfirmButton::No);
}
