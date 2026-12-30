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

pub(crate) struct Painter<'a, 'b> {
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
    pub(crate) fn text_color(&self) -> Color {
        self.palette.text
    }
    fn intersects(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        let intersection = Rect::new(x, y, w as u32, h as u32).intersect(self.region);
        intersection.w > 0 && intersection.h > 0
    }
    pub(crate) fn icon_path(
        &mut self,
        x: f32,
        y: f32,
        unit: f32,
        edges: &[(f32, f32, f32, f32)],
        fill: bool,
        stroke: f32,
        color: Color,
    ) {
        if edges.is_empty() {
            return;
        }
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(ax, ay, bx, by) in edges {
            left = left.min(ax).min(bx);
            top = top.min(ay).min(by);
            right = right.max(ax).max(bx);
            bottom = bottom.max(ay).max(by);
        }
        let pad = if fill {
            1.0 / self.scale as f32
        } else {
            stroke * unit / 2.0 + 1.0
        };
        let min_x = x + left * unit - pad;
        let min_y = y + top * unit - pad;
        let max_x = x + right * unit + pad;
        let max_y = y + bottom * unit + pad;
        if !self.intersects(
            min_x.floor() as i32,
            min_y.floor() as i32,
            (max_x - min_x).ceil() as i32 + 1,
            (max_y - min_y).ceil() as i32 + 1,
        ) {
            return;
        }
        let resolved = self.palette.resolve(color);
        if fill && edges.len() <= 256 {
            self.icon_fill_rows(x, y, unit, edges, resolved, min_y, max_y);
            return;
        }
        paint_sdf(self, min_x, min_y, max_x, max_y, resolved, |px, py| {
            let (px, py) = ((px - x) / unit, (py - y) / unit);
            let mut nearest = f32::MAX;
            let mut inside = false;
            for &(ax, ay, bx, by) in edges {
                let dx = bx - ax;
                let dy = by - ay;
                let len2 = dx * dx + dy * dy;
                let t = if len2 > 0.0 {
                    (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let ex = px - ax - dx * t;
                let ey = py - ay - dy * t;
                nearest = nearest.min(ex * ex + ey * ey);
                if fill && (ay > py) != (by > py) && px < ax + (py - ay) * dx / dy {
                    inside = !inside;
                }
            }
            let distance = nearest.sqrt() * unit;
            if fill {
                if inside {
                    -distance
                } else {
                    distance
                }
            } else {
                distance - stroke * unit / 2.0
            }
        });
    }
    fn icon_fill_rows(
        &mut self,
        x: f32,
        y: f32,
        unit: f32,
        edges: &[(f32, f32, f32, f32)],
        color: Color,
        min_y: f32,
        max_y: f32,
    ) {
        let scale = self.scale as f32;
        let start_y = ((min_y - self.region.y as f32) * scale).floor().max(0.0) as i32;
        let end_y = ((max_y - self.region.y as f32) * scale)
            .ceil()
            .min(self.region.h as f32 * scale) as i32;
        let limit_x = (self.region.w * self.scale) as i32;
        for py in start_y..end_y {
            let logical_y = self.region.y as f32 + (py as f32 + 0.5) / scale;
            let source_y = (logical_y - y) / unit;
            let mut crossings = [0.0f32; 256];
            let mut len = 0;
            for &(ax, ay, bx, by) in edges {
                if (ay > source_y) != (by > source_y) {
                    crossings[len] = x + (ax + (source_y - ay) * (bx - ax) / (by - ay)) * unit;
                    len += 1;
                }
            }
            crossings[..len].sort_unstable_by(f32::total_cmp);
            for pair in crossings[..len].chunks_exact(2) {
                let left = (pair[0] - self.region.x as f32) * scale;
                let right = (pair[1] - self.region.x as f32) * scale;
                let first = left.floor().max(0.0) as i32;
                let last = right.ceil().min(limit_x as f32) as i32;
                if first >= last {
                    continue;
                }
                let start = left.ceil().max(0.0) as i32;
                let end = right.floor().min(limit_x as f32) as i32;
                if start < end {
                    self.canvas
                        .fill(Rect::new(start, py, (end - start) as u32, 1), color);
                }
                for (index, edge) in [first, last - 1].into_iter().enumerate() {
                    if (index == 1 && edge == first) || (edge >= start && edge < end) {
                        continue;
                    }
                    let coverage =
                        (right.min(edge as f32 + 1.0) - left.max(edge as f32)).clamp(0.0, 1.0);
                    let alpha = (f32::from(color.a) * coverage).round() as u8;
                    if alpha > 0 {
                        self.canvas.fill(
                            Rect::new(edge, py, 1, 1),
                            Color::rgba(color.r, color.g, color.b, alpha),
                        );
                    }
                }
            }
        }
    }
    pub(crate) fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let s = self.scale;
        self.canvas.fill(
            Rect::new(self.sx(x), self.sy(y), w as u32 * s, h as u32 * s),
            self.palette.resolve(color),
        );
    }
    pub(crate) fn image(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        image: ImageView<'_>,
        filter: ScaleFilter,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let s = self.scale;
        let dst = Rect::new(
            self.sx(x),
            self.sy(y),
            (w as u32).saturating_mul(s),
            (h as u32).saturating_mul(s),
        );
        self.canvas.draw_image(image, dst, filter);
    }
    pub(crate) fn rounded(&mut self, x: i32, y: i32, w: i32, h: i32, radius: u32, color: Color) {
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
    pub(crate) fn circle(&mut self, x: i32, y: i32, d: i32, color: Color) {
        if d <= 0 {
            return;
        }
        let s = self.scale;
        self.canvas.circle(
            self.sx(x),
            self.sy(y),
            d as u32 * s,
            self.palette.resolve(color),
        );
    }
    pub(crate) fn border_rect(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, color: Color) {
        self.fill(x, y, w, t, color);
        self.fill(x, y + h - t, w, t, color);
        self.fill(x, y, t, h, color);
        self.fill(x + w - t, y, t, h, color);
    }
    pub(crate) fn rounded_border(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: u32,
        t: i32,
        color: Color,
        inside: Color,
    ) {
        if w <= 0 || h <= 0 || t <= 0 {
            return;
        }
        self.rounded(x, y, w, h, radius, color);
        self.rounded(
            x + t,
            y + t,
            (w - 2 * t).max(0),
            (h - 2 * t).max(0),
            radius.saturating_sub(t as u32),
            inside,
        );
    }
    pub(crate) fn text(
        &mut self,
        font: &Strike<'_>,
        x: i32,
        baseline: i32,
        text: &str,
        color: Color,
    ) {
        if text.is_empty() {
            return;
        }
        let sx = self.sx(x);
        let sy = self.sy(baseline);
        self.canvas.draw_text(
            &strike_copy(font),
            text,
            sx,
            sy,
            self.palette.resolve(color),
        );
    }
    fn text_on_accent(&mut self, font: &Strike<'_>, x: i32, baseline: i32, text: &str) {
        let sx = self.sx(x);
        let sy = self.sy(baseline);
        self.canvas
            .draw_text(&strike_copy(font), text, sx, sy, self.palette.on_accent);
    }
    pub(crate) fn text_width(&self, font: &Strike<'_>, text: &str) -> i32 {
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
                let ink = if run_highlight {
                    highlight_color
                } else {
                    color
                };
                self.text(font, cursor, baseline, run, ink);
                cursor += self.text_width(font, run);
                run_start = byte_pos;
            }
            run_highlight = is_hi;
        }
        if run_start < prefix.len() {
            let run = &prefix[run_start..];
            let ink = if run_highlight {
                highlight_color
            } else {
                color
            };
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
        if !crate::external_icons::draw_folder(p, x, y, 16) {
            p.rounded(x + 1, y + 2, 8, 5, 0, FOLDER_TAB);
            p.rounded(x, y + 4, 16, 10, 0, FOLDER);
        }
    } else {
        crate::file_icons::draw(
            p,
            x,
            y,
            16,
            crate::file_icons::FileIconKind::Generic,
            false,
            false,
        );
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
    if !entry.is_dir {
        if let Some(kind) = crate::file_icons::kind_for_name(entry.display()) {
            crate::file_icons::draw(p, x, y, 16, kind, entry.is_symlink, entry.broken);
            return;
        }
    }
    draw_icon_flags(p, x, y, entry.is_dir, entry.is_symlink, entry.broken);
}

const ICON_ARROW_LEFT: &str = include_str!("../assets/icons/arrow-left.svg");
const ICON_ARROW_RIGHT: &str = include_str!("../assets/icons/arrow-right.svg");
const ICON_ARROW_UP: &str = include_str!("../assets/icons/arrow-up.svg");
const ICON_ROTATE_CW: &str = include_str!("../assets/icons/rotate-cw.svg");
const ICON_CHEVRON_RIGHT: &str = include_str!("../assets/icons/chevron-right.svg");
const ICON_X: &str = include_str!("../assets/icons/x.svg");
const ICON_CHEVRON_UP: &str = include_str!("../assets/icons/chevron-up.svg");
const ICON_CHEVRON_DOWN: &str = include_str!("../assets/icons/chevron-down.svg");
const ICON_LIST: &str = include_str!("../assets/icons/list.svg");
const ICON_LAYOUT_GRID: &str = include_str!("../assets/icons/layout-grid.svg");
const ICON_TYPE: &str = include_str!("../assets/icons/type.svg");
const ICON_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.3 15.3 L20.5 20.5"/></svg>"#;

fn paint_sdf<F: Fn(f32, f32) -> f32>(
    p: &mut Painter<'_, '_>,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    color: Color,
    sdf: F,
) {
    if color.a == 0 {
        return;
    }
    let scale = p.scale as f32;
    let region = p.region;
    let rx = region.x as f32;
    let ry = region.y as f32;
    let px0 = ((min_x - rx) * scale).floor().max(0.0) as i32;
    let py0 = ((min_y - ry) * scale).floor().max(0.0) as i32;
    let px1 = ((max_x - rx) * scale).ceil().min(region.w as f32 * scale) as i32;
    let py1 = ((max_y - ry) * scale).ceil().min(region.h as f32 * scale) as i32;
    if px1 <= px0 || py1 <= py0 {
        return;
    }
    for py in py0..py1 {
        let ly = ry + (py as f32 + 0.5) / scale;
        for px in px0..px1 {
            let lx = rx + (px as f32 + 0.5) / scale;
            let distance = sdf(lx, ly);
            let coverage = (0.5 - distance * scale).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let alpha = (coverage * f32::from(color.a)).round() as u8;
            if alpha == 0 {
                continue;
            }
            p.canvas.fill(
                Rect::new(px, py, 1, 1),
                Color::rgba(color.r, color.g, color.b, alpha),
            );
        }
    }
}

fn draw_svg_icon(
    p: &mut Painter<'_, '_>,
    svg: &str,
    cx: f32,
    cy: f32,
    size: f32,
    stroke: f32,
    color: Color,
) {
    let icon = crate::svg::SvgIcon::from_svg(svg);
    let scale = size / 24.0;
    let stroke_logical = stroke * scale;
    let extent = size * 0.5 + stroke_logical;
    let resolved = p.palette.resolve(color);
    paint_sdf(
        p,
        cx - extent,
        cy - extent,
        cx + extent,
        cy + extent,
        resolved,
        |px, py| {
            let sx = 12.0 + (px - cx) / scale;
            let sy = 12.0 + (py - cy) / scale;
            icon.distance(sx, sy) * scale - stroke_logical * 0.5
        },
    );
}

fn draw_nav_icon(p: &mut Painter<'_, '_>, cx: i32, cy: i32, kind: usize, color: Color) {
    let svg = match kind {
        0 => ICON_ARROW_LEFT,
        1 => ICON_ARROW_RIGHT,
        2 => ICON_ARROW_UP,
        _ => ICON_ROTATE_CW,
    };
    draw_svg_icon(p, svg, cx as f32, cy as f32, 19.0, 2.0, color);
}

fn draw_path_separator(p: &mut Painter<'_, '_>, x: i32, cy: i32, color: Color) {
    draw_svg_icon(p, ICON_CHEVRON_RIGHT, x as f32, cy as f32, 16.0, 2.0, color);
}

#[cfg(test)]
mod geometric_icon_tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn compiled_file_shape_renders_body_fold_and_transparency() {
        let mut bytes = vec![0; 80 * 92 * 4];
        let mut canvas = Canvas::new(&mut bytes, 80, 92).unwrap();
        canvas.fill(Rect::new(0, 0, 80, 92), Color::rgb(255, 255, 255));
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 80, 92),
            scale: 1,
            palette: Theme::Porcelain.palette(),
        };
        crate::file_icons::draw(
            &mut painter,
            0,
            0,
            92,
            crate::file_icons::FileIconKind::Generic,
            false,
            false,
        );
        let pixel = |x: usize, y: usize| {
            let p = (y * 80 + x) * 4;
            [bytes[p + 2], bytes[p + 1], bytes[p]]
        };
        assert_eq!(pixel(0, 0), [255, 255, 255]);
        assert_eq!(pixel(25, 50), [182, 192, 206]);
        assert!(pixel(60, 16)[0] > pixel(25, 50)[0]);
        if let Ok(path) = std::env::var("RFILES_ICON_PREVIEW") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

