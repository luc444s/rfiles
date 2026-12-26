use crate::format::{self, StackString};
use crate::fs::{Entry, SortKey};
use crate::state::*;
use crate::theme::{Palette, Theme};
use rgui_core::{Color, Rect};
use rgui_draw::font::Strike;
use rgui_draw::Canvas;
use std::fmt::Write as _;

struct Painter<'a, 'b> {
    canvas: &'a mut Canvas<'b>,
    region: Rect,
    scale: u32,
    palette: Palette,
}
impl Painter<'_, '_> {
    fn sx(&self, x: i32) -> i32 {
        x.saturating_sub(self.region.x)
            .saturating_mul(self.scale as i32)
    }
    fn sy(&self, y: i32) -> i32 {
        y.saturating_sub(self.region.y)
            .saturating_mul(self.scale as i32)
    }
    fn intersects(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        let intersection = Rect::new(x, y, w as u32, h as u32).intersect(self.region);
        intersection.w > 0 && intersection.h > 0
    }
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let s = self.scale;
        self.canvas.fill(
            Rect::new(self.sx(x), self.sy(y), w as u32 * s, h as u32 * s),
            self.palette.resolve(color),
        );
    }
    fn rounded(&mut self, x: i32, y: i32, w: i32, h: i32, radius: u32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let s = self.scale;
        self.canvas.rounded_rect(
            Rect::new(self.sx(x), self.sy(y), w as u32 * s, h as u32 * s),
            radius * s,
            self.palette.resolve(color),
        );
    }
    fn circle(&mut self, x: i32, y: i32, d: i32, color: Color) {
        if d <= 0 {
            return;
        }
        let s = self.scale;
        self.canvas
            .circle(self.sx(x), self.sy(y), d as u32 * s, self.palette.resolve(color));
    }
    fn border_rect(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, color: Color) {
        self.fill(x, y, w, t, color);
        self.fill(x, y + h - t, w, t, color);
        self.fill(x, y, t, h, color);
        self.fill(x + w - t, y, t, h, color);
    }
    fn text(&mut self, font: &Strike<'_>, x: i32, baseline: i32, text: &str, color: Color) {
        if text.is_empty() {
            return;
        }
        let sx = self.sx(x);
        let sy = self.sy(baseline);
        self.canvas
            .draw_text(&strike_copy(font), text, sx, sy, self.palette.resolve(color));
    }
    fn text_on_accent(&mut self, font: &Strike<'_>, x: i32, baseline: i32, text: &str) {
        let sx = self.sx(x);
        let sy = self.sy(baseline);
        self.canvas.draw_text(&strike_copy(font), text, sx, sy, self.palette.on_accent);
    }
    fn text_width(&self, font: &Strike<'_>, text: &str) -> i32 {
        font.measure(text).0.div_ceil(self.scale) as i32
    }
    fn fit<'t>(&self, font: &Strike<'_>, text: &'t str, max_w: i32) -> (&'t str, bool) {
        if max_w <= 0 {
            return ("", text.chars().count() > 0);
        }
        if self.text_width(font, text) <= max_w {
            return (text, false);
        }
        let dots = self.text_width(font, "...").min(max_w);
        let budget = (max_w - dots).max(0);
        let mut end = 0;
        for (idx, ch) in text.char_indices() {
            let next = idx + ch.len_utf8();
            if self.text_width(font, &text[..next]) > budget {
                break;
            }
            end = next;
        }
        let prefix = &text[..end];
        (prefix, true)
    }
    fn text_fit(
        &mut self,
        font: &Strike<'_>,
        x: i32,
        baseline: i32,
        text: &str,
        max_w: i32,
        color: Color,
    ) {
        let (prefix, cut) = self.fit(font, text, max_w);
        self.text(font, x, baseline, prefix, color);
        if cut {
            let w = self.text_width(font, prefix);
            self.text(font, x + w, baseline, "...", color);
        }
    }
    fn text_fit_right(
        &mut self,
        font: &Strike<'_>,
        right: i32,
        baseline: i32,
        text: &str,
        max_w: i32,
        color: Color,
    ) {
        let (prefix, cut) = self.fit(font, text, max_w);
        let w = self.text_width(font, prefix);
        if cut {
            self.text(font, right - max_w, baseline, prefix, color);
            self.text(font, right - max_w + w, baseline, "...", color);
        } else {
            self.text(font, right - w, baseline, text, color);
        }
    }
    fn text_fit_highlighted(
        &mut self,
        font: &Strike<'_>,
        x: i32,
        baseline: i32,
        text: &str,
        max_w: i32,
        color: Color,
        highlight_color: Color,
        indices: &[usize],
    ) {
        if indices.is_empty() {
            self.text_fit(font, x, baseline, text, max_w, color);
            return;
        }
        let (prefix, cut) = self.fit(font, text, max_w);
        let mut cursor = x;
        let mut run_start = 0usize;
        let mut run_highlight = false;
        let mut hi = 0usize;
        for (char_pos, (byte_pos, _)) in prefix.char_indices().enumerate() {
            while hi < indices.len() && indices[hi] < char_pos {
                hi += 1;
            }
            let is_hi = indices.get(hi) == Some(&char_pos);
            if is_hi != run_highlight && byte_pos > run_start {
                let run = &prefix[run_start..byte_pos];
                let ink = if run_highlight { highlight_color } else { color };
                self.text(font, cursor, baseline, run, ink);
                cursor += self.text_width(font, run);
                run_start = byte_pos;
            }
            run_highlight = is_hi;
        }
        if run_start < prefix.len() {
            let run = &prefix[run_start..];
            let ink = if run_highlight { highlight_color } else { color };
            self.text(font, cursor, baseline, run, ink);
            cursor += self.text_width(font, run);
        }
        if cut {
            self.text(font, cursor, baseline, "...", color);
        }
    }
}

