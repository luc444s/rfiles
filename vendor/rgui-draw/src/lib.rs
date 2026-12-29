use rgui_core::{Color, Rect};
pub mod font;
pub mod icon;
mod retained;

pub use retained::{paint_decoration, RetainedText};

/// Pixel formats supported by borrowed image views.
///
/// `Rgba8888` stores straight (non-premultiplied) R, G, B, A bytes in that
/// order. `Rgb565` stores little-endian 5:6:5 words with an implicit opaque
/// alpha channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    Rgb565,
    Rgba8888,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb565 => 2,
            Self::Rgba8888 => 4,
        }
    }
}

/// Resampling filter used when an image is drawn at a different size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScaleFilter {
    #[default]
    Nearest,
    Bilinear,
}

/// A tightly packed, borrowed image. Drawing never allocates an intermediate
/// RGBA framebuffer; pixels are converted and blended directly into the target.
#[derive(Clone, Copy)]
pub struct ImageView<'a> {
    data: &'a [u8],
    width: u32,
    height: u32,
    format: PixelFormat,
}

impl<'a> ImageView<'a> {
    pub fn new(data: &'a [u8], width: u32, height: u32, format: PixelFormat) -> Option<Self> {
        let bytes = usize::try_from(width)
            .ok()?
            .checked_mul(height as usize)?
            .checked_mul(format.bytes_per_pixel())?;
        (width > 0 && height > 0 && data.len() >= bytes).then_some(Self {
            data,
            width,
            height,
            format,
        })
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    pub const fn format(self) -> PixelFormat {
        self.format
    }

    /// Returns straight RGBA for one pixel (bounds checked by caller).
    fn rgba(self, x: u32, y: u32) -> [u8; 4] {
        let index = (y as usize * self.width as usize + x as usize) * self.format.bytes_per_pixel();
        match self.format {
            PixelFormat::Rgba8888 => {
                let p = &self.data[index..index + 4];
                [p[0], p[1], p[2], p[3]]
            }
            PixelFormat::Rgb565 => {
                let v = u16::from_le_bytes([self.data[index], self.data[index + 1]]);
                let r = ((v >> 11) & 0x1f) as u8;
                let g = ((v >> 5) & 0x3f) as u8;
                let b = (v & 0x1f) as u8;
                [
                    (r << 3) | (r >> 2),
                    (g << 2) | (g >> 4),
                    (b << 3) | (b >> 2),
                    255,
                ]
            }
        }
    }

    /// Premultiplied RGBA sample. Bilinear filtering interpolates premultiplied
    /// channels so transparent edges do not pick up dark fringes.
    fn sample(self, fx: f32, fy: f32, filter: ScaleFilter) -> [u8; 4] {
        match filter {
            ScaleFilter::Nearest => {
                let x = fx.floor().clamp(0.0, self.width as f32 - 1.0) as u32;
                let y = fy.floor().clamp(0.0, self.height as f32 - 1.0) as u32;
                premultiply(self.rgba(x, y))
            }
            ScaleFilter::Bilinear => {
                let x0f = fx.floor();
                let y0f = fy.floor();
                let tx = (fx - x0f).clamp(0.0, 1.0);
                let ty = (fy - y0f).clamp(0.0, 1.0);
                let x0 = x0f.clamp(0.0, self.width as f32 - 1.0) as u32;
                let y0 = y0f.clamp(0.0, self.height as f32 - 1.0) as u32;
                let x1 = (x0 + 1).min(self.width - 1);
                let y1 = (y0 + 1).min(self.height - 1);
                let p00 = premultiply(self.rgba(x0, y0));
                let p10 = premultiply(self.rgba(x1, y0));
                let p01 = premultiply(self.rgba(x0, y1));
                let p11 = premultiply(self.rgba(x1, y1));
                let w00 = ((1.0 - tx) * (1.0 - ty) * 255.0).round() as u32;
                let w10 = (tx * (1.0 - ty) * 255.0).round() as u32;
                let w01 = ((1.0 - tx) * ty * 255.0).round() as u32;
                let w11 = (tx * ty * 255.0).round() as u32;
                let mut out = [0u8; 4];
                for c in 0..4 {
                    let value = u32::from(p00[c]) * w00
                        + u32::from(p10[c]) * w10
                        + u32::from(p01[c]) * w01
                        + u32::from(p11[c]) * w11;
                    out[c] = ((value + 127) / 255).min(255) as u8;
                }
                out
            }
        }
    }
}

fn premultiply(rgba: [u8; 4]) -> [u8; 4] {
    let a = u32::from(rgba[3]);
    if a == 255 {
        return rgba;
    }
    [
        ((u32::from(rgba[0]) * a + 127) / 255) as u8,
        ((u32::from(rgba[1]) * a + 127) / 255) as u8,
        ((u32::from(rgba[2]) * a + 127) / 255) as u8,
        rgba[3],
    ]
}

pub struct Canvas<'a> {
    data: &'a mut [u8],
    width: u32,
    height: u32,
    stride: usize,
    offset: usize,
    clip: Rect,
}
impl<'a> Canvas<'a> {
    /// wl_shm ARGB8888 in native-endian byte order (BGRA on little-endian Linux).
    pub fn new(data: &'a mut [u8], width: u32, height: u32) -> Option<Self> {
        let stride = usize::try_from(width).ok()?.checked_mul(4)?;
        let bytes = stride.checked_mul(height as usize)?;
        if data.len() < bytes {
            return None;
        }
        Some(Self {
            data,
            width,
            height,
            stride,
            offset: 0,
            clip: Rect::new(0, 0, width, height),
        })
    }

