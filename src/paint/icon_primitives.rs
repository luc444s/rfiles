use super::*;
pub(crate) fn draw_icon_flags(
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

pub(crate) fn draw_icon(p: &mut Painter<'_, '_>, x: i32, y: i32, entry: &Entry) {
    if !entry.is_dir {
        if let Some(kind) = crate::file_icons::kind_for_name(entry.display()) {
            crate::file_icons::draw(p, x, y, 16, kind, entry.is_symlink, entry.broken);
            return;
        }
    }
    draw_icon_flags(p, x, y, entry.is_dir, entry.is_symlink, entry.broken);
}

pub(crate) const ICON_ARROW_LEFT: &str = include_str!("../../assets/icons/arrow-left.svg");
pub(crate) const ICON_ARROW_RIGHT: &str = include_str!("../../assets/icons/arrow-right.svg");
pub(crate) const ICON_ARROW_UP: &str = include_str!("../../assets/icons/arrow-up.svg");
pub(crate) const ICON_ROTATE_CW: &str = include_str!("../../assets/icons/rotate-cw.svg");
pub(crate) const ICON_CHEVRON_RIGHT: &str = include_str!("../../assets/icons/chevron-right.svg");
pub(crate) const ICON_X: &str = include_str!("../../assets/icons/x.svg");
pub(crate) const ICON_CHEVRON_UP: &str = include_str!("../../assets/icons/chevron-up.svg");
pub(crate) const ICON_CHEVRON_DOWN: &str = include_str!("../../assets/icons/chevron-down.svg");
pub(crate) const ICON_LIST: &str = include_str!("../../assets/icons/list.svg");
pub(crate) const ICON_LAYOUT_GRID: &str = include_str!("../../assets/icons/layout-grid.svg");
pub(crate) const ICON_TYPE: &str = include_str!("../../assets/icons/type.svg");
pub(crate) const ICON_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.3 15.3 L20.5 20.5"/></svg>"#;

pub(crate) fn paint_sdf<F: Fn(f32, f32) -> f32>(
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

pub(crate) fn draw_svg_icon(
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

pub(crate) fn draw_nav_icon(p: &mut Painter<'_, '_>, cx: i32, cy: i32, kind: usize, color: Color) {
    let svg = match kind {
        0 => ICON_ARROW_LEFT,
        1 => ICON_ARROW_RIGHT,
        2 => ICON_ARROW_UP,
        _ => ICON_ROTATE_CW,
    };
    draw_svg_icon(p, svg, cx as f32, cy as f32, 19.0, 2.0, color);
}

pub(crate) fn draw_path_separator(p: &mut Painter<'_, '_>, x: i32, cy: i32, color: Color) {
    draw_svg_icon(p, ICON_CHEVRON_RIGHT, x as f32, cy as f32, 16.0, 2.0, color);
}