// `Strike` borrows immutable bytes but its lifetime parameter is tied to the
// static slice at the call site. Keeping this tiny helper avoids changing the
// renderer API just for a local borrow inside the painter.
fn strike_copy<'a>(font: &Strike<'a>) -> Strike<'a> {
    *font
}

fn draw_icon_flags(
    p: &mut Painter<'_, '_>,
    x: i32,
    y: i32,
    is_dir: bool,
    is_symlink: bool,
    broken: bool,
) {
    if is_dir {
        p.rounded(x + 1, y + 2, 8, 5, 2, FOLDER_TAB);
        p.rounded(x, y + 4, 16, 10, 2, FOLDER);
    } else {
        p.rounded(x + 2, y + 1, 12, 15, 2, PAPER_EDGE);
        p.rounded(x + 3, y + 2, 10, 12, 1, PAPER);
        p.fill(x + 5, y + 6, 6, 1, PAPER_EDGE);
        p.fill(x + 5, y + 9, 6, 1, PAPER_EDGE);
    }
    if is_symlink {
        p.circle(
            x + 10,
            y + 10,
            8,
            if broken {
                Color::rgb(210, 86, 86)
            } else {
                ACCENT
            },
        );
        p.fill(x + 12, y + 12, 3, 3, Color::rgb(255, 255, 255));
    }
}

fn draw_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, entry: &Entry) {
    draw_icon_flags(
        p,
        x,
        y,
        entry.is_dir,
        entry.is_symlink,
        entry.broken,
    );
}

fn draw_side_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, label: &str) {
    match label {
        "Home" => {
            p.rounded(x + 1, y + 5, 14, 10, 2, ACCENT);
            p.fill(x + 5, y + 9, 4, 6, Color::rgb(255, 255, 255));
            p.fill(x + 3, y + 3, 10, 4, Color::rgb(100, 164, 238));
        }
        "Filesystem" => {
            p.rounded(x + 1, y + 3, 14, 11, 2, Color::rgb(133, 145, 163));
            p.fill(x + 3, y + 7, 10, 1, Color::rgb(226, 231, 238));
            p.circle(x + 11, y + 11, 2, ACCENT);
        }
        _ => {
            p.rounded(x + 1, y + 2, 8, 5, 2, FOLDER_TAB);
            p.rounded(x, y + 4, 16, 10, 2, FOLDER);
        }
    }
}

