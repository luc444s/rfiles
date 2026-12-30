use super::*;
pub(crate) fn draw_tabs(state: &Files, p: &mut Painter<'_, '_>, layout: &Layout, fonts: &Fonts) {
    if layout.top.h == 0 {
        return;
    }
    let start = layout.tab_start(state.active_tab, state.tabs.len());
    let end = (start + layout.tab_capacity()).min(state.tabs.len());
    for index in start..end {
        let rect = layout.tab_rect(index, state.active_tab, state.tabs.len());
        if rect.w == 0 {
            continue;
        }
        let active = index == state.active_tab;
        let subtle = subtle_border(p);
        p.rounded(
            rect.x,
            rect.y,
            rect.w as i32,
            rect.h as i32,
            0,
            if active { LIST_BG } else { FIELD },
        );
        p.fill(rect.x, rect.y + 4, 1, (rect.h as i32 - 8).max(1), subtle);
        if active {
            p.fill(
                rect.x + 5,
                rect.y + rect.h as i32 - 1,
                (rect.w as i32 - 10).max(0),
                2,
                LIST_BG,
            );
        }
        p.text_fit(
            &fonts.small,
            rect.x + 12,
            rect.y + 19,
            &state.tab_title(index),
            rect.w as i32 - 48,
            if active { TEXT } else { MUTED },
        );
        draw_x(
            p,
            rect.x as f32 + rect.w as f32 - 18.0,
            rect.y as f32 + 14.5,
            12.0,
            MUTED,
        );
    }
    let add = layout.tab_add_rect(state.active_tab, state.tabs.len());
    p.rounded(add.x, add.y, add.w as i32, add.h as i32, 0, FIELD);
    let plus_w = p.text_width(&fonts.body, "+");
    p.text(
        &fonts.body,
        add.x + (add.w as i32 - plus_w) / 2,
        add.y + 20,
        "+",
        TEXT,
    );
}

pub(crate) fn draw_search_bar(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    let area = l.search_area();
    if area.w == 0 || !p.intersects(area.x, area.y, area.w as i32, area.h as i32) {
        return;
    }
    let field = l.search_field_rect();
    let top_search_open = state.search.open && !state.search.universal;
    if field.w > 0 {
        let field_bg = LIST_BG;
        let subtle = subtle_border(p);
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
            if top_search_open { ACCENT } else { subtle },
            field_bg,
        );
        let icon_cx = field.x + 15;
        let icon_cy = field.y + field.h as i32 / 2;
        draw_svg_icon(
            p,
            ICON_SEARCH,
            icon_cx as f32,
            icon_cy as f32,
            15.0,
            1.8,
            if top_search_open { TEXT } else { MUTED },
        );
        let text_x = field.x + 36;
        let baseline = field.y + field.h as i32 / 2 + 5;
        let max_w = (field.x + field.w as i32 - 8 - text_x).max(0);
        if top_search_open {
            let cursor = "|";
            if state.search.query.is_empty() {
                p.text(&fonts.body, text_x, baseline, cursor, TEXT);
            } else {
                let mut cutoff = 0;
                while p.text_width(&fonts.body, &state.search.query[cutoff..])
                    + p.text_width(&fonts.body, cursor)
                    > max_w
                {
                    let Some((offset, ch)) = state.search.query[cutoff..].char_indices().next()
                    else {
                        break;
                    };
                    cutoff += offset + ch.len_utf8();
                }
                let mut stack = StackString::new();
                let _ = write!(&mut stack, "{}{}", &state.search.query[cutoff..], cursor);
                p.text(&fonts.body, text_x, baseline, stack.as_str(), TEXT);
            }
        } else {
            p.text_fit(&fonts.small, text_x, baseline, "Search", max_w, MUTED);
        }
    }
}

pub(crate) fn paint_ghost(state: &Files, p: &mut Painter<'_, '_>, fonts: &Fonts, ghost: &GhostIcon) {
    let _ = state;
    let r = ghost.rect;
    let w = r.w as i32;
    let h = r.h as i32;
    p.rounded(r.x, r.y, w, h, 0, ACCENT);
    p.rounded(
        r.x + 1,
        r.y + 1,
        (w - 2).max(0),
        (h - 2).max(0),
        0,
        Color::rgb(252, 252, 253),
    );
    let ix = r.x + 8;
    let iy = r.y + 8;
    if ghost.multiple {
        p.rounded(ix + 3, iy + 1, 10, 14, 0, PAPER_EDGE);
        p.rounded(ix, iy + 3, 10, 13, 0, PAPER);
        p.rounded(ix + 2, iy + 1, 8, 5, 0, FOLDER_TAB);
        p.rounded(ix + 1, iy + 4, 12, 10, 0, FOLDER);
    } else if ghost.is_dir {
        p.rounded(ix + 1, iy + 2, 8, 5, 0, FOLDER_TAB);
        p.rounded(ix, iy + 4, 14, 10, 0, FOLDER);
    } else {
        p.rounded(ix + 2, iy, 10, 15, 0, PAPER_EDGE);
        p.rounded(ix + 3, iy + 1, 8, 13, 0, PAPER);
        p.fill(ix + 5, iy + 5, 4, 1, PAPER_EDGE);
        p.fill(ix + 5, iy + 8, 4, 1, PAPER_EDGE);
    }
    p.text_fit(&fonts.small, r.x + 30, r.y + 21, &ghost.label, w - 38, TEXT);
}