    #[test]
    fn renders_repeated_grid_icons_without_svg_parsing() {
        let mut bytes = vec![0; 800 * 800 * 4];
        let mut canvas = Canvas::new(&mut bytes, 800, 800).unwrap();
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 400, 400),
            scale: 2,
            palette: Theme::Porcelain.palette(),
        };
        for row in 0..5 {
            for col in 0..5 {
                crate::file_icons::draw(
                    &mut painter,
                    col * 72,
                    row * 72,
                    64,
                    crate::file_icons::FileIconKind::Pdf,
                    false,
                    false,
                );
            }
        }
        assert!(bytes.chunks_exact(4).any(|pixel| pixel[2] != 0));
    }

    #[test]
    fn renders_compiled_folder_icons() {
        let kinds = [
            PlaceKind::Desktop,
            PlaceKind::Documents,
            PlaceKind::Downloads,
            PlaceKind::Pictures,
            PlaceKind::Music,
            PlaceKind::Videos,
        ];
        let mut bytes = vec![0; 192 * 128 * 4];
        let mut canvas = Canvas::new(&mut bytes, 192, 128).unwrap();
        canvas.fill(Rect::new(0, 0, 192, 128), Color::rgb(255, 255, 255));
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 192, 128),
            scale: 1,
            palette: Theme::Porcelain.palette(),
        };
        for (index, kind) in kinds.into_iter().enumerate() {
            let x = (index % 3) as i32 * 64;
            let y = (index / 3) as i32 * 64;
            assert!(crate::folder_icons::draw(&mut painter, x, y, 64, kind));
        }
        assert!(bytes.chunks_exact(4).any(|pixel| pixel[2] != 255));
        if let Ok(path) = std::env::var("RFILES_ICON_PREVIEW") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

    #[test]
    fn renders_windows11_this_pc_sidebar_icon() {
        let mut bytes = vec![0; 128 * 128 * 4];
        let mut canvas = Canvas::new(&mut bytes, 128, 128).unwrap();
        canvas.fill(Rect::new(0, 0, 128, 128), Color::rgb(255, 255, 255));
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 16, 16),
            scale: 8,
            palette: Theme::Porcelain.palette(),
        };
        draw_side_icon(&mut painter, 0, 0, PlaceKind::ThisPc);
        let pixels: Vec<[u8; 3]> = bytes
            .chunks_exact(4)
            .map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect();
        assert!(pixels.contains(&[68, 211, 235]));
        assert!(pixels.contains(&[150, 161, 171]));
        if let Ok(path) = std::env::var("RFILES_ICON_PREVIEW") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

    #[test]
    fn renders_every_compiled_file_icon() {
        use crate::file_icons::FileIconKind as Kind;
        let kinds = [
            Kind::Archive,
            Kind::Code,
            Kind::Config,
            Kind::Doc,
            Kind::Docx,
            Kind::Generic,
            Kind::Pdf,
            Kind::Ppt,
            Kind::Pptx,
            Kind::Txt,
            Kind::Xls,
            Kind::Xlsx,
        ];
        let mut bytes = vec![0; 320 * 276 * 4];
        let mut canvas = Canvas::new(&mut bytes, 320, 276).unwrap();
        canvas.fill(Rect::new(0, 0, 320, 276), Color::rgb(255, 255, 255));
        let mut painter = Painter {
            canvas: &mut canvas,
            region: Rect::new(0, 0, 320, 276),
            scale: 1,
            palette: Theme::Porcelain.palette(),
        };
        for (index, kind) in kinds.into_iter().enumerate() {
            crate::file_icons::draw(
                &mut painter,
                (index % 4) as i32 * 80,
                (index / 4) as i32 * 92,
                92,
                kind,
                false,
                false,
            );
        }
        assert!(bytes.chunks_exact(4).any(|pixel| pixel[0] != 255));
        if let Ok(path) = std::env::var("RFILES_ICON_PREVIEW") {
            std::fs::write(path, &bytes).unwrap();
        }
    }
}

fn draw_x(p: &mut Painter<'_, '_>, cx: f32, cy: f32, size: f32, color: Color) {
    draw_svg_icon(p, ICON_X, cx, cy, size, 2.0, color);
}

fn flat_triangle_up(
    p: &mut Painter<'_, '_>,
    cx: i32,
    top: i32,
    width: i32,
    height: i32,
    color: Color,
) {
    for row in 0..height.max(1) {
        let w = ((width as f32) * (row as f32 + 1.0) / height.max(1) as f32).round() as i32;
        p.fill(cx - w / 2, top + row, w.max(1), 1, color);
    }
}

fn flat_triangle_right(
    p: &mut Painter<'_, '_>,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    color: Color,
) {
    for row in 0..height.max(1) {
        let distance = (row - height / 2).abs();
        let w = width - distance;
        if w > 0 {
            p.fill(left, top + row, w, 1, color);
        }
    }
}

