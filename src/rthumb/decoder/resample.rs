use super::{Budget, DecodeError};
use crate::rthumb::config::ThumbSpec;
use crate::rthumb::format::{fit_dimensions, pack_rgb565, Orientation, PixelFormat, Thumbnail};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Copy)]
pub(super) enum SourceKind {
    Rgb,
    Rgba,
    Gray,
    GrayAlpha,
}

impl SourceKind {
    pub(super) const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb => 3,
            Self::Rgba => 4,
            Self::Gray => 1,
            Self::GrayAlpha => 2,
        }
    }
    pub(super) fn rgba(self, data: &[u8], x: usize) -> [u8; 4] {
        let bpp = self.bytes_per_pixel();
        let index = x * bpp;
        let p = &data[index..index + bpp];
        match self {
            Self::Rgb => [p[0], p[1], p[2], 255],
            Self::Rgba => [p[0], p[1], p[2], p[3]],
            Self::Gray => [p[0], p[0], p[0], 255],
            Self::GrayAlpha => [p[0], p[0], p[0], p[1]],
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Source<'a> {
    pub(super) data: &'a [u8],
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) kind: SourceKind,
}

pub(super) fn resample_full(
    source: Source<'_>,
    orientation: Orientation,
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
    budget: &mut Budget,
) -> Result<Thumbnail, DecodeError> {
    let (src_w, src_h) = (source.width, source.height);
    let (oriented_w, oriented_h) = if orientation.swaps_axes() {
        (src_h, src_w)
    } else {
        (src_w, src_h)
    };
    let (out_w, out_h) = fit_dimensions(oriented_w as u32, oriented_h as u32, spec.max_dim);
    if out_w == 0 || out_h == 0 {
        return Err(DecodeError::Corrupt);
    }
    let out_bytes = (out_w as usize)
        .checked_mul(out_h as usize)
        .and_then(|n| n.checked_mul(spec.format.bytes_per_pixel()))
        .ok_or(DecodeError::MemoryLimit)?;
    budget.charge(out_bytes)?;
    let mut thumbnail = match Thumbnail::new(out_w, out_h, spec.format) {
        Some(t) => t,
        None => {
            budget.release(out_bytes);
            return Err(DecodeError::MemoryLimit);
        }
    };
    let bpp = spec.format.bytes_per_pixel();
    let out_w_usize = out_w as usize;
    let out_h_usize = out_h as usize;
    let sw = src_w as f64;
    let sh = src_h as f64;
    for dy in 0..out_h_usize {
        if dy % 32 == 0 && cancel.load(Ordering::Relaxed) {
            budget.release(out_bytes);
            return Err(DecodeError::Cancelled);
        }
        let y0 = dy as f64;
        let y1 = y0 + 1.0;
        for dx in 0..out_w_usize {
            let x0 = dx as f64;
            let x1 = x0 + 1.0;
            // Map the destination pixel rectangle through the inverse EXIF
            // orientation into source space, then box-average source pixels.
            let corners = [
                orientation.source_point(x0, y0, sw, sh),
                orientation.source_point(x1, y0, sw, sh),
                orientation.source_point(x0, y1, sw, sh),
                orientation.source_point(x1, y1, sw, sh),
            ];
            let min_x = corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
            let max_x = corners.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max);
            let min_y = corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
            let max_y = corners.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max);
            let sx0 = (min_x.floor() as i64).clamp(0, src_w as i64 - 1) as usize;
            let sx1_excl = (max_x.ceil() as i64).clamp(1, src_w as i64) as usize;
            let sy0 = (min_y.floor() as i64).clamp(0, src_h as i64 - 1) as usize;
            let sy1_excl = (max_y.ceil() as i64).clamp(1, src_h as i64) as usize;
            let mut acc = [0u64; 4];
            let mut count = 0u64;
            for sy in sy0..sy1_excl.max(sy0 + 1) {
                let row_start = sy * src_w;
                for sx in sx0..sx1_excl.max(sx0 + 1) {
                    let [r, g, b, a] = source.kind.rgba(source.data, row_start + sx);
                    let a = u64::from(a);
                    if spec.format == PixelFormat::Rgba8888 {
                        acc[0] += (u64::from(r) * a + 127) / 255;
                        acc[1] += (u64::from(g) * a + 127) / 255;
                        acc[2] += (u64::from(b) * a + 127) / 255;
                        acc[3] += a;
                    } else {
                        // RGB565 has no alpha: compose transparent pixels over white.
                        let inv = 255 - a;
                        acc[0] += (u64::from(r) * a + 255 * inv + 127) / 255;
                        acc[1] += (u64::from(g) * a + 255 * inv + 127) / 255;
                        acc[2] += (u64::from(b) * a + 255 * inv + 127) / 255;
                    }
                    count += 1;
                }
            }
            if count == 0 {
                continue;
            }
            let avg = |i: usize| ((acc[i] + count / 2) / count) as u32;
            let dst = (dy * out_w_usize + dx) * bpp;
            match spec.format {
                PixelFormat::Rgb565 => {
                    let bytes = pack_rgb565(
                        avg(0).min(255) as u8,
                        avg(1).min(255) as u8,
                        avg(2).min(255) as u8,
                    );
                    thumbnail.pixels[dst..dst + 2].copy_from_slice(&bytes);
                }
                PixelFormat::Rgba8888 => {
                    let a = avg(3).min(255);
                    let (r, g, b) = if a == 0 {
                        (0, 0, 0)
                    } else {
                        (
                            ((avg(0) * 255 + a / 2) / a).min(255),
                            ((avg(1) * 255 + a / 2) / a).min(255),
                            ((avg(2) * 255 + a / 2) / a).min(255),
                        )
                    };
                    thumbnail.pixels[dst..dst + 4]
                        .copy_from_slice(&[r as u8, g as u8, b as u8, a as u8]);
                }
            }
        }
    }
    budget.release(out_bytes);
    Ok(thumbnail)
}
