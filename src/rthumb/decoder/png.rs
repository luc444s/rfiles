use super::{
    image_orientation, try_zeroed, validate_dimensions, Budget, DecodeError,
};
use crate::rthumb::config::ThumbSpec;
use crate::rthumb::format::{fit_dimensions, pack_rgb565, Orientation, PixelFormat, Thumbnail};
use super::resample::{resample_full, Source, SourceKind};
use std::{
    io::Cursor,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

fn map_png_error(error: png::DecodingError) -> DecodeError {
    match error {
        png::DecodingError::LimitsExceeded => DecodeError::MemoryLimit,
        png::DecodingError::IoError(_) => DecodeError::Io,
        _ => DecodeError::Corrupt,
    }
}

// ---------------- PNG: streaming row downsampler ----------------

pub(super) fn decode_png(
    data: &[u8],
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
    budget: &mut Budget,
) -> Result<Thumbnail, DecodeError> {
    let mut limits = png::Limits::default();
    limits.bytes = budget.limit.max(1024 * 1024);
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(data), limits);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(map_png_error)?;
    let width = reader.info().width;
    let height = reader.info().height;
    validate_dimensions(width, height)?;
    let interlaced = reader.info().interlaced;
    let orientation = reader
        .info()
        .exif_metadata
        .as_deref()
        .and_then(image::metadata::Orientation::from_exif_chunk)
        .map(image_orientation)
        .unwrap_or(Orientation::Normal);
    let (out_w, out_h) = fit_dimensions(
        if orientation.swaps_axes() { height } else { width },
        if orientation.swaps_axes() { width } else { height },
        spec.max_dim,
    );
    if out_w == 0 || out_h == 0 {
        return Err(DecodeError::Corrupt);
    }
    if interlaced || orientation != Orientation::Normal {
        let size = reader.output_buffer_size().ok_or(DecodeError::TooLarge)?;
        if size > budget.limit.saturating_sub(budget.current) {
            return Err(DecodeError::MemoryLimit);
        }
        budget.charge(size)?;
        let mut buffer = try_zeroed(size)?;
        reader.next_frame(&mut buffer).map_err(map_png_error)?;
        let (color, depth) = reader.output_color_type();
        let kind = png_source_kind(color, depth).ok_or(DecodeError::Unsupported)?;
        let source = Source {
            data: &buffer,
            width: width as usize,
            height: height as usize,
            kind,
        };
        let result = resample_full(source, orientation, spec, cancel, budget);
        budget.release(size);
        return result;
    }
    let (color, depth) = reader.output_color_type();
    let kind = png_source_kind(color, depth).ok_or(DecodeError::Unsupported)?;
    let output_bytes = (out_w as usize)
        .checked_mul(out_h as usize)
        .and_then(|n| n.checked_mul(spec.format.bytes_per_pixel()))
        .ok_or(DecodeError::MemoryLimit)?;
    budget.charge(output_bytes)?;
    let mut thumbnail = Thumbnail::new(out_w, out_h, spec.format).ok_or(DecodeError::MemoryLimit)?;
    let mut sink = StreamingSink::new(width, height, out_w, out_h, spec.format, kind);
    let mut rows_seen = 0u32;
    loop {
        if cancel.load(Ordering::Relaxed) {
            budget.release(output_bytes);
            return Err(DecodeError::Cancelled);
        }
        let row = reader.next_row().map_err(map_png_error)?;
        let Some(row) = row else {
            break;
        };
        let row_data = row.data();
        // next_row borrow ends after push_row returns.
        sink.push_row(row_data, &mut thumbnail).map_err(|e| {
            e
        })?;
        rows_seen += 1;
    }
    if rows_seen != height {
        budget.release(output_bytes);
        return Err(DecodeError::Corrupt);
    }
    sink.finish(&mut thumbnail);
    budget.release(output_bytes);
    Ok(thumbnail)
}

fn png_source_kind(color: png::ColorType, depth: png::BitDepth) -> Option<SourceKind> {
    if depth != png::BitDepth::Eight {
        return None;
    }
    match color {
        png::ColorType::Grayscale => Some(SourceKind::Gray),
        png::ColorType::GrayscaleAlpha => Some(SourceKind::GrayAlpha),
        png::ColorType::Rgb => Some(SourceKind::Rgb),
        png::ColorType::Rgba => Some(SourceKind::Rgba),
        png::ColorType::Indexed => None,
    }
}