    /// Borrow a rectangular sub-view of a larger ARGB8888 framebuffer.
    /// Coordinates and clipping are relative to `rect`, while rows use the
    /// full parent stride. This lets backends paint localized panels or
    /// overlays in place without allocating an intermediate plane buffer.
    pub fn new_subcanvas(
        data: &'a mut [u8],
        full_width: u32,
        full_height: u32,
        rect: Rect,
    ) -> Option<Self> {
        if rect.x < 0 || rect.y < 0 || rect.w == 0 || rect.h == 0 {
            return None;
        }
        let right = (rect.x as u64).checked_add(u64::from(rect.w))?;
        let bottom = (rect.y as u64).checked_add(u64::from(rect.h))?;
        if right > u64::from(full_width) || bottom > u64::from(full_height) {
            return None;
        }
        let stride = usize::try_from(full_width).ok()?.checked_mul(4)?;
        let bytes = stride.checked_mul(full_height as usize)?;
        if data.len() < bytes {
            return None;
        }
        let offset = (rect.y as usize)
            .checked_mul(stride)?
            .checked_add((rect.x as usize).checked_mul(4)?)?;
        Some(Self {
            data,
            width: rect.w,
            height: rect.h,
            stride,
            offset,
            clip: Rect::new(0, 0, rect.w, rect.h),
        })
    }

