use crate::confirm::{confirm_buttons, ConfirmButton, ConfirmState};
use crate::format::{self, StackString};
use crate::preview::{self, PreviewContent};
use crate::fs::{Entry, PlaceKind, SortKey};
use crate::settings;
use crate::state::*;
use crate::theme::Palette;
use crate::view::{self, ViewMode};
use rgui_core::{Color, Rect};
use rgui_draw::font::Strike;
use rgui_draw::{Canvas, ImageView, ScaleFilter};
use std::fmt::Write as _;
use std::path::PathBuf;

mod painter;
mod painter_text;
mod icon_primitives;
mod place_icons;
mod scrollbar;
mod chrome;
mod universal_search;
mod preview_text;
mod quick_preview;
mod overlay;
mod settings_modal;
mod settings_sections;
mod settings_view;
mod settings_window;
mod grid_icons;
mod grid;
mod this_pc;
mod list_header;
mod list;
mod status;
mod confirm;
#[cfg(test)]
mod icon_tests;

pub(crate) use painter::*;
pub(crate) use icon_primitives::*;
pub(crate) use place_icons::*;
pub(crate) use scrollbar::*;
pub(crate) use chrome::*;
pub(crate) use universal_search::*;
pub(crate) use preview_text::*;
pub(crate) use quick_preview::*;
pub(crate) use overlay::*;
pub(crate) use settings_modal::*;
pub(crate) use settings_sections::*;
pub(crate) use settings_view::*;
pub(crate) use settings_window::*;
pub(crate) use grid_icons::*;
pub(crate) use grid::*;
pub(crate) use this_pc::*;
pub(crate) use list_header::*;
pub(crate) use list::*;
pub(crate) use status::*;
pub(crate) use confirm::*;

