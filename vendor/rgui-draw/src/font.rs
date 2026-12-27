//! Borrowed, validated rfont v0 strikes. Coordinates use a top-left origin;
//! text `y` is the first line's baseline.
use crate::Canvas;
use rgui_core::{Color, Rect};

const HEADER: usize = 24;
const STRIKE: usize = 36;
const GLYPH: usize = 24;
const KERN: usize = 12;

fn u16at(b: &[u8], p: usize) -> u16 {
    u16::from_le_bytes([b[p], b[p + 1]])
}
fn i16at(b: &[u8], p: usize) -> i16 {
    u16at(b, p) as i16
}
fn u32at(b: &[u8], p: usize) -> u32 {
    u32::from_le_bytes(b[p..p + 4].try_into().unwrap())
}
fn slice(b: &[u8], p: usize, n: usize) -> Option<&[u8]> {
    b.get(p..p.checked_add(n)?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontError {
    Invalid,
}
impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid rfont data")
    }
}
impl std::error::Error for FontError {}

/// No ownership, allocation or runtime rasterizer. Validate once, then share freely.
#[derive(Clone, Copy)]
pub struct Font<'a> {
    bytes: &'a [u8],
    count: usize,
}

#[derive(Clone, Copy)]
pub struct Strike<'a> {
    bytes: &'a [u8],
    record: usize,
    glyphs: usize,
    kern: usize,
    bitmap: usize,
}

#[derive(Clone, Copy)]
struct Glyph<'a> {
    width: usize,
    height: usize,
    left: i16,
    top: i16,
    advance: i16,
    coverage: &'a [u8],
}

