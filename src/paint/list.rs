use super::*;
pub(crate) fn draw_list(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if state.this_pc_view() && !state.recursive_search_active() {
        draw_this_pc(state, p, l, fonts);
        return;
    }
    if state.view_mode == ViewMode::Grid {
        draw_grid(state, p, l, fonts);
        return;
    }
    if l.header.w == 0
        || l.header.h == 0
        || !p.intersects(l.list.x, l.list.y, l.list.w as i32, l.list.h as i32)
    {
        return;
    }
    if l.rows.w == 0 || l.rows.h == 0 {
        draw_list_header(state, p, l, fonts);
        return;
    }
    let rows_h = l.rows.h as i32;
    let first = (state.scroll.max(0) / ROW_H) as usize;
    let visible = (((rows_h + state.scroll.rem_euclid(ROW_H)) + ROW_H - 1) / ROW_H) as usize + 1;
    let total = state.view_len();
    let end = total.min(first.saturating_add(visible));
    let row_baseline_offset = 19;
    let cols = l.visible_columns();
    let size_right = l.size_x() + SIZE_W - 12;
    let mod_x = l.modified_x() + 10;
    // Clip row drawing to the viewport by checking y explicitly.
    for index in first..end {
        let y = l.rows.y + index as i32 * ROW_H - state.scroll;
        if y + ROW_H <= l.rows.y || y >= l.rows.y + rows_h {
            continue;
        }
        if !p.intersects(l.rows.x, y, l.rows.w as i32, ROW_H) {
            continue;
        }
        let selected = state.selected.contains(&index);
        let inline = state.inline_edit_at(index);
        let drop = state.drop_highlight() == Some(DropTarget::Row(index));
        if selected {
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                0,
                SELECT,
            );
            p.rounded(l.rows.x + 4, y + 4, 3, ROW_H - 8, 0, ACCENT);
        } else if state.cursor == Some(index) {
            // Keyboard cursor is visible even when extended selection is off.
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                0,
                Color::rgb(244, 247, 252),
            );
        }
        if drop {
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                0,
                ACCENT,
            );
            p.rounded(
                l.rows.x + 5,
                y + 2,
                (l.rows.w as i32 - 10).max(0),
                ROW_H - 4,
                0,
                SELECT,
            );
        }
        let query_active = state.recursive_search_active();
        if query_active {
            let Some((corpus, source)) = state.search.recursive.match_row(index) else {
                continue;
            };
            let Some(display) = corpus.display(source) else {
                continue;
            };
            let is_dir = corpus.is_dir(source);
            let indices: &[usize] = if query_active {
                state
                    .search
                    .matcher
                    .match_indices(display, &mut state.search_highlight);
                &state.search_highlight
            } else {
                &[]
            };
            let file_name = corpus.file_name(source);
            let is_cut = state.clipboard.as_ref().is_some_and(|clip| {
                clip.mode == ClipMode::Cut
                    && clip.paths.iter().any(|path| path.file_name() == file_name)
            });
            let kind = (!is_dir)
                .then(|| crate::file_icons::kind_for_name(display))
                .flatten();
            if let Some(kind) = kind {
                crate::file_icons::draw(p, l.rows.x + 12, y + 6, 16, kind, false, false);
            } else {
                draw_icon_flags(p, l.rows.x + 12, y + 6, is_dir, false, false);
            }
            if let Some((text, cursor, anchor)) = &inline {
                let rect = view::inline_edit_rect(
                    l,
                    ViewMode::List,
                    index,
                    state.scroll,
                    state.grid_zoom,
                    0,
                );
                draw_inline_textbox(
                    p,
                    &fonts.body,
                    rect.x,
                    rect.y,
                    rect.w as i32,
                    rect.h as i32,
                    text,
                    *cursor,
                    *anchor,
                    false,
                );
            } else {
                p.text_fit_highlighted(
                    &fonts.body,
                    l.name_x(),
                    y + row_baseline_offset,
                    display,
                    l.name_w(),
                    if is_cut { MUTED } else { TEXT },
                    ACCENT,
                    indices,
                );
            }
            if cols.kind {
                let kind = format::file_type(display, is_dir, false, false);
                p.text_fit(
                    &fonts.body,
                    l.type_x() + 10,
                    y + row_baseline_offset,
                    kind.as_str(),
                    TYPE_W - 18,
                    MUTED,
                );
            }
        } else {
            let entry = state.entries.get(index);
            let Some(entry) = entry else { continue };
            let display = entry.display();
            let indices: &[usize] = if query_active {
                state
                    .search
                    .matcher
                    .match_indices(display, &mut state.search_highlight);
                &state.search_highlight
            } else {
                &[]
            };
            let is_cut = state.clipboard.as_ref().is_some_and(|clip| {
                clip.mode == ClipMode::Cut
                    && clip
                        .paths
                        .iter()
                        .any(|path| path.file_name() == Some(entry.name.as_os_str()))
            });
            draw_icon(p, l.rows.x + 12, y + 6, entry);
            if let Some((text, cursor, anchor)) = &inline {
                let rect = view::inline_edit_rect(
                    l,
                    ViewMode::List,
                    index,
                    state.scroll,
                    state.grid_zoom,
                    0,
                );
                draw_inline_textbox(
                    p,
                    &fonts.body,
                    rect.x,
                    rect.y,
                    rect.w as i32,
                    rect.h as i32,
                    text,
                    *cursor,
                    *anchor,
                    false,
                );
            } else {
                p.text_fit_highlighted(
                    &fonts.body,
                    l.name_x(),
                    y + row_baseline_offset,
                    display,
                    l.name_w(),
                    if is_cut { MUTED } else { TEXT },
                    ACCENT,
                    indices,
                );
            }
            if cols.size {
                if let Some(bytes) = entry.size {
                    let size = format::size(bytes);
                    p.text_fit_right(
                        &fonts.body,
                        size_right,
                        y + row_baseline_offset,
                        size.as_str(),
                        SIZE_W - 20,
                        MUTED,
                    );
                }
            }
            if cols.kind {
                let kind = format::file_type(
                    display,
                    entry.is_dir,
                    entry.is_symlink,
                    entry.broken,
                );
                p.text_fit(
                    &fonts.body,
                    l.type_x() + 10,
                    y + row_baseline_offset,
                    kind.as_str(),
                    TYPE_W - 18,
                    MUTED,
                );
            }
            if cols.modified {
                if let Some(seconds) = entry.modified {
                    let stamp = format::modified(seconds);
                    p.text_fit(
                        &fonts.small,
                        mod_x,
                        y + row_baseline_offset,
                        stamp.as_str(),
                        MOD_W - 18,
                        MUTED,
                    );
                }
            }
        }
    }
    if total == 0 && !state.loading {
        let message = if state.recursive_search_active() {
            if state.search.searching {
                "Searching..."
            } else if state.search.error.is_some() {
                "Search failed"
            } else {
                "No matches"
            }
        } else {
            "This folder is empty"
        };
        let width = p.text_width(&fonts.body, message);
        p.text(
            &fonts.body,
            l.rows.x + (l.rows.w as i32 - width) / 2,
            l.rows.y + 34,
            message,
            MUTED,
        );
    }
    crate::marquee::paint_marquee(state, p);
    draw_list_header(state, p, l, fonts);
}