struct StreamingSink {
    src_w: u32,
    src_h: u32,
    out_w: u32,
    out_h: u32,
    format: PixelFormat,
    kind: SourceKind,
    row_sums: Vec<u64>,
    row_counts: Vec<u32>,
    acc: Vec<u64>,
    acc_count: u64,
    current_dy: Option<u32>,
    row_index: u32,
}

impl StreamingSink {
    fn new(
        src_w: u32,
        src_h: u32,
        out_w: u32,
        out_h: u32,
        format: PixelFormat,
        kind: SourceKind,
    ) -> Self {
        Self {
            src_w,
            src_h,
            out_w,
            out_h,
            format,
            kind,
            row_sums: vec![0; out_w as usize * 4],
            row_counts: vec![0; out_w as usize],
            acc: vec![0; out_w as usize * 4],
            acc_count: 0,
            current_dy: None,
            row_index: 0,
        }
    }

    fn flush(&mut self, dy: u32, thumbnail: &mut Thumbnail) {
        if self.acc_count == 0 {
            return;
        }
        let bpp = self.format.bytes_per_pixel();
        let count = self.acc_count;
        let out_w = self.out_w as usize;
        let row = dy as usize;
        for dx in 0..out_w {
            let base = dx * 4;
            let avg = |c: usize| ((self.acc[base + c] + count / 2) / count) as u32;
            let dst = (row * out_w + dx) * bpp;
            match self.format {
                PixelFormat::Rgb565 => {
                    let bytes = pack_rgb565(avg(0).min(255) as u8, avg(1).min(255) as u8, avg(2).min(255) as u8);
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
        self.acc.fill(0);
        self.acc_count = 0;
    }

    fn push_row(&mut self, row: &[u8], thumbnail: &mut Thumbnail) -> Result<(), DecodeError> {
        let src_w = self.src_w as usize;
        let expected = src_w
            .checked_mul(self.kind.bytes_per_pixel())
            .ok_or(DecodeError::Corrupt)?;
        if row.len() < expected {
            return Err(DecodeError::Corrupt);
        }
        let dy = ((self.row_index as u64 * self.out_h as u64) / self.src_h as u64)
            .min(u64::from(self.out_h - 1)) as u32;
        if let Some(previous) = self.current_dy {
            if previous != dy {
                self.flush(previous, thumbnail);
            }
        }
        self.current_dy = Some(dy);
        self.row_sums.fill(0);
        self.row_counts.fill(0);
        let out_w = self.out_w as u64;
        let src_w64 = self.src_w as u64;
        let rgba_premul = self.format == PixelFormat::Rgba8888;
        for sx in 0..src_w {
            let dx = ((sx as u64 * out_w) / src_w64).min(out_w - 1) as usize;
            let [r, g, b, a] = self.kind.rgba(row, sx);
            let base = dx * 4;
            if rgba_premul {
                let a = u64::from(a);
                self.row_sums[base] += (u64::from(r) * a + 127) / 255;
                self.row_sums[base + 1] += (u64::from(g) * a + 127) / 255;
                self.row_sums[base + 2] += (u64::from(b) * a + 127) / 255;
                self.row_sums[base + 3] += a;
            } else {
                let a = u64::from(a);
                let inv = 255 - a;
                let compose = |c: u8| (u64::from(c) * a + 255 * inv + 127) / 255;
                self.row_sums[base] += compose(r);
                self.row_sums[base + 1] += compose(g);
                self.row_sums[base + 2] += compose(b);
            }
            self.row_counts[dx] += 1;
        }
        for dx in 0..self.out_w as usize {
            let count = self.row_counts[dx] as u64;
            if count == 0 {
                continue;
            }
            let base = dx * 4;
            self.acc[base] += (self.row_sums[base] + count / 2) / count;
            self.acc[base + 1] += (self.row_sums[base + 1] + count / 2) / count;
            self.acc[base + 2] += (self.row_sums[base + 2] + count / 2) / count;
            if rgba_premul {
                self.acc[base + 3] += (self.row_sums[base + 3] + count / 2) / count;
            }
        }
        self.acc_count += 1;
        self.row_index += 1;
        Ok(())
    }

    fn finish(mut self, thumbnail: &mut Thumbnail) {
        if let Some(dy) = self.current_dy {
            self.flush(dy, thumbnail);
        }
    }
}
