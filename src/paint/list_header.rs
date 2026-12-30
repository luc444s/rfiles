use super::*;
pub(crate) fn draw_list_header(state: &Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    p.fill(
        l.header.x,
        l.header.y,
        l.header.w as i32,
        l.header.h as i32,
        Color::rgb(250, 251, 252),
    );
    p.fill(
        l.header.x,
        l.header.y + l.header.h as i32 - 1,
        l.header.w as i32,
        1,
        BORDER,
    );
    let baseline = l.header.y + 20;
    let active = TEXT;
    let idle = MUTED;
    let name_color = if state.sort == SortKey::Name {
        active
    } else {
        idle
    };
    let size_color = if state.sort == SortKey::Size {
        active
    } else {
        idle
    };
    let type_color = if state.sort == SortKey::Type {
        active
    } else {
        idle
    };
    let mod_color = if state.sort == SortKey::Modified {
        active
    } else {
        idle
    };
    let name_header = if state.recursive_search_active() {
        "Path"
    } else {
        "Name"
    };
    let sort_svg = if state.descending {
        ICON_CHEVRON_DOWN
    } else {
        ICON_CHEVRON_UP
    };
    let sort_cy = baseline as f32 - 5.0;
    let name_x = l.list.x + 12;
    p.text(&fonts.body, name_x, baseline, name_header, name_color);
    if state.sort == SortKey::Name && (!state.search.open || state.search.universal) {
        let w = p.text_width(&fonts.body, name_header);
        draw_svg_icon(
            p,
            sort_svg,
            name_x as f32 + w as f32 + 8.0,
            sort_cy,
            14.0,
            2.0,
            name_color,
        );
    }
    let cols = l.visible_columns();
    let size_right = l.size_x() + SIZE_W - 12;
    if cols.size {
        if state.sort == SortKey::Size {
            p.text_fit_right(
                &fonts.body,
                size_right - 12,
                baseline,
                "Size",
                SIZE_W - 30,
                size_color,
            );
            draw_svg_icon(
                p,
                sort_svg,
                size_right as f32 - 3.5,
                sort_cy,
                14.0,
                2.0,
                size_color,
            );
        } else {
            p.text_fit_right(
                &fonts.body,
                size_right,
                baseline,
                "Size",
                SIZE_W - 20,
                size_color,
            );
        }
    }
    if cols.kind {
        let type_x = l.type_x() + 10;
        p.text_fit(
            &fonts.body,
            type_x,
            baseline,
            "Type",
            TYPE_W - 18,
            type_color,
        );
        if state.sort == SortKey::Type {
            let w = p.text_width(&fonts.body, "Type");
            draw_svg_icon(
                p,
                sort_svg,
                type_x as f32 + w as f32 + 8.0,
                sort_cy,
                14.0,
                2.0,
                type_color,
            );
        }
    }
    let mod_x = l.modified_x() + 10;
    if l.columns.modified {
        p.text_fit(
            &fonts.body,
            mod_x,
            baseline,
            "Modified",
            MOD_W - 18,
            mod_color,
        );
        if state.sort == SortKey::Modified {
            let w = p.text_width(&fonts.body, "Modified");
            draw_svg_icon(
                p,
                sort_svg,
                mod_x as f32 + w as f32 + 8.0,
                sort_cy,
                14.0,
                2.0,
                mod_color,
            );
        }
    }
    for separator_x in [
        cols.size.then(|| l.size_x() - 1),
        cols.kind.then(|| l.type_x() - 1),
        cols.modified.then(|| l.modified_x() - 1),
    ]
    .into_iter()
    .flatten()
    {
        if separator_x > l.list.x {
            p.fill(
                separator_x,
                l.header.y + 5,
                1,
                l.header.h as i32 - 10,
                Color::rgb(235, 237, 241),
            );
        }
    }

}