pub(crate) fn draw_close(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout) {
    for action in state.titlebar.controls.clone() {
        let rect = state.titlebar.control_rect(l, action);
        if rect.w == 0 || !p.intersects(rect.x, rect.y, rect.w as i32, rect.h as i32) {
            continue;
        }
        let cx = rect.x + rect.w as i32 / 2;
        let cy = rect.y + rect.h as i32 / 2;
        match action {
            crate::titlebar::TitlebarAction::Minimize => {
                p.fill(cx - 5, cy + 4, 10, 2, CLOSE_INK);
            }
            crate::titlebar::TitlebarAction::Maximize => {
                p.border_rect(cx - 5, cy - 5, 10, 9, 1, CLOSE_INK);
            }
            crate::titlebar::TitlebarAction::Close => {
                draw_x(p, cx as f32, cy as f32, 17.0, CLOSE_INK);
            }
        }
    }
}

pub(crate) fn draw_sidebar(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if !p.intersects(
        l.sidebar.x,
        l.sidebar.y,
        l.sidebar.w as i32,
        l.sidebar.h as i32,
    ) {
        return;
    }
    for (i, place) in state.places.iter().enumerate() {
        let item = l.side_item_rect(i);
        if !l.place_visible(i) {
            continue;
        }
        let selected = if place.kind == PlaceKind::ThisPc {
            state.this_pc_view()
        } else {
            !state.this_pc_view()
                && state
                    .current
                    .as_ref()
                    .is_some_and(|path| path == &place.path)
        };
        let drop = state.drop_highlight() == Some(DropTarget::Place(i));
        let focused = state.sidebar_focus == Some(i);
        if selected || drop || focused {
            p.rounded(
                item.x,
                item.y,
                item.w as i32,
                item.h as i32,
                0,
                if selected || drop {
                    SELECT
                } else {
                    Color::rgb(244, 247, 252)
                },
            );
        }
        if drop || focused {
            p.rounded_border(
                item.x,
                item.y,
                item.w as i32,
                item.h as i32,
                0,
                1,
                ACCENT,
                if selected || drop {
                    SELECT
                } else {
                    Color::rgb(244, 247, 252)
                },
            );
        }
        let indent = if place.kind.is_home_child() || place.kind == PlaceKind::Partition {
            14
        } else {
            0
        };
        let disclosure = match place.kind {
            PlaceKind::Home if !state.home_children.is_empty() => Some(state.home_expanded),
            PlaceKind::ThisPc if !state.partitions.is_empty() => Some(state.disks_expanded),
            _ => None,
        };
        draw_side_icon(p, item.x + 24 + indent, item.y + 6, place.kind);
        p.text_fit(
            &fonts.body,
            item.x + 48 + indent,
            item.y + 19,
            &place.label,
            item.w as i32 - 54 - indent,
            TEXT,
        );
        if let Some(expanded) = disclosure {
            let arrow = l.side_disclosure_rect(i);
            draw_svg_icon(
                p,
                if expanded {
                    ICON_CHEVRON_DOWN
                } else {
                    ICON_CHEVRON_RIGHT
                },
                (arrow.x + arrow.w as i32 / 2) as f32,
                item.y as f32 + 14.0,
                14.0,
                2.0,
                MUTED,
            );
        }
    }
    let settings = l.settings_rect();
    if settings.h == 0 || settings.y + settings.h as i32 > l.sidebar.y + l.sidebar.h as i32 {
        return;
    }
    p.fill(settings.x, settings.y - 6, settings.w as i32, 1, BORDER);
    let active = state.settings.is_some();
    if active {
        p.rounded(settings.x, settings.y, settings.w as i32, 28, 0, SELECT);
    }
    draw_flat_settings_icon(
        p,
        settings.x + 8,
        settings.y + 6,
        if active { ACCENT } else { MUTED },
    );
    p.text(
        &fonts.body,
        settings.x + 32,
        settings.y + 19,
        "Settings",
        TEXT,
    );
}
