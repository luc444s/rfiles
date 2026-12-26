use rgui_core::{Color, Rect};
pub mod font;

pub struct Canvas<'a> {
    data: &'a mut [u8],
    width: u32,
    height: u32,
    clip: Rect,
}
impl<'a> Canvas<'a> {
    /// wl_shm ARGB8888 in native-endian byte order (BGRA on little-endian Linux).
    pub fn new(data: &'a mut [u8], width: u32, height: u32) -> Option<Self> {
        let bytes = usize::try_from(width)
            .ok()?
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if data.len() < bytes {
            return None;
        }
        Some(Self {
            data,
            width,
            height,
            clip: Rect::new(0, 0, width, height),
        })
    }
    pub fn clip(&mut self, rect: Rect) {
        self.clip = rect.intersect(Rect::new(0, 0, self.width, self.height));
    }
    pub fn fill(&mut self, rect: Rect, color: Color) {
        let rect = rect.intersect(self.clip);
        for y in rect.y as usize..rect.y as usize + rect.h as usize {
            for x in rect.x as usize..rect.x as usize + rect.w as usize {
                let idx = (y * self.width as usize + x) * 4;
                let p = &mut self.data[idx..idx + 4];
                if color.a == 255 {
                    p.copy_from_slice(
                        &u32::from_ne_bytes([color.b, color.g, color.r, 255]).to_ne_bytes(),
                    );
                } else if color.a != 0 {
                    let a = u32::from(color.a);
                    for (dst, src) in p[..3].iter_mut().zip([color.b, color.g, color.r]) {
                        *dst =
                            ((u32::from(src) * a + u32::from(*dst) * (255 - a) + 127) / 255) as u8;
                    }
                    p[3] = 255;
                }
            }
        }
    }
    pub fn border(&mut self, rect: Rect, thickness: u32, color: Color) {
        let t = thickness.min(rect.w / 2).min(rect.h / 2);
        self.fill(Rect::new(rect.x, rect.y, rect.w, t), color);
        self.fill(
            Rect::new(
                rect.x,
                rect.y.saturating_add((rect.h - t) as i32),
                rect.w,
                t,
            ),
            color,
        );
        self.fill(Rect::new(rect.x, rect.y, t, rect.h), color);
        self.fill(
            Rect::new(
                rect.x.saturating_add((rect.w - t) as i32),
                rect.y,
                t,
                rect.h,
            ),
            color,
        );
    }
    pub fn horizontal(&mut self, x: i32, y: i32, length: u32, color: Color) {
        self.fill(Rect::new(x, y, length, 1), color);
    }
    pub fn vertical(&mut self, x: i32, y: i32, length: u32, color: Color) {
        self.fill(Rect::new(x, y, 1, length), color);
    }
    /// Antialiased rounded rectangle. Four-by-four coverage samples per edge
    /// pixel; fully covered interiors use the ordinary fast fill path.
    pub fn rounded_rect(&mut self, rect: Rect, radius: u32, color: Color) {
        if rect.w == 0 || rect.h == 0 || color.a == 0 {
            return;
        }
        let radius = radius.min(rect.w / 2).min(rect.h / 2);
        if radius == 0 {
            self.fill(rect, color);
            return;
        }
        let bounds = rect.intersect(self.clip);
        if bounds.w == 0 || bounds.h == 0 {
            return;
        }
        let left = i64::from(rect.x);
        let top = i64::from(rect.y);
        let right = left + i64::from(rect.w);
        let bottom = top + i64::from(rect.h);
        let r = i64::from(radius);
        for y in i64::from(bounds.y)..i64::from(bounds.y) + i64::from(bounds.h) {
            let (cy, corner_y) = if y < top + r {
                (top + r, true)
            } else if y >= bottom - r {
                (bottom - r, true)
            } else {
                (0, false)
            };
            for x in i64::from(bounds.x)..i64::from(bounds.x) + i64::from(bounds.w) {
                let (cx, corner_x) = if x < left + r {
                    (left + r, true)
                } else if x >= right - r {
                    (right - r, true)
                } else {
                    (0, false)
                };
                let coverage = if corner_x && corner_y {
                    let mut hits = 0u32;
                    // Coordinates in quarter-pixels; i128 avoids overflow
                    // even for the largest valid Wayland dimensions.
                    let rr = i128::from(r * 4) * i128::from(r * 4);
                    for sy in [1, 3, 5, 7] {
                        for sx in [1, 3, 5, 7] {
                            let dx = i128::from(x * 8 + sx - cx * 8);
                            let dy = i128::from(y * 8 + sy - cy * 8);
                            if dx * dx + dy * dy <= rr * 4 {
                                hits += 1;
                            }
                        }
                    }
                    (hits * 255 + 8) / 16
                } else {
                    255
                };
                if coverage == 0 {
                    continue;
                }
                let a = (coverage * u32::from(color.a) + 127) / 255;
                let index = (y as usize * self.width as usize + x as usize) * 4;
                let dst = &mut self.data[index..index + 4];
                if a == 255 {
                    dst.copy_from_slice(&[color.b, color.g, color.r, 255]);
                } else {
                    let inverse = 255 - a;
                    for (channel, src) in dst[..3].iter_mut().zip([color.b, color.g, color.r]) {
                        *channel = ((u32::from(src) * a + u32::from(*channel) * inverse + 127)
                            / 255) as u8;
                    }
                    dst[3] = (a + (u32::from(dst[3]) * inverse + 127) / 255) as u8;
                }
            }
        }
    }
    /// Antialiased disk within a square bounding rectangle.
    pub fn circle(&mut self, x: i32, y: i32, diameter: u32, color: Color) {
        self.rounded_rect(Rect::new(x, y, diameter, diameter), diameter / 2, color);
    }
    /// Paint only the corner cutouts of a uniform, opaque rectangle supplied
    /// by a single-pixel surface beneath this canvas. Outside the curve the
    /// backdrop is opaque; inside, the original edge coverage is preserved.
    pub fn rounded_cutouts(&mut self, rect: Rect, radius: u32, color: Color, backdrop: Color) {
        let r = radius.min(rect.w / 2).min(rect.h / 2);
        if r == 0 {
            return;
        }
        let previous = self.clip;
        for x in [rect.x, rect.x.saturating_add((rect.w - r) as i32)] {
            for y in [rect.y, rect.y.saturating_add((rect.h - r) as i32)] {
                let corner = Rect::new(x, y, r, r).intersect(previous);
                if corner.w == 0 || corner.h == 0 {
                    continue;
                }
                self.clip(corner);
                self.fill(corner, backdrop);
                self.rounded_rect(rect, r, color);
            }
        }
        self.clip(previous);
    }
    /// Fixed 5×7 bitmap glyphs. Latin ASCII and common Spanish accents;
    /// unsupported Unicode scalars render as '?'. No allocations or font engine.
    #[inline(never)]
    pub fn text(&mut self, x: i32, y: i32, text: &str, color: Color, scale: u32) {
        if scale == 0 || scale > 4 {
            return;
        }
        for (index, ch) in text.chars().enumerate() {
            let x0 = i64::from(x) + (index as i64) * 6 * i64::from(scale);
            if x0 >= i64::from(self.width) {
                break;
            }
            if x0 < i64::from(i32::MIN) || x0 > i64::from(i32::MAX) {
                continue;
            }
            for (row, bits) in glyph(ch).iter().enumerate() {
                for col in 0..5 {
                    if bits & (1 << (4 - col)) != 0 {
                        self.fill(
                            Rect::new(
                                x0 as i32 + col * scale as i32,
                                y.saturating_add(row as i32 * scale as i32),
                                scale,
                                scale,
                            ),
                            color,
                        );
                    }
                }
            }
        }
    }
}