    #[inline]
    fn pixel_index(&self, x: usize, y: usize) -> usize {
        self.offset + y * self.stride + x * 4
    }
    pub fn clip(&mut self, rect: Rect) {
        self.clip = rect.intersect(Rect::new(0, 0, self.width, self.height));
    }
    pub fn fill(&mut self, rect: Rect, color: Color) {
        let rect = rect.intersect(self.clip);
        for y in rect.y as usize..rect.y as usize + rect.h as usize {
            for x in rect.x as usize..rect.x as usize + rect.w as usize {
                let idx = self.pixel_index(x, y);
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
    /// Draw a borrowed image into `dst` (stretched to `dst`), clipped to the
    /// current clip rectangle. Scaling is CPU-only nearest-neighbor or
    /// bilinear; RGB565 is converted directly into the ARGB8888 framebuffer
    /// without allocating a full RGBA image buffer.
    pub fn draw_image(&mut self, image: ImageView<'_>, dst: Rect, filter: ScaleFilter) {
        if dst.w == 0 || dst.h == 0 || image.width == 0 || image.height == 0 {
            return;
        }
        let bounds = dst.intersect(self.clip);
        if bounds.w == 0 || bounds.h == 0 {
            return;
        }
        let sx_scale = image.width as f32 / dst.w as f32;
        let sy_scale = image.height as f32 / dst.h as f32;
        for y in bounds.y as usize..bounds.y as usize + bounds.h as usize {
            let ly = (y as i64 - dst.y as i64) as f32 + 0.5;
            let fy = ly * sy_scale - if filter == ScaleFilter::Bilinear { 0.5 } else { 0.0 };
            for x in bounds.x as usize..bounds.x as usize + bounds.w as usize {
                let lx = (x as i64 - dst.x as i64) as f32 + 0.5;
                let fx = lx * sx_scale - if filter == ScaleFilter::Bilinear { 0.5 } else { 0.0 };
                let sample = image.sample(fx, fy, filter);
                let index = self.pixel_index(x, y);
                let p = &mut self.data[index..index + 4];
                let a = u32::from(sample[3]);
                if a == 0 {
                    continue;
                }
                let inverse = 255 - a;
                // sample is premultiplied (R, G, B, A); framebuffer is BGRA.
                let channels = [sample[2], sample[1], sample[0]];
                for (dst_channel, src_channel) in p[..3].iter_mut().zip(channels) {
                    *dst_channel =
                        (u32::from(src_channel) + (u32::from(*dst_channel) * inverse + 127) / 255)
                            .min(255) as u8;
                }
                p[3] = 255;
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
                let index = self.pixel_index(x as usize, y as usize);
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
    #[test]
    fn rgb565_draws_directly_and_respects_clipping() {
        // Two pixels: pure red (0xf800) and pure green (0x07e0), little-endian.
        let data = [0x00, 0xf8, 0xe0, 0x07];
        let image = ImageView::new(&data, 2, 1, PixelFormat::Rgb565).unwrap();
        assert_eq!(image.width(), 2);
        assert!(ImageView::new(&data[..3], 2, 1, PixelFormat::Rgb565).is_none());
        let mut pixels = [17u8; 8 * 4 * 4];
        let mut canvas = Canvas::new(&mut pixels, 8, 4).unwrap();
        canvas.fill(Rect::new(0, 0, 8, 4), Color::rgb(1, 2, 3));
        canvas.clip(Rect::new(2, 1, 4, 2));
        canvas.draw_image(
            image,
            Rect::new(0, 0, 8, 4),
            ScaleFilter::Nearest,
        );
        let px = |x: usize, y: usize| {
            let i = (y * 8 + x) * 4;
            [pixels[i + 2], pixels[i + 1], pixels[i], pixels[i + 3]]
        };
        assert_eq!(px(0, 0), [1, 2, 3, 255]);
        assert_eq!(px(2, 1), [255, 0, 0, 255]);
        assert_eq!(px(5, 2), [0, 255, 0, 255]);
        assert_eq!(px(6, 1), [1, 2, 3, 255]);
    }

    #[test]
    fn rgba_alpha_bilineal_and_nearest_compose_correctly() {
        // 2x1 image: transparent red on the left, opaque blue on the right.
        let data = [255, 0, 0, 0, 0, 0, 255, 255];
        let image = ImageView::new(&data, 2, 1, PixelFormat::Rgba8888).unwrap();
        let mut pixels = [0u8; 4 * 4];
        let mut canvas = Canvas::new(&mut pixels, 4, 1).unwrap();
        canvas.fill(Rect::new(0, 0, 4, 1), Color::rgb(10, 20, 30));
        canvas.draw_image(image, Rect::new(0, 0, 4, 1), ScaleFilter::Nearest);
        let px = |x: usize| {
            let i = x * 4;
            [pixels[i + 2], pixels[i + 1], pixels[i], pixels[i + 3]]
        };
        assert_eq!(px(0), [10, 20, 30, 255]);
        assert_eq!(px(1), [10, 20, 30, 255]);
        assert_eq!(px(2), [0, 0, 255, 255]);
        assert_eq!(px(3), [0, 0, 255, 255]);

        let mut blend = [0u8; 2 * 4];
        let mut canvas = Canvas::new(&mut blend, 2, 1).unwrap();
        canvas.fill(Rect::new(0, 0, 2, 1), Color::rgb(30, 60, 90));
        let alpha = [255u8, 255, 255, 128];
        let alpha_image = ImageView::new(&alpha, 1, 1, PixelFormat::Rgba8888).unwrap();
        canvas.draw_image(alpha_image, Rect::new(0, 0, 2, 1), ScaleFilter::Bilinear);
        // Premultiplied white at ~50% alpha over RGB(30, 60, 90), stored BGRA.
        assert!(blend[0] > 165 && blend[0] < 180);
        assert!(blend[1] > 150 && blend[1] < 165);
        assert!(blend[2] > 135 && blend[2] < 150);
        assert_eq!(blend[3], 255);

        let mut smooth = [0u8; 2 * 4];
        let mut canvas = Canvas::new(&mut smooth, 2, 1).unwrap();
        canvas.fill(Rect::new(0, 0, 2, 1), Color::rgb(0, 0, 0));
        let ramp = [0, 0, 0, 255, 255, 255, 255, 255];
        let ramp_image = ImageView::new(&ramp, 2, 1, PixelFormat::Rgba8888).unwrap();
        canvas.draw_image(ramp_image, Rect::new(0, 0, 2, 1), ScaleFilter::Bilinear);
        assert_eq!(&smooth[..4], &[0, 0, 0, 255]);
        assert_eq!(&smooth[4..8], &[255, 255, 255, 255]);
    }

}