fn draw_chevron(p: &mut Painter<'_, '_>, cx: i32, cy: i32, up: bool, color: Color) {
    for i in 0..4 {
        let h = if up { i } else { 3 - i };
        p.fill(cx - 4 + i, cy - 2 + h, 1, 1, color);
        p.fill(cx + 3 - i, cy - 2 + h, 1, 1, color);
    }
}

pub(crate) fn paint_files(state: &mut Files, canvas: &mut Canvas<'_>, region: Rect, scale: u32) {
    let l = state.layout;
    let fonts = state.fonts;
    let mut p = Painter {
        canvas,
        region,
        scale,
        palette: state.theme.palette(),
    };
    if let Some(ghost) = state.ghost.as_ref() {
        if ghost.rect == region {
            paint_ghost(state, &mut p, &fonts, ghost);
            return;
        }
    }
    if state.overlay_rect == Some(region) && (state.menu.is_some() || state.dialog.is_some()) {
        paint_overlay(state, &mut p, &fonts);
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
        p.fill(l.top.x, l.top.y, l.top.w as i32, l.top.h as i32, TOP_BG);
        p.fill(0, l.top.y + l.top.h as i32 - 1, l.width, 1, BORDER);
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
            SIDE_BG,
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
            STATUS_BG,
        );
        p.fill(0, l.status.y, l.width, 1, BORDER);
    }

    // Top bar controls.
    if touch(l.top.x, l.top.y, l.top.w as i32, l.top.h as i32) {
        for (rect, enabled, kind) in [
            (l.back_rect(), !state.back.is_empty(), 0),
            (l.forward_rect(), !state.forward.is_empty(), 1),
            (
                l.up_rect(),
                state.current.as_ref().and_then(|p| p.parent()).is_some(),
                2,
            ),
        ] {
            p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 8, FIELD);
            let ink = if enabled { TEXT } else { FAINT };
            let cx = rect.x + 14;
            let cy = rect.y + 14;
            match kind {
                0 => {
                    p.fill(cx - 3, cy, 7, 1, ink);
                    for i in 0..3 {
                        p.fill(cx - 3 + i, cy - 3 + i, 1, 1, ink);
                        p.fill(cx - 3 + i, cy + 3 - i, 1, 1, ink);
                    }
                }
                1 => {
                    p.fill(cx - 4, cy, 7, 1, ink);
                    for i in 0..3 {
                        p.fill(cx + 2 - i, cy - 3 + i, 1, 1, ink);
                        p.fill(cx + 2 - i, cy + 3 - i, 1, 1, ink);
                    }
                }
                _ => {
                    p.fill(cx - 5, cy + 3, 10, 1, ink);
                    p.fill(cx, cy - 4, 1, 8, ink);
                    for i in 0..3 {
                        p.fill(cx - 3 + i, cy - 2 + i, 1, 1, ink);
                        p.fill(cx + 3 - i, cy - 2 + i, 1, 1, ink);
                    }
                }
            }
        }
        let path = l.path_rect();
        if p.intersects(path.x, path.y, path.w as i32, path.h as i32) {
            p.rounded(
                path.x,
                path.y,
                path.w as i32,
                path.h as i32,
                8,
                if state.editing {
                    Color::rgb(255, 255, 255)
                } else {
                    FIELD
                },
            );
            if state.editing {
                p.border_rect(path.x, path.y, path.w as i32, path.h as i32, 1, ACCENT);
            }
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
                p.text(&fonts.title, path.x + 10, path.y + 20, stack.as_str(), TEXT);
            } else {
                let (prefix, cut) = p.fit(&fonts.title, &state.current_display, path.w as i32 - 20);
                p.text(&fonts.title, path.x + 10, path.y + 20, prefix, TEXT);
                if cut {
                    let w = p.text_width(&fonts.title, prefix);
                    p.text(&fonts.title, path.x + 10 + w, path.y + 20, "...", MUTED);
                }
            }
        }
    }
    draw_search_bar(state, &mut p, &l, &fonts);
    draw_close(state, &mut p, &l);
    draw_sidebar(state, &mut p, &l, &fonts);
    draw_list(state, &mut p, &l, &fonts);
    draw_status(state, &mut p, &l, &fonts);
}