pub(crate) fn paint_files(state: &mut Files, canvas: &mut Canvas<'_>, region: Rect, scale: u32) {
    let l = state.layout;
    let fonts = state.fonts;
    let mut p = Painter {
        canvas,
        region,
        scale,
        palette: state.palette,
    };
    let (win_w, win_h) = (state.layout.width as i32, state.layout.height as i32);
    let draw_window_border = |p: &mut Painter<'_, '_>| {
        p.border_rect(0, 0, win_w, win_h, 1, BORDER);
    };
    if let Some(ghost) = state.ghost.as_ref() {
        if ghost.rect == region {
            paint_ghost(state, &mut p, &fonts, ghost);
            draw_window_border(&mut p);
            return;
        }
    }
    if state.overlay_rect == Some(region)
        && (state.menu.is_some()
            || state.dialog.is_some()
            || state.settings.is_some()
            || state.preview.is_some()
            || (state.search.open && state.search.universal))
    {
        paint_overlay(state, &mut p, &fonts);
        draw_window_border(&mut p);
        return;
    }
    let touch = |x: i32, y: i32, w: i32, h: i32| {
        w > 0
            && h > 0
            && region.intersect(Rect::new(x, y, w as u32, h as u32)).w > 0
            && region.intersect(Rect::new(x, y, w as u32, h as u32)).h > 0
    };
    // Region backgrounds.
    if touch(l.top.x, l.top.y, l.top.w as i32, l.top.h as i32) {
        p.fill(l.top.x, l.top.y, l.top.w as i32, l.top.h as i32, LIST_BG);
    }
    if touch(
        l.sidebar.x,
        l.sidebar.y,
        l.sidebar.w as i32,
        l.sidebar.h as i32,
    ) {
        p.fill(
            l.sidebar.x,
            l.sidebar.y,
            l.sidebar.w as i32,
            l.sidebar.h as i32,
            LIST_BG,
        );
        p.fill(
            l.sidebar.x + l.sidebar.w as i32 - 1,
            l.sidebar.y,
            1,
            l.sidebar.h as i32,
            BORDER,
        );
    }
    if touch(l.list.x, l.list.y, l.list.w as i32, l.list.h as i32) {
        p.fill(
            l.list.x,
            l.list.y,
            l.list.w as i32,
            l.list.h as i32,
            LIST_BG,
        );
    }
    if touch(l.status.x, l.status.y, l.status.w as i32, l.status.h as i32) {
        p.fill(
            l.status.x,
            l.status.y,
            l.status.w as i32,
            l.status.h as i32,
            LIST_BG,
        );
        p.fill(0, l.status.y, l.width, 1, BORDER);
    }

    // Top bar controls.
    if touch(l.top.x, l.top.y, l.top.w as i32, l.top.h as i32) {
        draw_tabs(state, &mut p, &l, &fonts);
        for (rect, enabled, kind) in [
            (l.back_rect(), !state.back.is_empty(), 0),
            (l.forward_rect(), !state.forward.is_empty(), 1),
            (
                l.up_rect(),
                !state.this_pc_view() && state.current.as_ref().and_then(|p| p.parent()).is_some(),
                2,
            ),
            (l.refresh_rect(), true, 3),
        ] {
            let ink = if enabled { TEXT } else { FAINT };
            draw_nav_icon(
                &mut p,
                rect.x + rect.w as i32 / 2,
                rect.y + rect.h as i32 / 2,
                kind,
                ink,
            );
        }
        let path = l.path_rect();
        if p.intersects(path.x, path.y, path.w as i32, path.h as i32) {
            let path_bg = LIST_BG;
            let subtle = subtle_border(&p);
            p.rounded(path.x, path.y, path.w as i32, path.h as i32, 0, path_bg);
            p.rounded_border(
                path.x,
                path.y,
                path.w as i32,
                path.h as i32,
                0,
                1,
                if state.editing { ACCENT } else { subtle },
                path_bg,
            );
            if state.editing {
                let mut cutoff = 0;
                let cursor = "|";
                while p.text_width(&fonts.title, &state.edit_text[cutoff..])
                    + p.text_width(&fonts.title, cursor)
                    > path.w as i32 - 20
                {
                    let Some((offset, ch)) = state.edit_text[cutoff..].char_indices().next() else {
                        break;
                    };
                    cutoff += offset + ch.len_utf8();
                }
                let mut stack = StackString::new();
                let _ = write!(&mut stack, "{}|", &state.edit_text[cutoff..]);
                p.text(
                    &fonts.title,
                    path.x + 10,
                    path.y + path.h as i32 / 2 + 6,
                    stack.as_str(),
                    TEXT,
                );
            } else if state.this_pc_view() {
                let icon_x = path.x + 10;
                state.path_hits.clear();
                draw_side_icon(&mut p, icon_x, path.y + 10, PlaceKind::ThisPc);
                p.text(
                    &fonts.body,
                    icon_x + 24,
                    path.y + path.h as i32 / 2 + 5,
                    "This PC",
                    TEXT,
                );
            } else {
                let icon_x = path.x + 10;
                let separator = 18;
                let right = path.x + path.w as i32 - 10;
                let path_ref = state
                    .current
                    .as_deref()
                    .unwrap_or_else(|| std::path::Path::new(&state.current_display));
                let trail = breadcrumb_trail(path_ref, &state.places);
                state.path_hits.clear();
                state
                    .path_hits
                    .push((Rect::new(icon_x - 4, path.y, 28, path.h), this_pc_path()));
                draw_side_icon(&mut p, icon_x, path.y + 10, PlaceKind::ThisPc);
                let trail_start = icon_x + 30;
                let max_w = (right - trail_start).max(0);
                let widths: Vec<i32> = trail
                    .iter()
                    .map(|(label, _)| p.text_width(&fonts.body, label))
                    .collect();
                let total =
                    widths.iter().sum::<i32>() + separator * trail.len().saturating_sub(1) as i32;
                let mut shown: Vec<(String, PathBuf)> = trail.clone();
                if total > max_w && trail.len() > 1 {
                    let mut tail = Vec::new();
                    let mut used = 0;
                    for (label, prefix) in trail.iter().rev() {
                        let width = p.text_width(&fonts.body, label) + separator;
                        if used + width > max_w && !tail.is_empty() {
                            break;
                        }
                        used += width;
                        tail.push((label.clone(), prefix.clone()));
                    }
                    tail.reverse();
                    shown = Vec::with_capacity(tail.len() + 1);
                    shown.push(("...".to_string(), PathBuf::new()));
                    shown.extend(tail);
                }
                let mut cursor = icon_x + 12;
                for (index, (label, prefix)) in shown.iter().enumerate() {
                    draw_path_separator(&mut p, cursor + 9, path.y + path.h as i32 / 2, MUTED);
                    cursor += separator;
                    let current = index + 1 == shown.len();
                    let width = p.text_width(&fonts.body, label);
                    if !prefix.as_os_str().is_empty() {
                        state.path_hits.push((
                            Rect::new(cursor - 4, path.y, (width + 12).max(0) as u32, path.h),
                            prefix.clone(),
                        ));
                    }
                    if current && width > (right - cursor).max(0) {
                        p.text_fit(
                            &fonts.body,
                            cursor,
                            path.y + path.h as i32 / 2 + 5,
                            label,
                            (right - cursor).max(0),
                            TEXT,
                        );
                    } else {
                        p.text(
                            &fonts.body,
                            cursor,
                            path.y + path.h as i32 / 2 + 5,
                            label,
                            if current { TEXT } else { MUTED },
                        );
                    }
                    cursor += width;
                }
            }
        }
    }
    draw_search_bar(state, &mut p, &l, &fonts);
    if !state.window_bar.is_native() {
        draw_close(state, &mut p, &l);
    }
    draw_sidebar(state, &mut p, &l, &fonts);
    draw_list(state, &mut p, &l, &fonts);
    draw_file_scrollbar(state, &mut p);
    draw_status(state, &mut p, &l, &fonts);
    draw_window_border(&mut p);
}
