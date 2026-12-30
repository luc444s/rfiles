use super::*;
pub(crate) fn draw_grid(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    let viewport = l.list;
    if viewport.w == 0
        || viewport.h == 0
        || !p.intersects(viewport.x, viewport.y, viewport.w as i32, viewport.h as i32)
    {
        return;
    }
    let total = state.view_len();
    if total == 0 && !state.loading {
        crate::marquee::paint_marquee(state, p);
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
            viewport.x + (viewport.w as i32 - width) / 2,
            viewport.y + 60,
            message,
            MUTED,
        );
        return;
    }
    let query_active = state.recursive_search_active();
    let range = view::visible_range(l, ViewMode::Grid, state.scroll, total, state.grid_zoom);
    for index in range {
        let cell = view::item_rect(l, ViewMode::Grid, index, state.scroll, state.grid_zoom);
        if cell.y + cell.h as i32 <= viewport.y
            || cell.y >= viewport.y + viewport.h as i32
            || !p.intersects(cell.x, cell.y, cell.w as i32, cell.h as i32)
        {
            continue;
        }
        let (display, is_dir, is_symlink, broken, is_cut): (&str, bool, bool, bool, bool) =
            if query_active {
                let Some((corpus, source)) = state.search.recursive.match_row(index) else {
                    continue;
                };
                let Some(display) = corpus.display(source) else {
                    continue;
                };
                let file_name = corpus.file_name(source);
                let is_cut = state.clipboard.as_ref().is_some_and(|clip| {
                    clip.mode == ClipMode::Cut
                        && clip.paths.iter().any(|path| path.file_name() == file_name)
                });
                (display, corpus.is_dir(source), false, false, is_cut)
            } else {
                let Some(entry) = state.entries.get(index) else {
                    continue;
                };
                let is_cut = state.clipboard.as_ref().is_some_and(|clip| {
                    clip.mode == ClipMode::Cut
                        && clip
                            .paths
                            .iter()
                            .any(|path| path.file_name() == Some(entry.name.as_os_str()))
                });
                (
                    entry.display(),
                    entry.is_dir,
                    entry.is_symlink,
                    entry.broken,
                    is_cut,
                )
            };
        let x = cell.x + 4;
        let y = cell.y + 4;
        let w = (cell.w as i32 - 8).max(1);
        let h = (cell.h as i32 - 8).max(1);
        let selected = state.selected.contains(&index);
        let drop = state.drop_highlight() == Some(DropTarget::Row(index));
        if selected {
            p.rounded(x, y, w, h, 0, SELECT);
        } else if state.cursor == Some(index) {
            p.rounded(x, y, w, h, 0, Color::rgb(244, 247, 252));
        }
        if drop {
            p.rounded_border(x, y, w, h, 0, 1, ACCENT, SELECT);
        }
        let icon_size = view::icon_size(state.grid_zoom);
        let icon_cx = x + w / 2;
        let icon_top = y + 10;
        let thumb_pos = state
            .thumb_view
            .binary_search_by_key(&index, |(i, _)| *i)
            .ok();
        let mut drew_thumb = false;
        if let Some(pos) = thumb_pos {
            let key = &state.thumb_view[pos].1;
            let spec = state.thumbnails.spec();
            if spec.enabled() {
                // Disjoint field borrows: renderer borrows the cached pixels.
                let (thumb_view, thumbnails) = (&state.thumb_view, &mut state.thumbnails);
                if let Some(thumb) = thumbnails.get(&thumb_view[pos].1) {
                    let tw = thumb.width().max(1) as i64;
                    let th = thumb.height().max(1) as i64;
                    let box_size = icon_size as i64;
                    let (dw, dh) = if tw >= th {
                        (box_size, ((th * box_size + tw / 2) / tw).max(1))
                    } else {
                        (((tw * box_size + th / 2) / th).max(1), box_size)
                    };
                    let dx = icon_cx - (dw as i32) / 2;
                    let dy = icon_top + (icon_size - dh as i32) / 2;
                    if let Some(view) = ImageView::new(
                        thumb.pixels(),
                        thumb.width(),
                        thumb.height(),
                        thumb.format(),
                    ) {
                        p.image(dx, dy, dw as i32, dh as i32, view, spec.filter);
                        drew_thumb = true;
                    }
                }
                let _ = key;
            }
        }
        if !drew_thumb {
            draw_grid_icon(
                p, icon_cx, icon_top, icon_size, display, is_dir, is_symlink, broken,
            );
        }
        if let Some((text, cursor, anchor)) = state.inline_edit_at(index) {
            let content_width = p.text_width(&fonts.small, &text) + 1;
            let rect = view::inline_edit_rect(
                l,
                ViewMode::Grid,
                index,
                state.scroll,
                state.grid_zoom,
                content_width,
            );
            draw_inline_textbox(
                p,
                &fonts.small,
                rect.x,
                rect.y,
                rect.w as i32,
                rect.h as i32,
                &text,
                cursor,
                anchor,
                true,
            );
            continue;
        }
        let max_w = (w - 10).max(1);
        let (prefix, cut) = p.fit(&fonts.small, display, max_w);
        let mut label_w = p.text_width(&fonts.small, prefix);
        if cut {
            label_w += p.text_width(&fonts.small, "...");
        }
        let tx = x + (w - label_w) / 2;
        let ink = if is_cut { MUTED } else { TEXT };
        p.text(&fonts.small, tx, y + h - 12, prefix, ink);
        if cut {
            p.text(
                &fonts.small,
                tx + p.text_width(&fonts.small, prefix),
                y + h - 12,
                "...",
                ink,
            );
        }
    }
    crate::marquee::paint_marquee(state, p);
}