/// Original, compact 5×7 glyph set (five low bits of each row).
#[inline(never)]
fn ascii_glyph(c: char) -> [u8; 7] {
    const LETTERS: [[u8; 7]; 26] = [
        [14, 17, 17, 31, 17, 17, 17],
        [30, 17, 17, 30, 17, 17, 30],
        [14, 17, 16, 16, 16, 17, 14],
        [30, 17, 17, 17, 17, 17, 30],
        [31, 16, 16, 30, 16, 16, 31],
        [31, 16, 16, 30, 16, 16, 16],
        [14, 17, 16, 23, 17, 17, 14],
        [17, 17, 17, 31, 17, 17, 17],
        [31, 4, 4, 4, 4, 4, 31],
        [7, 2, 2, 2, 18, 18, 12],
        [17, 18, 20, 24, 20, 18, 17],
        [16, 16, 16, 16, 16, 16, 31],
        [17, 27, 21, 21, 17, 17, 17],
        [17, 25, 21, 19, 17, 17, 17],
        [14, 17, 17, 17, 17, 17, 14],
        [30, 17, 17, 30, 16, 16, 16],
        [14, 17, 17, 17, 21, 18, 13],
        [30, 17, 17, 30, 20, 18, 17],
        [15, 16, 16, 14, 1, 1, 30],
        [31, 4, 4, 4, 4, 4, 4],
        [17, 17, 17, 17, 17, 17, 14],
        [17, 17, 17, 17, 17, 10, 4],
        [17, 17, 17, 21, 21, 21, 10],
        [17, 17, 10, 4, 10, 17, 17],
        [17, 17, 10, 4, 4, 4, 4],
        [31, 1, 2, 4, 8, 16, 31],
    ];
    const DIGITS: [[u8; 7]; 10] = [
        [14, 17, 19, 21, 25, 17, 14],
        [4, 12, 4, 4, 4, 4, 14],
        [14, 17, 1, 2, 4, 8, 31],
        [30, 1, 1, 14, 1, 1, 30],
        [2, 6, 10, 18, 31, 2, 2],
        [31, 16, 30, 1, 1, 17, 14],
        [14, 16, 16, 30, 17, 17, 14],
        [31, 1, 2, 4, 8, 8, 8],
        [14, 17, 17, 14, 17, 17, 14],
        [14, 17, 17, 15, 1, 1, 14],
    ];
    const UNKNOWN: [u8; 7] = [14, 17, 1, 2, 4, 0, 4];
    match c.to_ascii_uppercase() {
        'A'..='Z' => LETTERS[c.to_ascii_uppercase() as usize - 'A' as usize],
        '0'..='9' => DIGITS[c as usize - '0' as usize],
        ' ' => [0; 7],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        ':' => [0, 12, 12, 0, 12, 12, 0],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        _ => UNKNOWN,
    }
}