fn draw_search_bar(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    let area = l.search_area();
    if area.w == 0 || !p.intersects(area.x, area.y, area.w as i32, area.h as i32) {
        return;
    }
    let field = l.search_field_rect();
    if field.w > 0 {
        p.rounded(
            field.x,
            field.y,
            field.w as i32,
            field.h as i32,
            8,
            if state.search.open {
                Color::rgb(255, 255, 255)
            } else {
                FIELD
            },
        );
        if state.search.open {
            p.border_rect(
                field.x,
                field.y,
                field.w as i32,
                field.h as i32,
                1,
                ACCENT,
            );
        }
        let text_x = field.x + 9;
        let baseline = field.y + 19;
        let max_w = (field.w as i32 - 18).max(0);
        if state.search.open {
            let cursor = "|";
            if state.search.query.is_empty() {
                p.text(&fonts.body, text_x, baseline, cursor, TEXT);
                let placeholder_x = text_x + p.text_width(&fonts.body, cursor) + 2;
                let placeholder_w = (field.x + field.w as i32 - 8 - placeholder_x).max(0);
                p.text_fit(
                    &fonts.body,
                    placeholder_x,
                    baseline,
                    "Search recursively",
                    placeholder_w,
                    MUTED,
                );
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
            p.text_fit(
                &fonts.small,
                text_x,
                baseline,
                "Search  Ctrl+F",
                max_w,
                MUTED,
            );
        }
    }

}

fn paint_ghost(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    ghost: &GhostIcon,
) {
    let _ = state;
    let r = ghost.rect;
    let w = r.w as i32;
    let h = r.h as i32;
    p.rounded(r.x, r.y, w, h, 8, ACCENT);
    p.rounded(r.x + 1, r.y + 1, (w - 2).max(0), (h - 2).max(0), 7, Color::rgb(252, 252, 253));
    let ix = r.x + 8;
    let iy = r.y + 8;
    if ghost.multiple {
        p.rounded(ix + 3, iy + 1, 10, 14, 2, PAPER_EDGE);
        p.rounded(ix, iy + 3, 10, 13, 2, PAPER);
        p.rounded(ix + 2, iy + 1, 8, 5, 2, FOLDER_TAB);
        p.rounded(ix + 1, iy + 4, 12, 10, 2, FOLDER);
    } else if ghost.is_dir {
        p.rounded(ix + 1, iy + 2, 8, 5, 2, FOLDER_TAB);
        p.rounded(ix, iy + 4, 14, 10, 2, FOLDER);
    } else {
        p.rounded(ix + 2, iy, 10, 15, 2, PAPER_EDGE);
        p.rounded(ix + 3, iy + 1, 8, 13, 1, PAPER);
        p.fill(ix + 5, iy + 5, 4, 1, PAPER_EDGE);
        p.fill(ix + 5, iy + 8, 4, 1, PAPER_EDGE);
    }
    p.text_fit(
        &fonts.small,
        r.x + 30,
        r.y + 21,
        &ghost.label,
        w - 38,
        TEXT,
    );
}

fn paint_overlay(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
    if let Some(menu) = &state.menu {
        let (main, sub) = menu_rects(menu, &state.layout);
        let draw_box = |p: &mut Painter<'_, '_>,
                        r: Rect,
                        items: &[MenuEntry],
                        hover: Option<usize>,
                        submenu: bool| {
            p.rounded(
                r.x,
                r.y,
                r.w as i32,
                r.h as i32,
                10,
                Color::rgb(225, 228, 235),
            );
            p.rounded(
                r.x + 1,
                r.y + 1,
                r.w as i32 - 2,
                r.h as i32 - 2,
                9,
                Color::rgb(252, 252, 253),
            );
            let mut yy = r.y + 4;
            for (index, item) in items.iter().enumerate() {
                if hover == Some(index) && item.enabled {
                    p.rounded(r.x + 4, yy, r.w as i32 - 8, MENU_ITEM_H, 6, SELECT);
                }
                let color = if item.enabled { TEXT } else { FAINT };
                p.text_fit(
                    &fonts.body,
                    r.x + 12,
                    yy + 19,
                    item.label,
                    r.w as i32 - if submenu || item.submenu { 34 } else { 20 },
                    color,
                );
                if submenu || item.submenu {
                    let cx = r.x + r.w as i32 - 14;
                    let cy = yy + 14;
                    for k in 0..3 {
                        p.fill(cx - 2 + k, cy - 3 + k, 1, 1, color);
                        p.fill(cx - 2 + k, cy + 3 - k, 1, 1, color);
                    }
                }
                yy += MENU_ITEM_H;
                if item.separator {
                    p.fill(r.x + 8, yy + 3, r.w as i32 - 16, 1, BORDER);
                    yy += MENU_SEP_H;
                }
            }
        };
        draw_box(p, main, &menu.items, menu.hover, false);
        if let Some(sub) = sub {
            draw_box(p, sub, &menu.submenu, menu.submenu_hover, true);
        }
        return;
    }
    let Some(dialog) = &state.dialog else { return };
    let r = dialog_rect(&state.layout, dialog);
    p.rounded(
        r.x,
        r.y,
        r.w as i32,
        r.h as i32,
        12,
        Color::rgb(225, 228, 235),
    );
    p.rounded(
        r.x + 1,
        r.y + 1,
        r.w as i32 - 2,
        r.h as i32 - 2,
        11,
        Color::rgb(252, 252, 253),
    );
    p.text(&fonts.title, r.x + 18, r.y + 30, &dialog.title, TEXT);
    let (cancel, ok) = dialog_buttons(&state.layout, dialog);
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
        p.rounded(
            field.x,
            field.y,
            field.w as i32,
            field.h as i32,
            7,
            Color::rgb(255, 255, 255),
        );
        p.border_rect(field.x, field.y, field.w as i32, field.h as i32, 1, ACCENT);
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
        7,
        FIELD,
    );
    p.text(&fonts.body, cancel.x + 26, cancel.y + 19, "Cancel", TEXT);
    p.rounded(ok.x, ok.y, ok.w as i32, ok.h as i32, 7, ACCENT);
    let action = match &dialog.kind {
        DialogKind::Properties => "Close",
        DialogKind::ConfirmUndo => "Delete Anyway",
        DialogKind::Input { action, .. } => *action,
    };
    let aw = p.text_width(&fonts.body, action);
    p.text_on_accent(&fonts.body, ok.x + (ok.w as i32 - aw) / 2, ok.y + 19, action);
}