fn draw_side_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, kind: PlaceKind) {
    if crate::external_icons::draw_place(p, x, y, 16, kind) {
        return;
    }
    let cut = p.palette.surface;
    match kind {
        PlaceKind::Home => {
            let color = ACCENT;
            flat_triangle_up(p, x + 8, y + 1, 15, 8, color);
            p.rounded(x + 3, y + 7, 10, 8, 0, color);
            p.rounded(x + 7, y + 10, 2, 5, 0, cut);
        }
        PlaceKind::Desktop => {
            p.rounded(x + 1, y + 1, 14, 14, 0, Color::rgb(72, 132, 214));
            p.rounded(x + 2, y + 2, 12, 3, 0, Color::rgb(40, 44, 54));
            p.circle(x + 3, y + 3, 2, Color::rgb(245, 246, 250));
            p.fill(x + 10, y + 3, 3, 1, Color::rgb(220, 225, 235));
        }
        PlaceKind::Documents => {
            let color = PAPER_EDGE;
            p.rounded(x + 3, y + 1, 10, 14, 0, color);
            p.fill(x + 5, y + 5, 6, 1, cut);
            p.fill(x + 5, y + 8, 6, 1, cut);
            p.fill(x + 5, y + 11, 4, 1, cut);
        }
        PlaceKind::Downloads => {
            let color = Color::rgb(62, 165, 119);
            p.fill(x + 7, y + 1, 2, 7, color);
            for row in 0..5 {
                let w = 9 - row * 2;
                p.fill(x + 8 - w / 2, y + 7 + row, w.max(1), 1, color);
            }
            p.rounded(x + 1, y + 11, 2, 4, 0, color);
            p.rounded(x + 13, y + 11, 2, 4, 0, color);
            p.rounded(x + 2, y + 14, 12, 2, 0, color);
            p.fill(x + 3, y + 12, 10, 2, color);
        }
        PlaceKind::Pictures => {
            let color = ACCENT;
            p.rounded(x + 1, y + 2, 14, 12, 0, color);
            p.circle(x + 5, y + 4, 3, cut);
            flat_triangle_up(p, x + 8, y + 6, 12, 7, cut);
            flat_triangle_up(p, x + 5, y + 9, 7, 4, cut);
        }
        PlaceKind::Music => {
            let color = Color::rgb(225, 139, 67);
            p.rounded(x + 2, y + 10, 5, 4, 0, color);
            p.rounded(x + 9, y + 9, 5, 4, 0, color);
            p.fill(x + 6, y + 4, 1, 8, color);
            p.fill(x + 13, y + 3, 1, 8, color);
            p.fill(x + 6, y + 3, 8, 2, color);
        }
        PlaceKind::Videos => {
            let color = Color::rgb(149, 113, 213);
            p.rounded(x + 1, y + 2, 14, 12, 0, color);
            flat_triangle_right(p, x + 5, y + 5, 6, 7, cut);
        }
        PlaceKind::RecycleBin => {
            let color = PAPER_EDGE;
            p.rounded(x + 6, y + 1, 4, 2, 0, color);
            p.fill(x + 2, y + 3, 12, 2, color);
            p.rounded(x + 3, y + 5, 10, 9, 0, color);
            p.fill(x + 6, y + 7, 1, 5, cut);
            p.fill(x + 9, y + 7, 1, 5, cut);
        }
        PlaceKind::ThisPc => {
            p.rounded(x + 1, y + 1, 14, 10, 0, Color::rgb(15, 113, 184));
            p.rounded(x + 2, y + 2, 12, 8, 0, Color::rgb(26, 157, 215));
            p.rounded(x + 3, y + 3, 5, 4, 0, Color::rgb(68, 211, 235));
            p.rounded(x + 7, y + 6, 6, 3, 0, Color::rgb(18, 132, 201));
            p.fill(x + 7, y + 11, 2, 2, Color::rgb(176, 184, 190));
            p.rounded(x + 4, y + 13, 8, 2, 0, Color::rgb(150, 161, 171));
        }
        PlaceKind::Partition => {
            let color = PAPER_EDGE;
            p.rounded(x + 1, y + 4, 14, 9, 0, color);
            p.fill(x + 3, y + 8, 6, 1, cut);
            p.circle(x + 11, y + 7, 3, cut);
        }
    }
}

fn draw_flat_settings_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, color: Color) {
    let cx = x + 8;
    let cy = y + 8;
    // Solid gear silhouette: eight lobes, filled ring and centre.
    for (dx, dy) in [
        (0, -6),
        (0, 6),
        (-6, 0),
        (6, 0),
        (-4, -4),
        (4, -4),
        (-4, 4),
        (4, 4),
    ] {
        p.circle(cx + dx - 2, cy + dy - 2, 4, color);
    }
    p.circle(cx - 5, cy - 5, 10, color);
    p.circle(cx - 3, cy - 3, 6, p.palette.surface);
    p.circle(cx - 2, cy - 2, 4, color);
}

