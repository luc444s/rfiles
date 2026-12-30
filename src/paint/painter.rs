use super::*;
pub(crate) struct Painter<'a, 'b> {
    pub(crate) canvas: &'a mut Canvas<'b>,
    pub(crate) region: Rect,
    pub(crate) scale: u32,
    pub(crate) palette: Palette,
}
impl Painter<'_, '_> {
    pub(crate) fn sx(&self, x: i32) -> i32 {
        x.saturating_sub(self.region.x)
            .saturating_mul(self.scale as i32)
    }
    pub(crate) fn sy(&self, y: i32) -> i32 {
        y.saturating_sub(self.region.y)
            .saturating_mul(self.scale as i32)
    }
    pub(crate) fn text_color(&self) -> Color {
        self.palette.text
    }
    pub(crate) fn intersects(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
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
    pub(crate) fn icon_fill_rows(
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
}