fn draw_close(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout) {
    let close = l.close_rect();
    if !p.intersects(close.x, close.y, close.w as i32, close.h as i32) {
        return;
    }
    p.rounded(
        close.x,
        close.y,
        close.w as i32,
        close.h as i32,
        14,
        CLOSE_BG,
    );
    let cx = close.x + 14;
    let cy = close.y + 14;
    for i in 0..9 {
        p.fill(cx - 4 + i, cy - 4 + i, 1, 1, CLOSE_INK);
        p.fill(cx + 4 - i, cy - 4 + i, 1, 1, CLOSE_INK);
    }
    let _ = state;
}

fn draw_sidebar(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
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
        if !l.place_visible(i, state.settings_open) {
            continue;
        }
        let selected = state
            .current
            .as_ref()
            .is_some_and(|path| path == &place.path);
        let drop = state.drop_highlight() == Some(DropTarget::Place(i));
        if selected || drop {
            p.rounded(item.x, item.y, item.w as i32, item.h as i32, 7, SELECT);
        }
        if drop {
            p.border_rect(item.x, item.y, item.w as i32, item.h as i32, 1, ACCENT);
        }
        draw_side_icon(p, item.x + 8, item.y + 6, place.label);
        p.text_fit(
            &fonts.body,
            item.x + 32,
            item.y + 19,
            place.label,
            item.w as i32 - 38,
            if selected || drop { ACCENT } else { TEXT },
        );
    }
    let settings = l.settings_rect();
    if settings.h == 0 || settings.y + settings.h as i32 > l.sidebar.y + l.sidebar.h as i32 {
        return;
    }
    p.fill(settings.x, settings.y - 6, settings.w as i32, 1, BORDER);
    if state.settings_open {
        p.rounded(settings.x, settings.y, settings.w as i32, 28, 7, SELECT);
    }
    // A tiny gear, drawn without additional assets.
    let cx = settings.x + 17;
    let cy = settings.y + 14;
    p.circle(cx - 6, cy - 6, 12, MUTED);
    p.circle(cx - 3, cy - 3, 6, SIDE_BG);
    for (dx, dy, w, h) in [(-1, -9, 3, 4), (-1, 5, 3, 4), (-9, -1, 4, 3), (5, -1, 4, 3)] {
        p.fill(cx + dx, cy + dy, w, h, MUTED);
    }
    p.text(&fonts.body, settings.x + 32, settings.y + 19, "Settings",
        if state.settings_open { ACCENT } else { TEXT });
    if !state.settings_open {
        return;
    }
    let area = l.themes_rect();
    if area.h < 116 {
        return;
    }
    p.rounded(area.x, area.y, area.w as i32, area.h as i32, 8, FIELD);
    p.text(&fonts.small, area.x + 10, area.y + 12, "THEME", MUTED);
    for row in 0..4 {
        let Some(theme) = Theme::at(state.theme_scroll + row) else { break };
        let r = l.theme_row_rect(row);
        if state.theme == theme {
            p.rounded(r.x, r.y, r.w as i32, r.h as i32, 5, SELECT);
            p.circle(r.x + 8, r.y + 8, 8, ACCENT);
        } else {
            p.circle(r.x + 9, r.y + 9, 6, MUTED);
        }
        p.text_fit(&fonts.small, r.x + 24, r.y + 17, theme.label(), r.w as i32 - 30, TEXT);
    }
    if Theme::count() > 4 {
        p.text(&fonts.small, area.x + area.w as i32 - 22, area.y + 12, "...", MUTED);
    }
}