impl<'a> Font<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, FontError> {
        if bytes.len() < HEADER
            || &bytes[..8] != b"RGFONT\0\0"
            || u16at(bytes, 8) != 0
            || u16at(bytes, 10) != 0
            || u32at(bytes, 16) as usize != bytes.len()
            || u32at(bytes, 20) != 0
        {
            return Err(FontError::Invalid);
        }
        let count = u32at(bytes, 12) as usize;
        if count == 0
            || slice(
                bytes,
                HEADER,
                count.checked_mul(STRIKE).ok_or(FontError::Invalid)?,
            )
            .is_none()
        {
            return Err(FontError::Invalid);
        }
        let font = Self { bytes, count };
        let mut previous_size = 0;
        let mut previous_end = HEADER + count * STRIKE;
        for i in 0..count {
            let s = font.strike_at(i);
            let r = s.record;
            let size = u16at(bytes, r);
            let alpha = bytes[r + 2];
            let n = u32at(bytes, r + 16) as usize;
            let k = u32at(bytes, r + 20) as usize;
            if size <= previous_size
                || !matches!(alpha, 1 | 4 | 8)
                || bytes[r + 3] != 0
                || u16at(bytes, r + 14) != 0
                || n == 0
                || i16at(bytes, r + 10) <= 0
                || slice(
                    bytes,
                    s.glyphs,
                    n.checked_mul(GLYPH).ok_or(FontError::Invalid)?,
                )
                .is_none()
                || slice(
                    bytes,
                    s.kern,
                    k.checked_mul(KERN).ok_or(FontError::Invalid)?,
                )
                .is_none()
                || s.bitmap > bytes.len()
                || s.glyphs < previous_end
                || s.kern < s.glyphs.checked_add(n * GLYPH).ok_or(FontError::Invalid)?
                || s.bitmap < s.kern.checked_add(k * KERN).ok_or(FontError::Invalid)?
            {
                return Err(FontError::Invalid);
            }
            previous_size = size;
            let mut prev = None;
            for j in 0..n {
                let g = s.glyphs + j * GLYPH;
                let cp = u32at(bytes, g);
                if bytes[g + 18..g + GLYPH].iter().any(|v| *v != 0) {
                    return Err(FontError::Invalid);
                }
                let pixels = (u16at(bytes, g + 8) as usize)
                    .checked_mul(u16at(bytes, g + 10) as usize)
                    .ok_or(FontError::Invalid)?;
                let length = match alpha {
                    1 => pixels.div_ceil(8),
                    4 => pixels.div_ceil(2),
                    _ => pixels,
                };
                let offset = (u32at(bytes, g + 4) as usize)
                    .checked_add(s.bitmap)
                    .ok_or(FontError::Invalid)?;
                let end = offset.checked_add(length).ok_or(FontError::Invalid)?;
                let next = if i + 1 < count {
                    font.strike_at(i + 1).glyphs
                } else {
                    bytes.len()
                };
                if char::from_u32(cp).is_none()
                    || prev.is_some_and(|v| cp <= v)
                    || end > next
                    || slice(bytes, offset, length).is_none()
                {
                    return Err(FontError::Invalid);
                }
                prev = Some(cp);
            }
            let fallback = u32at(bytes, r + 32);
            if s.lookup_exact(fallback).is_none() {
                return Err(FontError::Invalid);
            }
            let mut prev_pair = None;
            for j in 0..k {
                let p = s.kern + j * KERN;
                let pair = (u32at(bytes, p), u32at(bytes, p + 4));
                if prev_pair.is_some_and(|v| pair <= v)
                    || s.lookup_exact(pair.0).is_none()
                    || s.lookup_exact(pair.1).is_none()
                    || u16at(bytes, p + 10) != 0
                {
                    return Err(FontError::Invalid);
                }
                prev_pair = Some(pair);
            }
            previous_end = if i + 1 < count {
                font.strike_at(i + 1).glyphs
            } else {
                bytes.len()
            };
        }
        Ok(font)
    }
    fn strike_at(&self, index: usize) -> Strike<'a> {
        let r = HEADER + index * STRIKE;
        Strike {
            bytes: self.bytes,
            record: r,
            glyphs: u32at(self.bytes, r + 24) as usize,
            kern: u32at(self.bytes, r + 28) as usize,
            bitmap: u32at(self.bytes, r + 4) as usize,
        }
    }
    /// Exact native strike. No implicit bitmap upscaling.
    pub fn strike(&self, physical_px: u16) -> Option<Strike<'a>> {
        (0..self.count)
            .map(|i| self.strike_at(i))
            .find(|s| s.pixel_size() == physical_px)
    }
    pub fn sizes(&self) -> impl Iterator<Item = u16> + '_ {
        (0..self.count).map(|i| self.strike_at(i).pixel_size())
    }
}
impl<'a> Strike<'a> {
    pub fn pixel_size(&self) -> u16 {
        u16at(self.bytes, self.record)
    }
    pub fn ascent(&self) -> i16 {
        i16at(self.bytes, self.record + 12)
    }
    pub fn line_height(&self) -> i16 {
        i16at(self.bytes, self.record + 10)
    }
    pub fn descent(&self) -> i16 {
        i16at(self.bytes, self.record + 8)
    }
    fn lookup_exact(&self, cp: u32) -> Option<usize> {
        let n = u32at(self.bytes, self.record + 16) as usize;
        let mut lo = 0;
        let mut hi = n;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let got = u32at(self.bytes, self.glyphs + mid * GLYPH);
            if got < cp {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        (lo < n && u32at(self.bytes, self.glyphs + lo * GLYPH) == cp).then_some(lo)
    }
    fn glyph(&self, ch: char) -> Glyph<'a> {
        let idx = self.lookup_exact(ch as u32).unwrap_or_else(|| {
            self.lookup_exact(u32at(self.bytes, self.record + 32))
                .unwrap()
        });
        let p = self.glyphs + idx * GLYPH;
        let width = u16at(self.bytes, p + 8) as usize;
        let height = u16at(self.bytes, p + 10) as usize;
        let pixels = width * height;
        let length = match self.bytes[self.record + 2] {
            1 => pixels.div_ceil(8),
            4 => pixels.div_ceil(2),
            _ => pixels,
        };
        let start = self.bitmap + u32at(self.bytes, p + 4) as usize;
        Glyph {
            width,
            height,
            left: i16at(self.bytes, p + 12),
            top: i16at(self.bytes, p + 14),
            advance: i16at(self.bytes, p + 16),
            coverage: &self.bytes[start..start + length],
        }
    }
    fn kern(&self, left: char, right: char) -> i16 {
        let key = (left as u32, right as u32);
        let mut lo = 0usize;
        let mut hi = u32at(self.bytes, self.record + 20) as usize;
        while lo < hi {
            let m = lo + (hi - lo) / 2;
            let p = self.kern + m * KERN;
            let pair = (u32at(self.bytes, p), u32at(self.bytes, p + 4));
            if pair < key {
                lo = m + 1;
            } else {
                hi = m;
            }
        }
        let p = self.kern + lo * KERN;
        if lo < u32at(self.bytes, self.record + 20) as usize
            && (u32at(self.bytes, p), u32at(self.bytes, p + 4)) == key
        {
            i16at(self.bytes, p + 8)
        } else {
            0
        }
    }
    /// Tight ink rectangle of all lines, relative to the first baseline
    /// (x=0, baseline y=0), in physical pixels:
    /// `(left, top, right, bottom)`. Useful both for optically centering
    /// symbols and for clipped, allocation-free text layout. `None` for
    /// whitespace-only text.
    pub fn ink_bounds(&self, text: &str) -> Option<(i32, i32, i32, i32)> {
        let mut pen = 0i64;
        let mut baseline = 0i64;
        let mut previous = None;
        let mut min_x = i64::MAX;
        let mut min_y = i64::MAX;
        let mut max_x = i64::MIN;
        let mut max_y = i64::MIN;
        for ch in text.chars() {
            if ch == '\n' {
                pen = 0;
                baseline = baseline.saturating_add(i64::from(self.line_height()));
                previous = None;
                continue;
            }
            pen = pen.saturating_add(i64::from(previous.map_or(0, |p| self.kern(p, ch))));
            let glyph = self.glyph(ch);
            if glyph.width != 0 && glyph.height != 0 {
                let x = pen.div_euclid(64) + i64::from(glyph.left);
                let y = baseline - i64::from(glyph.top);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + glyph.width as i64);
                max_y = max_y.max(y + glyph.height as i64);
            }
            pen = pen.saturating_add(i64::from(glyph.advance));
            previous = Some(ch);
        }
        (min_x != i64::MAX).then(|| {
            (
                min_x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                min_y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                max_x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                max_y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            )
        })
    }
    /// Width is the largest line advance in pixels (rounded up); height is line count × line height.
    pub fn measure(&self, text: &str) -> (u32, u32) {
        let (mut x, mut max, mut lines) = (0i64, 0i64, 1u32);
        let mut previous = None;
        for c in text.chars() {
            if c == '\n' {
                max = max.max(x);
                x = 0;
                previous = None;
                lines = lines.saturating_add(1);
            } else {
                x = x
                    .saturating_add(i64::from(previous.map_or(0, |p| self.kern(p, c))))
                    .saturating_add(i64::from(self.glyph(c).advance));
                previous = Some(c);
            }
        }
        (
            max.max(x)
                .max(0)
                .saturating_add(63)
                .div_euclid(64)
                .min(u32::MAX as i64) as u32,
            lines.saturating_mul(self.line_height() as u32),
        )
    }
}
impl Canvas<'_> {
    /// Render onto premultiplied ARGB8888, in baseline coordinates.
    pub fn draw_text(
        &mut self,
        font: &Strike<'_>,
        text: &str,
        x: i32,
        baseline: i32,
        color: Color,
    ) {
        let mut pen = 0i64; // 26.6 fixed point
        let mut line = i64::from(baseline);
        let mut prev = None;
        let clip = self
            .clip
            .intersect(Rect::new(0, 0, self.width, self.height));
        for ch in text.chars() {
            if ch == '\n' {
                pen = 0;
                line = line.saturating_add(i64::from(font.line_height()));
                prev = None;
                continue;
            }
            pen = pen.saturating_add(i64::from(prev.map_or(0, |p| font.kern(p, ch))));
            let g = font.glyph(ch);
            let gx = i64::from(x)
                .saturating_add(pen.div_euclid(64))
                .saturating_add(i64::from(g.left));
            let gy = line.saturating_sub(i64::from(g.top));
            let left = gx.max(i64::from(clip.x));
            let top = gy.max(i64::from(clip.y));
            let right = gx
                .saturating_add(g.width as i64)
                .min(i64::from(clip.x) + i64::from(clip.w));
            let bottom = gy
                .saturating_add(g.height as i64)
                .min(i64::from(clip.y) + i64::from(clip.h));
            for yy in top..bottom {
                for xx in left..right {
                    let pos = (yy - gy) as usize * g.width + (xx - gx) as usize;
                    let coverage = match font.bytes[font.record + 2] {
                        1 => {
                            if g.coverage[pos / 8] & (0x80 >> (pos % 8)) != 0 {
                                255
                            } else {
                                0
                            }
                        }
                        4 => {
                            let b = g.coverage[pos / 2];
                            (if pos.is_multiple_of(2) {
                                b >> 4
                            } else {
                                b & 15
                            }) * 17
                        }
                        _ => g.coverage[pos],
                    };
                    let a = (u32::from(coverage) * u32::from(color.a) + 127) / 255;
                    if a == 0 {
                        continue;
                    }
                    let p = self.offset
                        + (yy as usize) * self.stride
                        + (xx as usize) * 4;
                    let dst = &mut self.data[p..p + 4];
                    let inv = 255 - a;
                    for (d, src) in dst[..3].iter_mut().zip([color.b, color.g, color.r]) {
                        *d = ((u32::from(src) * a + u32::from(*d) * inv + 127) / 255) as u8;
                    }
                    dst[3] = (a + (u32::from(dst[3]) * inv + 127) / 255) as u8;
                }
            }
            pen = pen.saturating_add(i64::from(g.advance));
            prev = Some(ch);
        }
    }
}