#[inline(never)]
fn glyph(c: char) -> [u8; 7] {
    match c {
        'Á' | 'á' => [4, 14, 17, 17, 31, 17, 17],
        'É' | 'é' => [4, 31, 16, 30, 16, 16, 31],
        'Í' | 'í' => [4, 31, 4, 4, 4, 4, 31],
        'Ó' | 'ó' => [4, 14, 17, 17, 17, 17, 14],
        'Ú' | 'ú' => [4, 17, 17, 17, 17, 17, 14],
        'Ñ' | 'ñ' => [10, 17, 25, 21, 19, 17, 17],
        'Ü' | 'ü' => [10, 17, 17, 17, 17, 17, 14],
        '¡' => [4, 0, 4, 4, 4, 4, 4],
        '¿' => [4, 0, 4, 8, 16, 17, 14],
        _ => ascii_glyph(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repaint_only_dirty_region_matches_complete_frame() {
        let bounds = Rect::new(0, 0, 16, 16);
        let changed = Rect::new(2, 3, 5, 4);
        let overlap = Rect::new(4, 4, 8, 8);
        let mut incremental = [0u8; 16 * 16 * 4];
        let mut reference = [0u8; 16 * 16 * 4];
        {
            let mut canvas = Canvas::new(&mut incremental, 16, 16).unwrap();
            canvas.fill(bounds, Color::rgb(10, 20, 30));
            canvas.fill(overlap, Color::rgba(100, 120, 140, 160));
            canvas.clip(changed);
            canvas.fill(bounds, Color::rgb(10, 20, 30));
            canvas.fill(changed, Color::rgb(80, 90, 100));
            canvas.fill(overlap, Color::rgba(100, 120, 140, 160));
        }
        {
            let mut canvas = Canvas::new(&mut reference, 16, 16).unwrap();
            canvas.fill(bounds, Color::rgb(10, 20, 30));
            canvas.fill(changed, Color::rgb(80, 90, 100));
            canvas.fill(overlap, Color::rgba(100, 120, 140, 160));
        }
        assert_eq!(incremental, reference);
    }
    #[test]
    fn text_renders_without_touching_outside_clip() {
        let mut pixels = [0u8; 20 * 12 * 4];
        let mut canvas = Canvas::new(&mut pixels, 20, 12).unwrap();
        canvas.clip(Rect::new(0, 0, 3, 8));
        canvas.text(0, 0, "Aé", Color::rgb(255, 255, 255), 1);
        assert_eq!(&pixels[4..8], &[255; 4]);
        assert_eq!(&pixels[16..20], &[0; 4]);
        assert_eq!(&pixels[24..28], &[0; 4]);
    }
    #[test]
    fn rounded_shapes_clip_and_blend_premultiplied() {
        let mut pixels = [0u8; 24 * 24 * 4];
        let mut canvas = Canvas::new(&mut pixels, 24, 24).unwrap();
        canvas.clip(Rect::new(3, 3, 18, 18));
        canvas.rounded_rect(Rect::new(1, 1, 22, 22), 9, Color::rgb(50, 180, 230));
        assert_eq!(&pixels[0..4], &[0; 4]);
        assert_eq!(
            &pixels[(12 * 24 + 12) * 4..(12 * 24 + 12) * 4 + 4],
            &[230, 180, 50, 255]
        );
        assert!(pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 0 && p[3] < 255));
        for p in pixels.as_chunks::<4>().0 {
            assert!(p[..3].iter().all(|channel| *channel <= p[3]));
        }
        let mut circle = [0u8; 20 * 20 * 4];
        let mut canvas = Canvas::new(&mut circle, 20, 20).unwrap();
        canvas.circle(2, 2, 16, Color::rgba(200, 60, 30, 128));
        assert_eq!(&circle[..4], &[0; 4]);
        assert_eq!(circle[(10 * 20 + 10) * 4 + 3], 128);
    }
    #[test]
    fn cutouts_match_original_rounded_shape_at_native_scale() {
        for scale in [1, 2] {
            let width = 90 * scale;
            let height = 55 * scale;
            let mut original = vec![0; (width * height * 4) as usize];
            let mut split = original.clone();
            let bounds = Rect::new(
                (8 * scale) as i32,
                (6 * scale) as i32,
                70 * scale,
                42 * scale,
            );
            let backdrop = Color::rgb(246, 248, 252);
            let color = Color::rgb(255, 255, 255);
            let radius = 13 * scale;
            let mut a = Canvas::new(&mut original, width, height).unwrap();
            a.fill(Rect::new(0, 0, width, height), backdrop);
            a.rounded_rect(bounds, radius, color);
            let mut b = Canvas::new(&mut split, width, height).unwrap();
            b.fill(Rect::new(0, 0, width, height), backdrop);
            b.fill(bounds, color);
            b.rounded_cutouts(bounds, radius, color, backdrop);
            assert_eq!(original, split);
        }
    }
}
