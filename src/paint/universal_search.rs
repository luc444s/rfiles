use super::*;
pub(crate) fn draw_universal_search(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
    let modal = crate::search::universal_rect(&state.layout);
    let surface = p.palette.surface;
    p.rounded_border(
        modal.x,
        modal.y,
        modal.w as i32,
        modal.h as i32,
        0,
        1,
        BORDER,
        surface,
    );
    let input = crate::search::universal_input_rect(modal);
    p.rounded_border(
        input.x,
        input.y,
        input.w as i32,
        input.h as i32,
        0,
        1,
        ACCENT,
        surface,
    );
    draw_svg_icon(
        p,
        ICON_SEARCH,
        input.x as f32 + 18.0,
        input.y as f32 + input.h as f32 / 2.0,
        15.0,
        1.8,
        TEXT,
    );
    let text_x = input.x + 38;
    let baseline = input.y + 23;
    let max_w = (input.x + input.w as i32 - 12 - text_x).max(0);
    if state.search.query.is_empty() {
        p.text_fit(
            &fonts.body,
            text_x,
            baseline,
            "Search everywhere...",
            max_w,
            MUTED,
        );
    } else {
        let mut text = String::new();
        text.push_str(&state.search.query);
        text.push('|');
        p.text_fit(&fonts.body, text_x, baseline, &text, max_w, TEXT);
    }
    let rows = crate::search::universal_rows_rect(modal);
    p.fill(
        modal.x + 8,
        rows.y - 4,
        (modal.w as i32 - 16).max(0),
        1,
        BORDER,
    );
    let total = state.search.recursive.ranked.len();
    let query_empty = state.search.query.is_empty();
    let visible = ((rows.h as i32) / crate::search::UNIVERSAL_ROW_H).max(1) as usize;
    if query_empty {
        let message = "Type to search across all drives";
        let width = p.text_width(&fonts.body, message);
        p.text(
            &fonts.body,
            rows.x + ((rows.w as i32 - width) / 2).max(8),
            rows.y + 42,
            message,
            MUTED,
        );
    } else if let Some(error) = &state.search.error {
        p.text_fit(
            &fonts.small,
            rows.x + 12,
            rows.y + 26,
            error,
            rows.w as i32 - 24,
            Color::rgb(170, 52, 52),
        );
    } else if total == 0 {
        let message = if state.search.searching {
            "Searching..."
        } else {
            "No matches"
        };
        p.text(&fonts.body, rows.x + 12, rows.y + 32, message, MUTED);
    } else {
        let scroll = state.search.universal_scroll.min(total.saturating_sub(1));
        for offset in 0..visible {
            let row = scroll + offset;
            if row >= total {
                break;
            }
            let Some((corpus, source)) = state.search.recursive.match_row(row) else {
                break;
            };
            let Some(display) = corpus.display(source) else {
                continue;
            };
            let is_dir = corpus.is_dir(source);
            let y = rows.y + offset as i32 * crate::search::UNIVERSAL_ROW_H;
            if state.search.universal_selected == row {
                p.rounded(
                    rows.x + 4,
                    y + 1,
                    (rows.w as i32 - 8).max(0),
                    crate::search::UNIVERSAL_ROW_H - 2,
                    0,
                    SELECT,
                );
            }
            let kind = (!is_dir)
                .then(|| crate::file_icons::kind_for_name(display))
                .flatten();
            if let Some(kind) = kind {
                crate::file_icons::draw(p, rows.x + 12, y + 8, 16, kind, false, false);
            } else {
                draw_icon_flags(p, rows.x + 12, y + 8, is_dir, false, false);
            }
            state
                .search
                .matcher
                .match_indices(display, &mut state.search_highlight);
            let kind_label = format::file_type(display, is_dir, false, false);
            let kind_w = 104.min((rows.w as i32 / 3).max(60));
            let name_w = (rows.w as i32 - 36 - kind_w - 16).max(1);
            p.text_fit_highlighted(
                &fonts.body,
                rows.x + 36,
                y + 21,
                display,
                name_w,
                TEXT,
                ACCENT,
                &state.search_highlight,
            );
            p.text_fit_right(
                &fonts.small,
                rows.x + rows.w as i32 - 10,
                y + 21,
                kind_label.as_str(),
                kind_w,
                MUTED,
            );
        }
    }
    let footer = if total > 0 && !query_empty {
        format!("{} results  ·  Enter open  ·  Esc close", total)
    } else {
        "Enter open  ·  Esc close".to_string()
    };
    p.text_fit(
        &fonts.small,
        modal.x + 16,
        modal.y + modal.h as i32 - 8,
        &footer,
        (modal.w as i32 - 32).max(1),
        MUTED,
    );
}