fn draw_list(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if l.header.w == 0
        || l.header.h == 0
        || !p.intersects(l.list.x, l.list.y, l.list.w as i32, l.list.h as i32)
    {
        return;
    }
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
    let mod_color = if state.sort == SortKey::Modified {
        active
    } else {
        idle
    };
    let name_header = if state.search.open && !state.search.query.is_empty() {
        "Path"
    } else {
        "Name"
    };
    p.text(&fonts.body, l.list.x + 12, baseline, name_header, name_color);
    if state.sort == SortKey::Name && !state.search.open {
        draw_chevron(
            p,
            l.list.x + 54,
            baseline - 4,
            !state.descending,
            name_color,
        );
    }
    let size_right = l.size_x() + SIZE_W - 12;
    p.text_fit_right(
        &fonts.body,
        size_right,
        baseline,
        "Size",
        SIZE_W - 20,
        size_color,
    );
    if state.sort == SortKey::Size {
        draw_chevron(
            p,
            l.size_x() + SIZE_W - 4,
            baseline - 4,
            !state.descending,
            size_color,
        );
    }
    let mod_x = l.modified_x() + 10;
    p.text(&fonts.body, mod_x, baseline, "Modified", mod_color);
    if state.sort == SortKey::Modified {
        draw_chevron(p, mod_x + 64, baseline - 4, !state.descending, mod_color);
    }
    p.fill(
        l.size_x() - 1,
        l.header.y + 5,
        1,
        l.header.h as i32 - 10,
        Color::rgb(235, 237, 241),
    );
    p.fill(
        l.modified_x() - 1,
        l.header.y + 5,
        1,
        l.header.h as i32 - 10,
        Color::rgb(235, 237, 241),
    );

    if l.rows.w == 0 || l.rows.h == 0 {
        return;
    }
    let rows_h = l.rows.h as i32;
    let first = (state.scroll.max(0) / ROW_H) as usize;
    let visible = (((rows_h + state.scroll.rem_euclid(ROW_H)) + ROW_H - 1) / ROW_H) as usize + 1;
    let total = state.view_len();
    let end = total.min(first.saturating_add(visible));
    let row_baseline_offset = 19;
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
        let drop = state.drop_highlight() == Some(DropTarget::Row(index));
        if selected {
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                6,
                SELECT,
            );
            p.rounded(l.rows.x + 4, y + 4, 3, ROW_H - 8, 2, ACCENT);
        } else if state.cursor == Some(index) {
            // Keyboard cursor is visible even when extended selection is off.
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                6,
                Color::rgb(244, 247, 252),
            );
        }
        if drop {
            p.rounded(
                l.rows.x + 4,
                y + 1,
                (l.rows.w as i32 - 8).max(0),
                ROW_H - 2,
                6,
                ACCENT,
            );
            p.rounded(
                l.rows.x + 5,
                y + 2,
                (l.rows.w as i32 - 10).max(0),
                ROW_H - 4,
                5,
                SELECT,
            );
        }
        let query_active = state.search.open && !state.search.query.is_empty();
        if state.search.open && !state.search.query.is_empty() {
            let Some(source) = state.search.recursive.ranked.get(index).map(|r| r.index) else {
                continue;
            };
            let Some(corpus) = state.search.recursive.corpus.as_ref() else {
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
                    && clip
                        .paths
                        .iter()
                        .any(|path| path.file_name() == file_name)
            });
            draw_icon_flags(p, l.rows.x + 12, y + 6, is_dir, false, false);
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
    if total == 0 && !state.loading {
        let message = if state.search.open && !state.search.query.is_empty() {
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
}
fn draw_status(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if l.status.h == 0
        || !p.intersects(l.status.x, l.status.y, l.status.w as i32, l.status.h as i32)
    {
        return;
    }
    let baseline = l.status.y + 17;
    if let Some(hint) = state.drag_hint() {
        p.text_fit(
            &fonts.small,
            l.status.x + 10,
            baseline,
            &hint,
            l.width - 20,
            ACCENT,
        );
        return;
    }
    if state.search.open {
        if let Some(error) = &state.search.error {
            p.text_fit(
                &fonts.small,
                l.status.x + 10,
                baseline,
                error,
                l.width - 20,
                Color::rgb(170, 52, 52),
            );
            return;
        }
        if state.search.query.is_empty() {
            let count = state.entries.len();
            let word = if count == 1 { "item" } else { "items" };
            let mut text = StackString::new();
            let _ = write!(&mut text, "{count} {word}  |  Type to search recursively");
            p.text(
                &fonts.small,
                l.status.x + 10,
                baseline,
                text.as_str(),
                MUTED,
            );
            return;
        }
        if state.search.searching {
            p.text(
                &fonts.small,
                l.status.x + 10,
                baseline,
                "Searching...",
                MUTED,
            );
            return;
        }
        let count = state.view_len();
        let selected = state.selected.len();
        let word = if count == 1 { "result" } else { "results" };
        let mut text = StackString::new();
        if selected == 0 {
            let _ = write!(&mut text, "{count} {word}");
        } else {
            let _ = write!(&mut text, "{count} {word}  |  {selected} selected");
        }
        p.text(
            &fonts.small,
            l.status.x + 10,
            baseline,
            text.as_str(),
            MUTED,
        );
        if state.show_hidden {
            let hint = "Hidden files shown";
            let w = p.text_width(&fonts.small, hint);
            p.text(&fonts.small, l.width - w - 10, baseline, hint, MUTED);
        }
        return;
    }
    let mut text = StackString::new();
    if let Some(error) = &state.error {
        let _ = write!(&mut text, "{error}");
        p.text_fit(
            &fonts.small,
            l.status.x + 10,
            baseline,
            text.as_str(),
            l.width - 20,
            Color::rgb(170, 52, 52),
        );
        return;
    }
    if state.loading {
        p.text(&fonts.small, l.status.x + 10, baseline, "Loading...", MUTED);
        return;
    }
    if let Some(notice) = &state.notice {
        p.text_fit(
            &fonts.small,
            l.status.x + 10,
            baseline,
            notice,
            l.width - 20,
            ACCENT,
        );
        return;
    }
    let count = state.entries.len();
    let selected = state.selected.len();
    let item_word = if count == 1 { "item" } else { "items" };
    if selected == 0 {
        let _ = write!(&mut text, "{count} {item_word}");
    } else {
        let _ = write!(&mut text, "{count} {item_word}  |  {selected} selected");
    }
    p.text(
        &fonts.small,
        l.status.x + 10,
        baseline,
        text.as_str(),
        MUTED,
    );
    if state.show_hidden {
        let hint = "Hidden files shown";
        let w = p.text_width(&fonts.small, hint);
        p.text(&fonts.small, l.width - w - 10, baseline, hint, MUTED);
    }
}