fn subtle_border(p: &Painter<'_, '_>) -> Color {
    let border = p.palette.border;
    let lift = |value: u8| -> u8 { (u16::from(value) + (255 - u16::from(value)) / 10) as u8 };
    Color::rgb(lift(border.r), lift(border.g), lift(border.b))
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
    if state.overlay_rect == Some(region)
        && (state.menu.is_some()
            || state.dialog.is_some()
            || state.settings.is_some()
            || state.preview.is_some()
            || (state.search.open && state.search.universal))
    {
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
}

fn draw_file_scrollbar(state: &Files, p: &mut Painter<'_, '_>) {
    if state.scrollbar_visible_until.is_none() {
        return;
    }
    let Some(geo) = view::scrollbar(
        &state.layout,
        state.active_view_mode(),
        state.view_len(),
        state.grid_zoom,
    ) else {
        return;
    };
    if !p.intersects(
        geo.track.x,
        geo.track.y,
        geo.track.w as i32,
        geo.track.h as i32,
    ) {
        return;
    }
    p.rounded(
        geo.track.x,
        geo.track.y,
        geo.track.w as i32,
        geo.track.h as i32,
        0,
        FIELD,
    );
    let thumb = geo.thumb_rect(state.scroll);
    p.rounded(thumb.x, thumb.y, thumb.w as i32, thumb.h as i32, 0, ACCENT);
    let ink = p.palette.on_accent;
    let cx = thumb.x + thumb.w as i32 / 2;
    let cy = thumb.y + thumb.h as i32 / 2;
    if thumb.h >= 20 {
        for dy in [-4, 0, 4] {
            p.rounded(cx - 1, cy + dy, 2, 2, 0, ink);
        }
    }
}

fn draw_tabs(state: &Files, p: &mut Painter<'_, '_>, layout: &Layout, fonts: &Fonts) {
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

fn draw_search_bar(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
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

fn paint_ghost(state: &Files, p: &mut Painter<'_, '_>, fonts: &Fonts, ghost: &GhostIcon) {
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

fn draw_universal_search(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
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

struct PreviewWrappedLine {
    text: String,
    heading: bool,
    muted: bool,
    rule: bool,
}

fn preview_break_word(
    p: &Painter<'_, '_>,
    font: &Strike<'_>,
    word: &str,
    max_w: i32,
    out: &mut Vec<String>,
) -> String {
    let mut current = String::new();
    for ch in word.chars() {
        let mut trial = current.clone();
        trial.push(ch);
        if !current.is_empty() && p.text_width(font, &trial) > max_w {
            out.push(std::mem::take(&mut current));
            current.push(ch);
        } else {
            current.push(ch);
        }
    }
    current
}

fn preview_wrap_text(
    p: &Painter<'_, '_>,
    font: &Strike<'_>,
    line: &str,
    max_w: i32,
) -> Vec<String> {
    if line.is_empty() {
        return vec![String::new()];
    }
    if max_w <= 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut current = String::new();
    for word in line.split_whitespace() {
        if current.is_empty() {
            if p.text_width(font, word) <= max_w {
                current.push_str(word);
            } else {
                let rest = preview_break_word(p, font, word, max_w, &mut out);
                current = rest;
            }
        } else {
            let mut trial = current.clone();
            trial.push(' ');
            trial.push_str(word);
            if p.text_width(font, &trial) <= max_w {
                current = trial;
            } else {
                out.push(std::mem::take(&mut current));
                if p.text_width(font, word) <= max_w {
                    current.push_str(word);
                } else {
                    let rest = preview_break_word(p, font, word, max_w, &mut out);
                    current = rest;
                }
            }
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn push_preview_wrapped(
    out: &mut Vec<PreviewWrappedLine>,
    p: &Painter<'_, '_>,
    font: &Strike<'_>,
    line: &str,
    max_w: i32,
    heading: bool,
    muted: bool,
) {
    let wrapped = preview_wrap_text(p, font, line, max_w);
    if wrapped.is_empty() {
        out.push(PreviewWrappedLine {
            text: String::new(),
            heading,
            muted,
            rule: false,
        });
    }
    for text in wrapped {
        out.push(PreviewWrappedLine {
            text,
            heading,
            muted,
            rule: false,
        });
    }
}

fn preview_markdown_heading(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|&ch| ch == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &line[hashes..];
    if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') {
        Some(rest.trim_start())
    } else {
        None
    }
}

fn preview_is_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3
        && (trimmed.chars().all(|ch| ch == '-')
            || trimmed.chars().all(|ch| ch == '*')
            || trimmed.chars().all(|ch| ch == '_'))
}

fn build_preview_lines(
    p: &Painter<'_, '_>,
    fonts: &Fonts,
    text: &str,
    markdown: bool,
    binary: bool,
    max_w: i32,
) -> Vec<PreviewWrappedLine> {
    let mut lines = Vec::new();
    if binary {
        for raw in text.lines() {
            push_preview_wrapped(&mut lines, p, &fonts.mono, raw, max_w, false, true);
        }
        return lines;
    }
    let mut in_code = false;
    for raw in text.lines() {
        let expanded = raw.replace('\t', "    ");
        if markdown {
            let trimmed = expanded.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_code = !in_code;
                continue;
            }
            if in_code {
                push_preview_wrapped(&mut lines, p, &fonts.mono, &expanded, max_w, false, true);
                continue;
            }
            if preview_is_rule(trimmed) {
                lines.push(PreviewWrappedLine {
                    text: String::new(),
                    heading: false,
                    muted: true,
                    rule: true,
                });
                continue;
            }
            if let Some(heading) = preview_markdown_heading(trimmed) {
                push_preview_wrapped(&mut lines, p, &fonts.mono, heading, max_w, true, false);
                continue;
            }
        }
        push_preview_wrapped(&mut lines, p, &fonts.mono, &expanded, max_w, false, false);
    }
    if text.is_empty() {
        lines.push(PreviewWrappedLine {
            text: String::new(),
            heading: false,
            muted: true,
            rule: false,
        });
    }
    lines
}

fn draw_quick_preview(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
    let r = preview::preview_rect(&state.layout);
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
    let Some(preview) = state.preview.as_mut() else {
        return;
    };
    p.fill(r.x + 1, r.y + 39, (r.w as i32 - 2).max(0), 1, BORDER);
    p.text_fit(
        &fonts.title,
        r.x + 16,
        r.y + 27,
        &preview.title,
        (r.w as i32 - 32).max(0),
        TEXT,
    );
    let content = preview::preview_content_rect(r);
    let mut new_scroll = preview.scroll;
    let mut footer = String::from("Release Space or Esc to close");
    let content_color = Color::rgb(170, 52, 52);
    match &preview.content {
        PreviewContent::Loading => {
            let message = "Loading preview...";
            let width = p.text_width(&fonts.body, message);
            p.text(
                &fonts.body,
                content.x + ((content.w as i32 - width) / 2).max(8),
                content.y + (content.h as i32 / 2).max(24),
                message,
                MUTED,
            );
        }
        PreviewContent::Error(message) => {
            let width = p.text_width(&fonts.body, message);
            p.text(
                &fonts.body,
                content.x + ((content.w as i32 - width) / 2).max(8),
                content.y + (content.h as i32 / 2).max(24),
                message,
                content_color,
            );
        }
        PreviewContent::Image(thumb) => {
            let avail_w = (content.w as i32 - 24).max(1);
            let avail_h = (content.h as i32 - 24).max(1);
            let tw = thumb.width().max(1) as i64;
            let th = thumb.height().max(1) as i64;
            let (dw, dh) = if tw * avail_h as i64 > th * avail_w as i64 {
                let dw = avail_w;
                let dh = ((th * dw as i64 + tw / 2) / tw).max(1) as i32;
                (dw, dh)
            } else {
                let dh = avail_h;
                let dw = ((tw * dh as i64 + th / 2) / th).max(1) as i32;
                (dw, dh)
            };
            let dx = content.x + 12 + (avail_w - dw) / 2;
            let dy = content.y + 12 + (avail_h - dh) / 2;
            if let Some(view) = ImageView::new(
                thumb.pixels(),
                thumb.width(),
                thumb.height(),
                thumb.format(),
            ) {
                p.image(dx, dy, dw, dh, view, ScaleFilter::Bilinear);
            }
            footer = format!(
                "{} px quick preview  ·  Release Space or Esc to close",
                preview.image_dim
            );
        }
        PreviewContent::Text {
            text,
            truncated,
            markdown,
            binary,
        } => {
            let line_h = if *binary { 18 } else { 22 };
            let max_w = (content.w as i32 - 24).max(1);
            let lines = build_preview_lines(p, fonts, text, *markdown, *binary, max_w);
            let visible = ((content.h as i32 - 16) / line_h).max(1) as usize;
            let max_scroll = lines.len().saturating_sub(visible);
            if new_scroll > max_scroll {
                new_scroll = max_scroll;
            }
            let x = content.x + 12;
            let top = content.y + 8;
            for (offset, line) in lines.iter().skip(new_scroll).take(visible).enumerate() {
                let y = top + offset as i32 * line_h;
                if line.rule {
                    p.fill(x, y + line_h / 2, max_w, 1, BORDER);
                    continue;
                }
                let ink = if line.heading {
                    ACCENT
                } else if line.muted {
                    MUTED
                } else {
                    TEXT
                };
                let baseline = if *binary { y + 13 } else { y + 16 };
                p.text_fit(&fonts.mono, x, baseline, &line.text, max_w, ink);
            }
            footer = if *binary {
                if *truncated {
                    "Binary preview (truncated)  ·  Scroll with wheel or arrows  ·  Release Space or Esc to close".into()
                } else {
                    "Binary preview  ·  Scroll with wheel or arrows  ·  Release Space or Esc to close".into()
                }
            } else if *truncated {
                "Preview truncated  ·  Scroll with wheel or arrows  ·  Release Space or Esc to close".into()
            } else {
                "Scroll with wheel or arrows  ·  Release Space or Esc to close".into()
            };
        }
    }
    preview.scroll = new_scroll;
    let footer_rect = preview::preview_footer_rect(r);
    p.fill(
        r.x + 1,
        footer_rect.y,
        (r.w as i32 - 2).max(0),
        1,
        BORDER,
    );
    p.text_fit(
        &fonts.small,
        r.x + 16,
        footer_rect.y + 18,
        &footer,
        (r.w as i32 - 32).max(0),
        MUTED,
    );
}

fn paint_overlay(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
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

fn draw_close(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout) {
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

fn draw_settings_dropdown(
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    rect: Rect,
    label: &str,
    open: bool,
) {
    p.rounded_border(
        rect.x,
        rect.y,
        rect.w as i32,
        rect.h as i32,
        0,
        1,
        if open { ACCENT } else { BORDER },
        if open { SELECT } else { FIELD },
    );
    p.text_fit(
        &fonts.body,
        rect.x + 14,
        rect.y + 21,
        label,
        (rect.w as i32 - 46).max(1),
        TEXT,
    );
    draw_svg_icon(
        p,
        ICON_CHEVRON_DOWN,
        (rect.x + rect.w as i32 - 18) as f32,
        rect.y as f32 + 16.0,
        16.0,
        2.0,
        TEXT,
    );
}

fn draw_settings_section_appearance(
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
    if crate::theme::Theme::count() > settings::THEME_ROWS {
        p.text_fit_right(
            &fonts.small,
            settings::content_x(r) + settings::content_w(r),
            settings::appearance::theme_label_y(r),
            "Scroll to see more",
            180,
            MUTED,
        );
    }
    let list = settings::theme_list_rect(r);
    p.rounded(list.x, list.y, list.w as i32, list.h as i32, 0, FIELD);
    for row in 0..settings::THEME_ROWS {
        let Some(theme) = crate::theme::Theme::at(modal.theme_scroll + row) else {
            break;
        };
        let rect = settings::theme_row_rect(r, row);
        let selected = theme == state.theme;
        let inner = Rect::new(
            rect.x + 4,
            rect.y + 2,
            rect.w.saturating_sub(8),
            rect.h.saturating_sub(4),
        );
        if selected {
            p.rounded(inner.x, inner.y, inner.w as i32, inner.h as i32, 0, SELECT);
        }
        let palette = theme.palette();
        p.rounded(rect.x + 8, rect.y + 4, 22, 22, 0, palette.side);
        p.circle(rect.x + 14, rect.y + 10, 10, palette.accent);
        p.text_fit(
            &fonts.body,
            rect.x + 38,
            rect.y + 20,
            theme.label(),
            rect.w as i32 - 50,
            TEXT,
        );
    }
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
}

fn draw_settings_section_view(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    r: Rect,
) {
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::view_label_y(r),
        "VIEW & KEYBOARD",
        TEXT,
    );
    for (index, mode) in [ViewMode::List, ViewMode::Grid].into_iter().enumerate() {
        let rect = settings::view_button_rect(r, index);
        let selected = state.view_mode == mode;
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
        let svg = match mode {
            ViewMode::List => ICON_LIST,
            ViewMode::Grid | ViewMode::ThisPc => ICON_LAYOUT_GRID,
        };
        let label = mode.label();
        let label_w = p.text_width(&fonts.body, label);
        let content_w = 16 + 8 + label_w;
        let start_x = rect.x + (rect.w as i32 - content_w) / 2;
        draw_svg_icon(
            p,
            svg,
            start_x as f32 + 8.0,
            rect.y as f32 + 16.0,
            16.0,
            2.0,
            TEXT,
        );
        p.text(&fonts.body, start_x + 24, rect.y + 21, label, TEXT);
    }
    let vim_rect = settings::view_button_rect(r, 2);
    p.rounded(
        vim_rect.x,
        vim_rect.y,
        vim_rect.w as i32,
        vim_rect.h as i32,
        0,
        if state.vim.enabled { SELECT } else { FIELD },
    );
    if state.vim.enabled {
        p.rounded_border(
            vim_rect.x,
            vim_rect.y,
            vim_rect.w as i32,
            vim_rect.h as i32,
            0,
            1,
            ACCENT,
            SELECT,
        );
    }
    let vim_label = if state.vim.enabled {
        "Vim ON"
    } else {
        "Vim OFF"
    };
    let vim_width = p.text_width(&fonts.body, vim_label);
    p.text(
        &fonts.body,
        vim_rect.x + (vim_rect.w as i32 - vim_width) / 2,
        vim_rect.y + 21,
        vim_label,
        TEXT,
    );
    p.fill(
        settings::content_x(r),
        settings::view::hidden_label_y(r) - 16,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::hidden_label_y(r),
        "HIDDEN FILES",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::view::hidden_label_y(r),
        "Show dotfiles and hidden items",
        300,
        MUTED,
    );
    let hidden_row = settings::view::hidden_row_rect(r);
    p.text(
        &fonts.body,
        hidden_row.x,
        hidden_row.y + 21,
        "Show hidden files",
        TEXT,
    );
    let hidden_switch = settings::view::hidden_switch_rect(r);
    let hidden_on = state.show_hidden;
    let state_label = if hidden_on { "Yes" } else { "No" };
    let state_w = p.text_width(&fonts.body, state_label);
    p.text(
        &fonts.body,
        hidden_switch.x - 10 - state_w,
        hidden_row.y + 21,
        state_label,
        if hidden_on { TEXT } else { MUTED },
    );
    p.rounded_border(
        hidden_switch.x,
        hidden_switch.y,
        hidden_switch.w as i32,
        hidden_switch.h as i32,
        11,
        1,
        if hidden_on { ACCENT } else { BORDER },
        if hidden_on { ACCENT } else { FIELD },
    );
    let knob_d = 14;
    let knob_x = if hidden_on {
        hidden_switch.x + hidden_switch.w as i32 - knob_d - 4
    } else {
        hidden_switch.x + 4
    };
    p.circle(
        knob_x,
        hidden_switch.y + ((hidden_switch.h as i32 - knob_d) / 2),
        knob_d,
        if hidden_on {
            p.palette.on_accent
        } else {
            p.palette.surface
        },
    );
    p.fill(
        settings::content_x(r),
        settings::view::scroll_label_y(r) - 16,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::scroll_label_y(r),
        "SCROLL SPEED",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::view::scroll_label_y(r),
        "Pixels moved per wheel notch",
        300,
        MUTED,
    );
    let speed_minus = settings::scroll_minus_rect(r);
    let speed_value = settings::scroll_value_rect(r);
    let speed_plus = settings::scroll_plus_rect(r);
    for rect in [speed_minus, speed_plus] {
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, FIELD);
    }
    p.text(&fonts.body, speed_minus.x + 10, speed_minus.y + 19, "-", TEXT);
    p.text(&fonts.body, speed_plus.x + 9, speed_plus.y + 19, "+", TEXT);
    let mut speed_text = StackString::new();
    let _ = write!(&mut speed_text, "{} px", state.scroll_speed);
    let speed_w = p.text_width(&fonts.small, speed_text.as_str());
    p.text(
        &fonts.small,
        speed_value.x + (speed_value.w as i32 - speed_w) / 2,
        speed_value.y + 18,
        speed_text.as_str(),
        TEXT,
    );
    p.fill(
        settings::content_x(r),
        settings::view::repeat_label_y(r) - 16,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::repeat_label_y(r),
        "KEY REPEAT",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::view::repeat_label_y(r),
        "Actions per second while holding a key",
        300,
        MUTED,
    );
    let repeat_minus = settings::repeat_minus_rect(r);
    let repeat_value = settings::repeat_value_rect(r);
    let repeat_plus = settings::repeat_plus_rect(r);
    for rect in [repeat_minus, repeat_plus] {
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, FIELD);
    }
    p.text(&fonts.body, repeat_minus.x + 10, repeat_minus.y + 19, "-", TEXT);
    p.text(&fonts.body, repeat_plus.x + 9, repeat_plus.y + 19, "+", TEXT);
    let mut repeat_text = StackString::new();
    let _ = write!(&mut repeat_text, "{} /s", state.key_repeat_rate);
    let repeat_w = p.text_width(&fonts.small, repeat_text.as_str());
    p.text(
        &fonts.small,
        repeat_value.x + (repeat_value.w as i32 - repeat_w) / 2,
        repeat_value.y + 18,
        repeat_text.as_str(),
        TEXT,
    );
    p.fill(
        settings::content_x(r),
        settings::view::notice_label_y(r) - 16,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::view::notice_label_y(r),
        "NOTIFICATION TIMEOUT",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::view::notice_label_y(r),
        "Seconds before status notifications disappear",
        320,
        MUTED,
    );
    let notice_minus = settings::notice_minus_rect(r);
    let notice_value = settings::notice_value_rect(r);
    let notice_plus = settings::notice_plus_rect(r);
    for rect in [notice_minus, notice_plus] {
        p.rounded(rect.x, rect.y, rect.w as i32, rect.h as i32, 0, FIELD);
    }
    p.text(&fonts.body, notice_minus.x + 10, notice_minus.y + 19, "-", TEXT);
    p.text(&fonts.body, notice_plus.x + 9, notice_plus.y + 19, "+", TEXT);
    let mut notice_text = StackString::new();
    let _ = write!(&mut notice_text, "{} s", state.notice_timeout);
    let notice_w = p.text_width(&fonts.small, notice_text.as_str());
    p.text(
        &fonts.small,
        notice_value.x + (notice_value.w as i32 - notice_w) / 2,
        notice_value.y + 18,
        notice_text.as_str(),
        TEXT,
    );
}

fn draw_settings_section_thumbnails(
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

fn draw_settings_section_apps(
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

fn draw_settings_section_window(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    r: Rect,
) {
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::window::window_bar_label_y(r),
        "WINDOW BAR",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::window::window_bar_label_y(r),
        "Native titlebar or custom frameless bar",
        300,
        MUTED,
    );
    for (index, bar) in crate::window_bar::WindowBar::ALL.into_iter().enumerate() {
        let rect = settings::window_bar_button_rect(r, index);
        let selected = state.window_bar == bar;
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
        let label = bar.label();
        let width = p.text_width(&fonts.body, label);
        p.text(
            &fonts.body,
            rect.x + (rect.w as i32 - width) / 2,
            rect.y + 21,
            label,
            TEXT,
        );
    }
    p.fill(
        settings::content_x(r),
        settings::window::titlebar_label_y(r) - 18,
        settings::content_w(r),
        1,
        BORDER,
    );
    p.text(
        &fonts.small,
        settings::content_x(r),
        settings::window::titlebar_label_y(r),
        "CUSTOM TITLEBAR",
        TEXT,
    );
    p.text_fit_right(
        &fonts.small,
        settings::content_x(r) + settings::content_w(r),
        settings::window::titlebar_label_y(r),
        "Add, remove or reorder controls",
        300,
        MUTED,
    );
    for (index, action) in crate::titlebar::TitlebarAction::ALL.into_iter().enumerate() {
        let row = settings::titlebar_row_rect(r, index);
        p.rounded(row.x, row.y, row.w as i32, row.h as i32, 0, FIELD);
        p.text(&fonts.small, row.x + 12, row.y + 19, action.label(), TEXT);
        let toggle = settings::titlebar_toggle_rect(r, index);
        let enabled = state.titlebar.enabled(action);
        p.rounded(
            toggle.x,
            toggle.y,
            toggle.w as i32,
            toggle.h as i32,
            0,
            if enabled { SELECT } else { CLOSE_BG },
        );
        let toggle_label = if enabled { "Remove" } else { "Add" };
        let tw = p.text_width(&fonts.small, toggle_label);
        p.text(
            &fonts.small,
            toggle.x + (toggle.w as i32 - tw) / 2,
            toggle.y + 16,
            toggle_label,
            TEXT,
        );
        let left = settings::titlebar_left_rect(r, index);
        let right = settings::titlebar_right_rect(r, index);
        for (arrow, rect) in [("<", left), (">", right)] {
            p.rounded(
                rect.x,
                rect.y,
                rect.w as i32,
                rect.h as i32,
                0,
                if enabled { FIELD } else { CLOSE_BG },
            );
            let aw = p.text_width(&fonts.body, arrow);
            p.text(
                &fonts.body,
                rect.x + (rect.w as i32 - aw) / 2,
                rect.y + 17,
                arrow,
                if enabled { TEXT } else { FAINT },
            );
        }
    }
    #[cfg(not(windows))]
    crate::resize_mode::draw(p, r, fonts, state.resize_mode);
}

fn draw_settings_section_updates(
    state: &Files,
    p: &mut Painter<'_, '_>,
    fonts: &Fonts,
    r: Rect,
) {
    let x = settings::content_x(r);
    let w = settings::content_w(r);
    p.text(
        &fonts.small,
        x,
        settings::updates::update_label_y(r),
        "SOFTWARE UPDATE",
        TEXT,
    );
    let status_rect = settings::updates::update_status_rect(r);
    p.rounded(
        status_rect.x,
        status_rect.y,
        status_rect.w as i32,
        status_rect.h as i32,
        0,
        FIELD,
    );
    let current = crate::update::short_commit(crate::update::build_commit());
    p.text(
        &fonts.small,
        status_rect.x + 14,
        status_rect.y + 22,
        &format!("Installed build: {current}"),
        MUTED,
    );
    let (headline, detail, color, button_label, enabled) = match &state.update_status {
        crate::update::UpdateStatus::Idle => (
            "Not checked yet".to_string(),
            "Compare the installed build with the latest main commit.".to_string(),
            TEXT,
            "Check for updates",
            true,
        ),
        crate::update::UpdateStatus::Checking => (
            "Checking for updates...".to_string(),
            "Comparing the installed build with the latest main commit.".to_string(),
            TEXT,
            "Working...",
            false,
        ),
        crate::update::UpdateStatus::UpToDate { current, latest } => (
            "Up to date".to_string(),
            format!(
                "Installed {} · latest {}",
                crate::update::short_commit(current),
                crate::update::short_commit(latest)
            ),
            TEXT,
            "Check again",
            true,
        ),
        crate::update::UpdateStatus::Available { current, latest } => (
            "Update available".to_string(),
            format!(
                "Installed {} · latest {} · confirm with Update now",
                crate::update::short_commit(current),
                crate::update::short_commit(latest)
            ),
            ACCENT,
            "Update now",
            true,
        ),
        crate::update::UpdateStatus::Updating { latest, message } => (
            "Updating...".to_string(),
            format!("Latest {} · {message}", crate::update::short_commit(latest)),
            ACCENT,
            "Working...",
            false,
        ),
        crate::update::UpdateStatus::Updated { latest } => (
            "Updated — restart rfiles".to_string(),
            format!(
                "Built {} from the latest source",
                crate::update::short_commit(latest)
            ),
            TEXT,
            "Check again",
            true,
        ),
        crate::update::UpdateStatus::CheckError(error) => (
            "Check failed".to_string(),
            error.clone(),
            Color::rgb(170, 52, 52),
            "Try again",
            true,
        ),
        crate::update::UpdateStatus::UpdateError(error) => (
            "Update failed".to_string(),
            error.clone(),
            Color::rgb(170, 52, 52),
            "Try again",
            true,
        ),
    };
    p.text_fit(
        &fonts.body,
        status_rect.x + 14,
        status_rect.y + 52,
        &headline,
        status_rect.w as i32 - 28,
        color,
    );
    p.text_fit(
        &fonts.small,
        status_rect.x + 14,
        status_rect.y + 80,
        &detail,
        status_rect.w as i32 - 28,
        if matches!(
            &state.update_status,
            crate::update::UpdateStatus::CheckError(_)
                | crate::update::UpdateStatus::UpdateError(_)
        ) {
            Color::rgb(170, 52, 52)
        } else {
            MUTED
        },
    );
    let button = settings::updates::update_button_rect(r);
    if enabled {
        p.rounded(
            button.x,
            button.y,
            button.w as i32,
            button.h as i32,
            0,
            ACCENT,
        );
        let label_w = p.text_width(&fonts.body, button_label);
        p.text_on_accent(
            &fonts.body,
            button.x + (button.w as i32 - label_w) / 2,
            button.y + 21,
            button_label,
        );
    } else {
        p.rounded(
            button.x,
            button.y,
            button.w as i32,
            button.h as i32,
            0,
            FIELD,
        );
        let label_w = p.text_width(&fonts.body, button_label);
        p.text(
            &fonts.body,
            button.x + (button.w as i32 - label_w) / 2,
            button.y + 21,
            button_label,
            MUTED,
        );
    }
    p.text_fit(
        &fonts.small,
        x,
        button.y + 54,
        "Checks the latest main commit and asks for confirmation before updating.",
        w,
        MUTED,
    );
}

fn draw_settings_modal(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
    let Some(modal) = state.settings.clone() else {
        return;
    };
    let r = settings::modal_rect(&state.layout);
    let surface = p.palette.surface;
    p.rounded_border(r.x, r.y, r.w as i32, r.h as i32, 0, 1, BORDER, surface);
    p.text(&fonts.title, r.x + 24, r.y + 32, "Settings", TEXT);
    p.text(&fonts.small, r.x + 24, r.y + 51, modal.section.label(), MUTED);
    let close = settings::close_rect(r);
    p.rounded(close.x, close.y, close.w as i32, close.h as i32, 0, FIELD);
    draw_x(
        p,
        close.x as f32 + close.w as f32 / 2.0,
        close.y as f32 + close.h as f32 / 2.0,
        13.0,
        MUTED,
    );
    p.fill(
        r.x + 16,
        r.y + settings::HEADER_H - 6,
        r.w.saturating_sub(32) as i32,
        1,
        BORDER,
    );
    for (index, section) in settings::SettingsSection::ALL.into_iter().enumerate() {
        let item = settings::nav_item_rect(r, index);
        let active = section == modal.section;
        if active {
            p.rounded(item.x, item.y, item.w as i32, item.h as i32, 0, SELECT);
            p.rounded_border(
                item.x,
                item.y,
                item.w as i32,
                item.h as i32,
                0,
                1,
                ACCENT,
                SELECT,
            );
        }
        p.text_fit(
            &fonts.body,
            item.x + 16,
            item.y + 22,
            section.label(),
            item.w as i32 - 24,
            if active { TEXT } else { MUTED },
        );
    }
    let clip = settings::content_clip_rect(r);
    p.fill(clip.x, clip.y, 1, clip.h as i32, BORDER);
    let scale = p.scale;
    let saved_region_y = p.region.y;
    p.canvas.clip(Rect::new(
        ((clip.x - p.region.x) * scale as i32).max(0),
        ((clip.y - p.region.y) * scale as i32).max(0),
        clip.w.saturating_mul(scale),
        clip.h.saturating_mul(scale),
    ));
    p.region.y = r.y + modal.scroll();
    match modal.section {
        settings::SettingsSection::Appearance => {
            draw_settings_section_appearance(state, p, fonts, &modal, r)
        }
        settings::SettingsSection::View => draw_settings_section_view(state, p, fonts, r),
        settings::SettingsSection::Thumbnails => {
            draw_settings_section_thumbnails(state, p, fonts, r)
        }
        settings::SettingsSection::Apps => draw_settings_section_apps(state, p, fonts, r),
        settings::SettingsSection::Window => draw_settings_section_window(state, p, fonts, r),
        settings::SettingsSection::Update => draw_settings_section_updates(state, p, fonts, r),
    }
    p.region.y = saved_region_y;
    p.canvas.clip(Rect::new(
        0,
        0,
        p.region.w.saturating_mul(scale),
        p.region.h.saturating_mul(scale),
    ));
    let max_page = settings::max_scroll(r, modal.section);
    if max_page > 0 {
        let track_top = clip.y + 8;
        let track_h = (clip.h as i32 - 16).max(1);
        let thumb_h = (track_h as i64 * clip.h as i64 / (clip.h as i64 + max_page as i64))
            .clamp(24, track_h as i64) as i32;
        let travel = (track_h - thumb_h).max(0);
        let thumb_y = track_top + modal.scroll() * travel / max_page.max(1);
        p.rounded(r.x + r.w as i32 - 10, track_top, 3, track_h, 0, FIELD);
        p.rounded(r.x + r.w as i32 - 10, thumb_y, 3, thumb_h, 0, ACCENT);
    }
    let done = settings::done_rect(r);
    p.fill(
        r.x + 20,
        done.y - 12,
        r.w.saturating_sub(40) as i32,
        1,
        BORDER,
    );
    #[cfg(not(windows))]
    {
        let default_button = settings::default_button_rect(r);
        p.rounded(
            default_button.x,
            default_button.y,
            default_button.w as i32,
            default_button.h as i32,
            0,
            FIELD,
        );
        let default_label = "Set as default";
        let default_w = p.text_width(&fonts.body, default_label);
        p.text(
            &fonts.body,
            default_button.x + (default_button.w as i32 - default_w) / 2,
            default_button.y + 20,
            default_label,
            TEXT,
        );
    }
    p.rounded(done.x, done.y, done.w as i32, done.h as i32, 0, ACCENT);
    let done_w = p.text_width(&fonts.body, "Done");
    p.text_on_accent(
        &fonts.body,
        done.x + (done.w as i32 - done_w) / 2,
        done.y + 20,
        "Done",
    );
    let appearance_scroll = modal.section_scroll[settings::SettingsSection::Appearance.index()];
    if modal.font_dropdown_open {
        let popup = settings::font_popup_rect(
            &state.layout,
            r,
            appearance_scroll,
            crate::font::FontChoice::ALL.len(),
        );
        p.rounded_border(
            popup.x,
            popup.y,
            popup.w as i32,
            popup.h as i32,
            0,
            1,
            BORDER,
            surface,
        );
        let search = settings::font_popup_search_rect(popup);
        p.rounded_border(
            search.x,
            search.y,
            search.w as i32,
            search.h as i32,
            0,
            1,
            ACCENT,
            FIELD,
        );
        let search_text = if modal.font_search.is_empty() {
            "Search fonts...".to_string()
        } else {
            format!("{}|", modal.font_search)
        };
        p.text_fit(
            &fonts.small,
            search.x + 10,
            search.y + 19,
            &search_text,
            search.w as i32 - 20,
            if modal.font_search.is_empty() {
                MUTED
            } else {
                TEXT
            },
        );
        let matches = settings::filtered_fonts(&modal.font_search);
        if matches.is_empty() {
            p.text(&fonts.small, popup.x + 14, search.y + 43, "No fonts", MUTED);
        }
        for (index, choice) in matches.into_iter().enumerate() {
            let row = settings::font_popup_option_rect(popup, index);
            if state.font_choice == choice {
                p.rounded(row.x, row.y, row.w as i32, row.h as i32, 0, SELECT);
            }
            p.text_fit(
                &fonts.body,
                row.x + 12,
                row.y + 19,
                choice.label(),
                row.w as i32 - 24,
                TEXT,
            );
        }
    }
    if modal.icon_dropdown_open {
        let total = settings::icon_option_count(&modal);
        let popup = settings::icon_popup_rect(&state.layout, r, appearance_scroll, total);
        p.rounded_border(
            popup.x,
            popup.y,
            popup.w as i32,
            popup.h as i32,
            0,
            1,
            BORDER,
            surface,
        );
        let selected_index = settings::icon_selected_index(&modal);
        for row in 0..total.min(settings::ICON_POPUP_ROWS) {
            let index = modal.icon_list_offset + row;
            let label = if index == 0 {
                "Native".to_string()
            } else {
                modal.icon_packs[index - 1]
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            };
            let option = settings::icon_popup_option_rect(popup, row);
            if index == selected_index {
                p.rounded(option.x, option.y, option.w as i32, option.h as i32, 0, SELECT);
            }
            p.text_fit(
                &fonts.body,
                option.x + 12,
                option.y + 19,
                &label,
                option.w as i32 - 24,
                TEXT,
            );
        }
    }
}

fn draw_grid_icon(
    p: &mut Painter<'_, '_>,
    cx: i32,
    top: i32,
    size: i32,
    name: &str,
    is_dir: bool,
    is_symlink: bool,
    broken: bool,
) {
    let x = cx - size / 2;
    if !is_dir {
        if let Some(kind) = crate::file_icons::kind_for_name(name) {
            crate::file_icons::draw(p, x, top, size, kind, is_symlink, broken);
            return;
        }
    }
    if is_dir {
        if !crate::external_icons::draw_folder(p, x, top, size) {
            p.rounded(
                x + size / 16,
                top + size / 10,
                size * 17 / 32,
                size * 10 / 32,
                0,
                FOLDER_TAB,
            );
            p.rounded(x, top + size / 4, size, size * 22 / 32, 0, FOLDER);
            p.rounded(
                x + size / 8,
                top + size * 9 / 32,
                size * 24 / 32,
                (size / 32).max(2),
                0,
                FOLDER_TAB,
            );
        }
    } else {
        p.rounded(
            x + size * 5 / 32,
            top + size / 32,
            size * 22 / 32,
            size * 29 / 32,
            0,
            PAPER_EDGE,
        );
        p.rounded(
            x + size * 7 / 32,
            top + size * 3 / 32,
            size * 18 / 32,
            size * 25 / 32,
            0,
            PAPER,
        );
        let line = (size / 32).max(1);
        p.fill(
            x + size * 10 / 32,
            top + size * 9 / 32,
            size * 12 / 32,
            line,
            PAPER_EDGE,
        );
        p.fill(
            x + size * 10 / 32,
            top + size * 14 / 32,
            size * 12 / 32,
            line,
            PAPER_EDGE,
        );
        p.fill(
            x + size * 10 / 32,
            top + size * 19 / 32,
            size * 8 / 32,
            line,
            PAPER_EDGE,
        );
    }
    if is_symlink {
        let badge = (size * 12 / 32).max(10);
        let bx = x + size - badge * 3 / 4;
        let by = top + size - badge * 3 / 4;
        p.circle(
            bx,
            by,
            badge,
            if broken {
                Color::rgb(210, 86, 86)
            } else {
                ACCENT
            },
        );
        let dot = (badge / 3).max(3);
        p.rounded(
            bx + (badge - dot) / 2,
            by + (badge - dot) / 2,
            dot,
            dot,
            0,
            PAPER,
        );
    }
}

fn draw_grid(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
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

fn draw_inline_textbox(
    p: &mut Painter<'_, '_>,
    font: &Strike<'_>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    text: &str,
    cursor: usize,
    anchor: Option<usize>,
    center_text: bool,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let field_bg = p.palette.surface;
    p.rounded_border(x, y, w, h, 0, 1, ACCENT, field_bg);
    let max_w = (w - 10).max(0);
    let caret_w = 1;
    let (first, last) =
        view::inline_text_window(text, cursor, max_w, |s| p.text_width(font, s), caret_w);
    let start = view::char_byte_index(text, first);
    let end = view::char_byte_index(text, last);
    let visible = &text[start..end];
    let visible_w = p.text_width(font, visible);
    let draw_x = if center_text {
        x + ((w - (visible_w + caret_w)) / 2).max(5)
    } else {
        x + 5
    };
    let baseline = y + h - 7;
    if let Some(anchor) = anchor {
        let (sel_start, sel_end) = if anchor <= cursor {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        let from = sel_start.max(first).min(last);
        let to = sel_end.max(first).min(last);
        if to > from {
            let from_byte = view::char_byte_index(text, from);
            let to_byte = view::char_byte_index(text, to);
            let x0 = draw_x + p.text_width(font, &text[start..from_byte]);
            let x1 = draw_x + p.text_width(font, &text[start..to_byte]);
            p.fill(x0, y + 4, (x1 - x0).max(1), h - 8, SELECT);
        }
    }
    p.text(font, draw_x, baseline, visible, TEXT);
    let cursor = cursor.clamp(first, last);
    let cursor_byte = view::char_byte_index(text, cursor);
    let caret_x = draw_x + p.text_width(font, &text[start..cursor_byte]);
    p.fill(caret_x, y + 4, caret_w, h - 8, TEXT);
}

fn draw_home_folder_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32, kind: PlaceKind) {
    if crate::external_icons::draw_place(p, x, y, size, kind) {
        return;
    }
    if !crate::folder_icons::draw(p, x, y, size, kind) {
        draw_grid_icon(p, x + size / 2, y, size, "", true, false, false);
    }
}

fn draw_drive_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, size: i32) {
    if crate::external_icons::draw_place(p, x, y, size, PlaceKind::Partition) {
        return;
    }
    let px = |v: i32| x + (v * size + 24) / 48;
    let py = |v: i32| y + (v * size + 24) / 48;
    let sz = |v: i32| ((v * size + 24) / 48).max(1);
    p.rounded(px(2), py(8), sz(44), sz(30), 0, Color::rgb(112, 126, 145));
    p.rounded(px(3), py(6), sz(42), sz(27), 0, Color::rgb(166, 178, 193));
    p.rounded(px(6), py(8), sz(36), sz(11), 0, Color::rgb(220, 227, 235));
    p.rounded(px(3), py(23), sz(42), sz(12), 0, Color::rgb(145, 158, 174));
    p.fill(px(8), py(28), sz(20), sz(2), Color::rgb(90, 103, 120));
    p.circle(px(38), py(27), sz(4), Color::rgb(196, 206, 218));
    p.circle(px(39), py(27), sz(2), Color::rgb(67, 164, 125));
}

fn draw_this_pc(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    let viewport = l.list;
    if viewport.w == 0
        || viewport.h == 0
        || !p.intersects(viewport.x, viewport.y, viewport.w as i32, viewport.h as i32)
    {
        return;
    }
    let total = state.entries.len();
    let visible_folders = l.this_pc_folders.min(total);
    let total_folders = state.home_children.len();
    let total_drives = state.drives.len();
    let scale = view::this_pc_scale(state.grid_zoom);
    let cols = view::this_pc_columns(viewport, state.grid_zoom);
    let folder_height = view::this_pc_folder_height(state.grid_zoom);
    let folder_rows = if visible_folders == 0 {
        0
    } else {
        (visible_folders + cols - 1) / cols
    };
    let folders_title = viewport.y - state.scroll + 22;
    if folders_title >= viewport.y && folders_title < viewport.y + viewport.h as i32 + 20 {
        if total_folders > 0 {
            draw_svg_icon(
                p,
                if state.this_pc_folders_expanded {
                    ICON_CHEVRON_DOWN
                } else {
                    ICON_CHEVRON_RIGHT
                },
                viewport.x as f32 + 17.0,
                folders_title as f32 - 5.0,
                14.0,
                2.0,
                MUTED,
            );
        }
        let mut title = StackString::new();
        let _ = write!(&mut title, "Folders ({total_folders})");
        p.text(
            &fonts.body,
            viewport.x + 34,
            folders_title,
            title.as_str(),
            TEXT,
        );
    }
    let drives_header = viewport.y - state.scroll
        + view::THIS_PC_SECTION_H
        + folder_rows as i32 * folder_height
        + 22;
    if drives_header >= viewport.y && drives_header < viewport.y + viewport.h as i32 + 20 {
        if total_drives > 0 {
            draw_svg_icon(
                p,
                if state.this_pc_drives_expanded {
                    ICON_CHEVRON_DOWN
                } else {
                    ICON_CHEVRON_RIGHT
                },
                viewport.x as f32 + 17.0,
                drives_header as f32 - 5.0,
                14.0,
                2.0,
                MUTED,
            );
        }
        let mut title = StackString::new();
        let _ = write!(&mut title, "Devices and drives ({total_drives})");
        p.text(
            &fonts.body,
            viewport.x + 34,
            drives_header,
            title.as_str(),
            TEXT,
        );
    }
    for index in 0..total {
        let cell = view::item_rect(l, ViewMode::ThisPc, index, state.scroll, state.grid_zoom);
        if cell.y + cell.h as i32 <= viewport.y
            || cell.y >= viewport.y + viewport.h as i32
            || !p.intersects(cell.x, cell.y, cell.w as i32, cell.h as i32)
        {
            continue;
        }
        let selected = state.selected.contains(&index);
        let cursor = state.cursor == Some(index);
        if selected || cursor {
            p.rounded(
                cell.x + 4,
                cell.y + 4,
                (cell.w as i32 - 8).max(0),
                (cell.h as i32 - 8).max(0),
                0,
                if selected {
                    SELECT
                } else {
                    Color::rgb(244, 247, 252)
                },
            );
        }
        let margin = ((14.0 * scale).round() as i32).max(6);
        let Some(entry) = state.entries.get(index) else {
            continue;
        };
        if index < visible_folders {
            let Some(label) = state.view_display(index) else {
                continue;
            };
            let kind = state
                .home_children
                .iter()
                .find(|place| place.path.as_os_str() == entry.name.as_os_str())
                .map(|place| place.kind)
                .unwrap_or(PlaceKind::Home);
            let icon_size = ((view::THIS_PC_BASE_ICON as f32) * scale).round().max(20.0) as i32;
            let icon_x = cell.x + margin;
            let icon_y = cell.y + ((cell.h as i32 - icon_size) / 2).max(0);
            draw_home_folder_icon(p, icon_x, icon_y, icon_size, kind);
            let text_x = icon_x + icon_size + 10;
            let text_w = (cell.x + cell.w as i32 - margin - text_x).max(20);
            p.text_fit(
                &fonts.body,
                text_x,
                cell.y + cell.h as i32 / 2 + 5,
                label,
                text_w,
                TEXT,
            );
            continue;
        }
        let Some(drive) = state
            .drives
            .iter()
            .find(|drive| drive.path.as_os_str() == entry.name.as_os_str())
        else {
            continue;
        };
        let drive_icon = ((view::THIS_PC_BASE_DRIVE_ICON as f32) * scale)
            .round()
            .max(24.0) as i32;
        let icon_x = cell.x + margin;
        let icon_center_h = (44.0 * scale).round() as i32;
        let icon_y = cell.y + ((cell.h as i32 - icon_center_h) / 2).max(0);
        draw_drive_icon(p, icon_x, icon_y, drive_icon);
        let text_x = icon_x + drive_icon + 10;
        let text_w = (cell.x + cell.w as i32 - margin - text_x).max(20);
        let title_y = cell.y + (28.0 * scale).round() as i32;
        let bar_y = cell.y + (42.0 * scale).round() as i32;
        let bar_h = ((7.0 * scale).round() as i32).max(4);
        p.text_fit(&fonts.body, text_x, title_y, &drive.label, text_w, TEXT);
        let bar_w = text_w;
        p.rounded(text_x, bar_y, bar_w, bar_h, 0, p.palette.border);
        if drive.available && drive.total > 0 {
            let ratio = drive.used_fraction().clamp(0.0, 1.0);
            let fill_w = (bar_w as f32 * ratio).round() as i32;
            if fill_w > 0 {
                let fill = if ratio >= 0.9 {
                    p.palette.error
                } else {
                    p.palette.accent
                };
                p.rounded(text_x, bar_y, fill_w.max(bar_h).min(bar_w), bar_h, 0, fill);
            }
        }
        let mut detail = StackString::new();
        if drive.available {
            let _ = write!(
                &mut detail,
                "{} free of {}",
                format::size(drive.free).as_str(),
                format::size(drive.total).as_str()
            );
        } else {
            let _ = write!(&mut detail, "Space unavailable");
        }
        p.text_fit(
            &fonts.small,
            text_x,
            cell.y + (66.0 * scale).round() as i32,
            detail.as_str(),
            text_w,
            MUTED,
        );
    }
    crate::marquee::paint_marquee(state, p);
}

fn draw_list_header(state: &Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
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
    let size_right = l.size_x() + SIZE_W - 12;
    if l.columns.size {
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
    if l.columns.kind {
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
        l.columns.size.then(|| l.size_x() - 1),
        l.columns.kind.then(|| l.type_x() - 1),
        l.columns.modified.then(|| l.modified_x() - 1),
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

fn draw_list(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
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
            if l.columns.kind {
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
            if l.columns.size {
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
            if l.columns.kind {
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
            if l.columns.modified {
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
fn draw_status(state: &mut Files, p: &mut Painter<'_, '_>, l: &Layout, fonts: &Fonts) {
    if l.status.h == 0
        || !p.intersects(l.status.x, l.status.y, l.status.w as i32, l.status.h as i32)
    {
        return;
    }
    let baseline = l.status.y + (l.status.h as i32 - 9).max(17);
    if let Some(command) = state.vim.command.as_deref() {
        let mut text = StackString::new();
        let _ = write!(&mut text, ":{command}");
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            text.as_str(),
            l.width - 20,
            TEXT,
        );
        return;
    }
    if state.vim.enabled && state.picker.is_none() && state.task_progress.is_none() {
        let label = match state.vim.mode {
            crate::vim::Mode::Normal => "NORMAL",
            crate::vim::Mode::Visual => "VISUAL",
            crate::vim::Mode::VisualLine => "VISUAL LINE",
            crate::vim::Mode::Command => "COMMAND",
        };
        let mut status = StackString::new();
        let _ = write!(&mut status, "{label}");
        if let Some(count) = state.vim.pending_count() {
            let _ = write!(&mut status, " {count}");
        }
        let _ = write!(&mut status, " {}", state.vim.pending_label());
        let width = p.text_width(&fonts.status, status.as_str());
        p.text(
            &fonts.status,
            l.width - width - 10,
            baseline,
            status.as_str(),
            TEXT,
        );
    }
    if let Some(progress) = state.task_progress {
        let bar_w = 200.min((l.width - 24).max(40));
        let bar_x = l.width - 10 - bar_w;
        let bar_y = l.status.y + (l.status.h as i32 - 10).max(0) / 2;
        let label_w = (bar_x - l.status.x - 18).max(0);
        let mut label = StackString::new();
        let _ = write!(
            &mut label,
            "Deleting permanently... {}/{}",
            progress.current,
            progress.total
        );
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            label.as_str(),
            label_w,
            TEXT,
        );
        p.rounded(bar_x, bar_y, bar_w, 10, 0, FIELD);
        let fraction = if progress.total == 0 {
            0.0
        } else {
            (progress.current.min(progress.total) as f32) / (progress.total as f32)
        };
        let fill_w = ((bar_w as f32 * fraction).round() as i32).clamp(0, bar_w);
        if fill_w > 0 {
            p.rounded(bar_x, bar_y, fill_w, 10, 0, ACCENT);
        }
        return;
    }
    if let Some(picker) = &state.picker {
        let cancel = l.picker_cancel_rect();
        let accept = l.picker_accept_rect();
        let row_baseline = l.status.y + l.status.h as i32 / 2 + 5;
        if picker.save {
            let field = l.picker_name_rect();
            let subtle = subtle_border(p);
            let border = if state.error.is_some() {
                Color::rgb(170, 52, 52)
            } else if picker.name_focused {
                ACCENT
            } else {
                subtle
            };
            p.rounded_border(
                field.x,
                field.y,
                field.w as i32,
                field.h as i32,
                0,
                1,
                border,
                FIELD,
            );
            let text_x = field.x + 10;
            let text_w = (field.w as i32 - 20).max(0);
            if let Some(error) = &state.error {
                p.text_fit(
                    &fonts.body,
                    text_x,
                    field.y + 21,
                    error,
                    text_w,
                    Color::rgb(170, 52, 52),
                );
            } else {
                let edit = &picker.name_edit;
                let all_selected = edit.anchor == Some(0)
                    && edit.cursor == edit.text.chars().count()
                    && !edit.text.is_empty();
                if picker.name_focused && all_selected {
                    let width = p.text_width(&fonts.body, &edit.text).min(text_w);
                    p.rounded(
                        text_x - 2,
                        field.y + 6,
                        width + 4,
                        field.h as i32 - 12,
                        0,
                        SELECT,
                    );
                }
                p.text_fit(&fonts.body, text_x, field.y + 21, &edit.text, text_w, TEXT);
                if picker.name_focused && !all_selected {
                    let byte_end = crate::view::char_byte_index(&edit.text, edit.cursor);
                    let (prefix, _) = p.fit(&fonts.body, &edit.text[..byte_end], text_w);
                    let cursor_x = text_x + p.text_width(&fonts.body, prefix);
                    p.fill(cursor_x, field.y + 8, 1, field.h as i32 - 16, ACCENT);
                }
            }
        } else {
            let selected = state.selected.len();
            let mut text = StackString::new();
            if let Some(error) = &state.error {
                let _ = write!(&mut text, "{error}");
            } else if selected == 0 {
                if picker.directory {
                    let _ = write!(&mut text, "Choose a folder");
                } else if picker.multiple {
                    let _ = write!(&mut text, "Select one or more files");
                } else {
                    let _ = write!(&mut text, "Select a file");
                }
            } else if selected == 1 {
                if let Some(index) = state.selected.iter().next().copied() {
                    let _ = write!(
                        &mut text,
                        "Selected: {}",
                        state.view_display(index).unwrap_or("")
                    );
                }
            } else {
                let _ = write!(&mut text, "{selected} files selected");
            }
            let text_right = cancel.x - 12;
            p.text_fit(
                &fonts.body,
                l.status.x + 14,
                row_baseline,
                text.as_str(),
                (text_right - (l.status.x + 14)).max(0),
                if state.error.is_some() {
                    Color::rgb(170, 52, 52)
                } else {
                    TEXT
                },
            );
        }
        p.rounded_border(
            cancel.x,
            cancel.y,
            cancel.w as i32,
            cancel.h as i32,
            0,
            1,
            BORDER,
            FIELD,
        );
        let cancel_w = p.text_width(&fonts.body, "Cancel");
        p.text(
            &fonts.body,
            cancel.x + (cancel.w as i32 - cancel_w) / 2,
            cancel.y + 21,
            "Cancel",
            TEXT,
        );
        p.rounded(
            accept.x,
            accept.y,
            accept.w as i32,
            accept.h as i32,
            0,
            ACCENT,
        );
        let (label, _) = p.fit(&fonts.body, &picker.accept_label, accept.w as i32 - 16);
        let label_w = p.text_width(&fonts.body, label);
        p.text_on_accent(
            &fonts.body,
            accept.x + (accept.w as i32 - label_w) / 2,
            accept.y + 21,
            label,
        );
        return;
    }
    if let Some(hint) = state.drag_hint() {
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            &hint,
            l.width - 20,
            TEXT,
        );
        return;
    }
    if state.search.open && !state.search.universal {
        if let Some(error) = &state.search.error {
            p.text_fit(
                &fonts.status,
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
                &fonts.status,
                l.status.x + 10,
                baseline,
                text.as_str(),
                MUTED,
            );
            return;
        }
        if state.search.searching {
            p.text(
                &fonts.status,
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
            &fonts.status,
            l.status.x + 10,
            baseline,
            text.as_str(),
            MUTED,
        );
        return;
    }
    let mut text = StackString::new();
    if let Some(error) = &state.error {
        let _ = write!(&mut text, "{error}");
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            text.as_str(),
            l.width - 20,
            Color::rgb(170, 52, 52),
        );
        return;
    }
    if state.loading {
        p.text(
            &fonts.status,
            l.status.x + 10,
            baseline,
            "Loading...",
            MUTED,
        );
        return;
    }
    if let Some(notice) = &state.notice {
        p.text_fit(
            &fonts.status,
            l.status.x + 10,
            baseline,
            notice,
            l.width - 20,
            TEXT,
        );
        return;
    }
    let selected = state.selected.len();
    if state.this_pc_view() {
        let folders = state.home_children.len();
        let drives = state.drives.len();
        let _ = write!(
            &mut text,
            "{folders} {}, {drives} {}",
            if folders == 1 { "folder" } else { "folders" },
            if drives == 1 { "drive" } else { "drives" }
        );
        if selected > 0 {
            let _ = write!(&mut text, "  |  {selected} selected");
        }
        p.text(
            &fonts.status,
            l.status.x + 10,
            baseline,
            text.as_str(),
            MUTED,
        );
        return;
    }
    let count = state.entries.len();
    let item_word = if count == 1 { "item" } else { "items" };
    if selected == 0 {
        let _ = write!(&mut text, "{count} {item_word}");
    } else {
        let _ = write!(&mut text, "{count} {item_word}  |  {selected} selected");
    }
    p.text(
        &fonts.status,
        l.status.x + 10,
        baseline,
        text.as_str(),
        MUTED,
    );
}


fn paint_wrapped_text(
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
