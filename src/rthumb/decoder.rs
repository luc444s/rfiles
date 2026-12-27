//! Bounded, CPU-only image decoding for thumbnails.
//!
//! Supported formats: JPEG, PNG, WebP, BMP and GIF (first frame only).
//! Formats are identified by magic bytes, never executed as active content.
//! JPEG uses reduced-IDCT (scaled) decoding when available; PNG uses a
//! streaming box downsampler for non-interlaced images. All decoders receive
//! strict dimension limits and a bounded temporary-memory budget.
use super::cache::ThumbKey;
use super::config::ThumbSpec;
use super::format::{fit_dimensions, pack_rgb565, Orientation, PixelFormat, Thumbnail};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// Hard limit for the compressed input file.
pub const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
/// Hard limit for source dimensions (before scaling).
pub const MAX_SOURCE_DIM: u32 = 16_384;
/// Hard limit for source pixels (48 MP photos are accepted via reduced JPEG).
pub const MAX_SOURCE_PIXELS: u64 = 64_000_000;
/// Cooperative post-decode wall limit. A decoder blocked in a syscall or a
/// non-interruptible library call cannot be forcibly stopped; callers only
/// drop its result once it returns.
pub const DECODE_SOFT_DEADLINE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Unsupported,
    Corrupt,
    TooLarge,
    MemoryLimit,
    Cancelled,
    Changed,
    Io,
}

impl DecodeError {
    pub const fn is_unsupported(self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

#[derive(Debug)]
pub struct DecodeOutcome {
    pub thumbnail: Thumbnail,
    pub temp_peak: usize,
    pub temp_limit: usize,
    pub scaled: bool,
}

struct Budget {
    limit: usize,
    current: usize,
    peak: usize,
}

impl Budget {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            current: 0,
            peak: 0,
        }
    }
    fn charge(&mut self, bytes: usize) -> Result<(), DecodeError> {
        let next = self.current.checked_add(bytes).ok_or(DecodeError::MemoryLimit)?;
        if next > self.limit {
            return Err(DecodeError::MemoryLimit);
        }
        self.current = next;
        self.peak = self.peak.max(next);
        Ok(())
    }
    fn release(&mut self, bytes: usize) {
        self.current = self.current.saturating_sub(bytes);
    }
}

fn try_zeroed(len: usize) -> Result<Vec<u8>, DecodeError> {
    let mut vec = Vec::new();
    vec.try_reserve_exact(len).map_err(|_| DecodeError::MemoryLimit)?;
    vec.resize(len, 0);
    Ok(vec)
}

/// Supported extension check used before queueing requests on the UI thread.
pub fn is_supported_image_name(name: &std::ffi::OsStr) -> bool {
    let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "webp" | "bmp" | "gif"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Jpeg,
    Png,
    Gif,
    Bmp,
    WebP,
}

fn sniff(data: &[u8]) -> Option<Kind> {
    if data.len() >= 3 && data[0] == 0xff && data[1] == 0xd8 && data[2] == 0xff {
        Some(Kind::Jpeg)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Kind::Png)
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some(Kind::Gif)
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some(Kind::WebP)
    } else if data.starts_with(b"BM") {
        Some(Kind::Bmp)
    } else {
        None
    }
}

fn validate_dimensions(width: u32, height: u32) -> Result<(), DecodeError> {
    if width == 0 || height == 0 {
        return Err(DecodeError::Corrupt);
    }
    if width > MAX_SOURCE_DIM || height > MAX_SOURCE_DIM {
        return Err(DecodeError::TooLarge);
    }
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or(DecodeError::TooLarge)?;
    if pixels > MAX_SOURCE_PIXELS {
        return Err(DecodeError::TooLarge);
    }
    Ok(())
}

fn map_png_error(error: png::DecodingError) -> DecodeError {
    match error {
        png::DecodingError::LimitsExceeded => DecodeError::MemoryLimit,
        png::DecodingError::IoError(_) => DecodeError::Io,
        _ => DecodeError::Corrupt,
    }
}

fn map_image_error(error: image::ImageError) -> DecodeError {
    use image::ImageError;
    match error {
        ImageError::Limits(_) => DecodeError::MemoryLimit,
        ImageError::Unsupported(_) => DecodeError::Unsupported,
        ImageError::IoError(_) => DecodeError::Io,
        _ => DecodeError::Corrupt,
    }
}

fn image_orientation(orientation: image::metadata::Orientation) -> Orientation {
    use image::metadata::Orientation as O;
    match orientation {
        O::NoTransforms => Orientation::Normal,
        O::FlipHorizontal => Orientation::FlipH,
        O::Rotate180 => Orientation::Rotate180,
        O::FlipVertical => Orientation::FlipV,
        O::Rotate90FlipH => Orientation::Transpose,
        O::Rotate90 => Orientation::Rotate90,
        O::Rotate270FlipH => Orientation::Transverse,
        O::Rotate270 => Orientation::Rotate270,
    }
}

/// Decode one thumbnail from an already opened file, verifying identity before
/// and after decoding. The file is opened non-blocking and must be a regular
/// file; FIFOs/devices are rejected without blocking the worker.
pub fn decode_file(
    path: &Path,
    key: &ThumbKey,
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
) -> Result<DecodeOutcome, DecodeError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(DecodeError::Cancelled);
    }
    if !spec.enabled() {
        return Err(DecodeError::Unsupported);
    }
    let started = Instant::now();
    let mut budget = Budget::new(spec.temp_decode_bytes);
    let data = read_verified_file(path, key, &mut budget, cancel)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(DecodeError::Cancelled);
    }
    let mut outcome = decode_loaded(&data, spec, cancel, &mut budget, started)?;
    // Post-decode identity check: modified/deleted during decoding is discarded.
    let meta = std::fs::metadata(path).map_err(|_| DecodeError::Changed)?;
    let (dev, ino, mtime, mtime_nsec) = crate::sys::metadata_identity(&meta);
    if dev != key.dev
        || ino != key.ino
        || meta.len() != key.size
        || mtime != key.mtime_sec
        || mtime_nsec != key.mtime_nsec
    {
        return Err(DecodeError::Changed);
    }
    outcome.temp_peak = budget.peak;
    Ok(outcome)
}

/// Decode from in-memory bytes (tests and internal use). `data` is charged to
/// the temporary budget to reflect the memory that would be held when read
/// from a file.
pub fn decode_bytes(
    data: &[u8],
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
) -> Result<DecodeOutcome, DecodeError> {
    if data.len() > MAX_INPUT_BYTES {
        return Err(DecodeError::TooLarge);
    }
    let mut budget = Budget::new(spec.temp_decode_bytes);
    budget.charge(data.len())?;
    decode_loaded(data, spec, cancel, &mut budget, Instant::now())
}

/// Decode intentionally unbounded metadata helper for tests/benchmarks.
pub fn decode_file_path(
    path: &Path,
    key: &ThumbKey,
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
) -> Result<DecodeOutcome, DecodeError> {
    decode_file(path, key, spec, cancel)
}

#[cfg(unix)]
fn open_verified(path: &Path) -> std::io::Result<File> {
    use std::ffi::CString;
    use std::os::fd::FromRawFd;
    use std::os::unix::ffi::OsStrExt;
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "NUL in path"))?;
    // SAFETY: c_path is NUL-terminated; open returns an owned descriptor.
    let fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: fd ownership is transferred exactly once.
    Ok(unsafe { File::from_raw_fd(fd) })
}

#[cfg(not(unix))]
fn open_verified(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

fn read_verified_file(
    path: &Path,
    key: &ThumbKey,
    budget: &mut Budget,
    cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, DecodeError> {
    let mut file = open_verified(path).map_err(|_| DecodeError::Io)?;
    let meta = file.metadata().map_err(|_| DecodeError::Io)?;
    if !meta.is_file() {
        return Err(DecodeError::Unsupported);
    }
    let (dev, ino, mtime, mtime_nsec) = crate::sys::metadata_identity(&meta);
    if dev != key.dev
        || ino != key.ino
        || meta.len() != key.size
        || mtime != key.mtime_sec
        || mtime_nsec != key.mtime_nsec
    {
        return Err(DecodeError::Changed);
    }
    if meta.len() > MAX_INPUT_BYTES as u64 {
        return Err(DecodeError::TooLarge);
    }
    let len = usize::try_from(meta.len()).map_err(|_| DecodeError::TooLarge)?;
    if len == 0 {
        return Err(DecodeError::Corrupt);
    }
    budget.charge(len)?;
    let mut data = try_zeroed(len)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(DecodeError::Cancelled);
    }
    file.read_exact(&mut data).map_err(|_| DecodeError::Changed)?;
    Ok(data)
}

fn decode_loaded(
    data: &[u8],
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
    budget: &mut Budget,
    started: Instant,
) -> Result<DecodeOutcome, DecodeError> {
    if data.is_empty() || data.len() > MAX_INPUT_BYTES {
        return Err(DecodeError::TooLarge);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(DecodeError::Cancelled);
    }
    let kind = sniff(data).ok_or(DecodeError::Unsupported)?;
    let mut scaled = false;
    let thumbnail = match kind {
        Kind::Jpeg => {
            scaled = true;
            decode_jpeg(data, spec, cancel, budget, &mut scaled)?
        }
        Kind::Png => decode_png(data, spec, cancel, budget)?,
        Kind::Gif => decode_image_codec(data, spec, cancel, budget, ImageKind::Gif)?,
        Kind::Bmp => decode_image_codec(data, spec, cancel, budget, ImageKind::Bmp)?,
        Kind::WebP => decode_image_codec(data, spec, cancel, budget, ImageKind::WebP)?,
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(DecodeError::Cancelled);
    }
    if started.elapsed() > DECODE_SOFT_DEADLINE {
        // Cooperative post-hoc rejection; blocked decoder calls are not
        // interruptible and are documented as such.
        return Err(DecodeError::TooLarge);
    }
    Ok(DecodeOutcome {
        thumbnail,
        temp_peak: budget.peak,
        temp_limit: budget.limit,
        scaled,
    })
}

// ---------------- JPEG: reduced-IDCT decoding ----------------

fn decode_jpeg(
    data: &[u8],
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
    budget: &mut Budget,
    scaled: &mut bool,
) -> Result<Thumbnail, DecodeError> {
    use zune_core::{
        bytestream::ZCursor,
        colorspace::ColorSpace,
        options::{DecoderOptions, JpegScale},
    };
    use zune_jpeg::JpegDecoder;

    let options = DecoderOptions::default()
        .set_max_width(MAX_SOURCE_DIM as usize)
        .set_max_height(MAX_SOURCE_DIM as usize)
        .set_strict_mode(true)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
    decoder.decode_headers().map_err(|_| DecodeError::Corrupt)?;
    let (coded_w, coded_h) = decoder.dimensions().ok_or(DecodeError::Corrupt)?;
    let (coded_w, coded_h) = (coded_w as u32, coded_h as u32);
    validate_dimensions(coded_w, coded_h)?;
    let orientation = decoder
        .exif()
        .and_then(|exif| image::metadata::Orientation::from_exif_chunk(exif))
        .map(image_orientation)
        .unwrap_or(Orientation::Normal);
    decoder.set_options({
        let current = *decoder.options();
        current.jpeg_set_out_colorspace(ColorSpace::RGB)
    });
    let (oriented_w, oriented_h) = if orientation.swaps_axes() {
        (coded_h, coded_w)
    } else {
        (coded_w, coded_h)
    };
    let (out_w, out_h) = fit_dimensions(oriented_w, oriented_h, spec.max_dim);
    if out_w == 0 || out_h == 0 {
        return Err(DecodeError::Corrupt);
    }
    let (need_w, need_h) = if orientation.swaps_axes() {
        (out_h, out_w)
    } else {
        (out_w, out_h)
    };

    let scales = [
        JpegScale::Eighth,
        JpegScale::Quarter,
        JpegScale::ThreeEighths,
        JpegScale::Half,
        JpegScale::FiveEighths,
        JpegScale::ThreeQuarters,
        JpegScale::SevenEighths,
    ];
    let mut chosen = None;
    for scale in scales {
        if let Some((w, h)) = decoder.scaled_dimensions(scale) {
            if w >= need_w as usize && h >= need_h as usize {
                chosen = Some((scale, w, h));
                break;
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(DecodeError::Cancelled);
    }
    let (decode_w, decode_h, decoded) = if let Some((scale, w, h)) = chosen {
        let bytes = w
            .checked_mul(h)
            .and_then(|n| n.checked_mul(3))
            .ok_or(DecodeError::MemoryLimit)?;
        budget.charge(bytes)?;
        let mut buffer = try_zeroed(bytes)?;
        let result = decoder.decode_scaled_into(scale, &mut buffer);
        if result.is_err() {
            budget.release(bytes);
            return Err(DecodeError::Corrupt);
        }
        (w, h, buffer)
    } else {
        *scaled = false;
        let w = coded_w as usize;
        let h = coded_h as usize;
        let bytes = w
            .checked_mul(h)
            .and_then(|n| n.checked_mul(3))
            .ok_or(DecodeError::MemoryLimit)?;
        budget.charge(bytes)?;
        let mut buffer = try_zeroed(bytes)?;
        if decoder.decode_into(&mut buffer).is_err() {
            budget.release(bytes);
            return Err(DecodeError::Corrupt);
        }
        (w, h, buffer)
    };
    if cancel.load(Ordering::Relaxed) {
        budget.release(decoded.len());
        return Err(DecodeError::Cancelled);
    }
    let source = Source {
        data: &decoded,
        width: decode_w,
        height: decode_h,
        kind: SourceKind::Rgb,
    };
    let result = resample_full(source, orientation, spec, cancel, budget);
    budget.release(decoded.len());
    result
}

// ---------------- PNG: streaming row downsampler ----------------

fn decode_png(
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

// ---------------- BMP / GIF / WebP via image crate ----------------

#[derive(Clone, Copy)]
enum ImageKind {
    Bmp,
    Gif,
    WebP,
}

fn decode_image_codec(
    data: &[u8],
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
    budget: &mut Budget,
    kind: ImageKind,
) -> Result<Thumbnail, DecodeError> {
    use image::ImageDecoder;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_DIM);
    limits.max_image_height = Some(MAX_SOURCE_DIM);
    limits.max_alloc = Some(spec.temp_decode_bytes as u64);
    let cursor = Cursor::new(data);
    macro_rules! run {
        ($decoder:expr) => {{
            let mut decoder = $decoder.map_err(map_image_error)?;
            decoder.set_limits(limits).map_err(map_image_error)?;
            decode_with_image_decoder(decoder, spec, cancel, budget)
        }};
    }
    match kind {
        ImageKind::Bmp => run!(image::codecs::bmp::BmpDecoder::new(cursor)),
        ImageKind::Gif => run!(image::codecs::gif::GifDecoder::new(cursor)),
        ImageKind::WebP => run!(image::codecs::webp::WebPDecoder::new(cursor)),
    }
}

fn decode_with_image_decoder<D: image::ImageDecoder>(
    mut decoder: D,
    spec: ThumbSpec,
    cancel: &Arc<AtomicBool>,
    budget: &mut Budget,
) -> Result<Thumbnail, DecodeError> {
    use image::ColorType;
    let (width, height) = decoder.dimensions();
    validate_dimensions(width, height)?;
    let kind = match decoder.color_type() {
        ColorType::Rgb8 => SourceKind::Rgb,
        ColorType::Rgba8 => SourceKind::Rgba,
        ColorType::L8 => SourceKind::Gray,
        ColorType::La8 => SourceKind::GrayAlpha,
        _ => return Err(DecodeError::Unsupported),
    };
    let orientation = decoder
        .orientation()
        .map(image_orientation)
        .unwrap_or(Orientation::Normal);
    let total = decoder.total_bytes();
    // Full-frame decoders need at least an output-sized temporary buffer;
    // reserve a conservative 4 bytes per pixel against decoder internals too.
    let worst_case = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|n| n.checked_mul(4))
        .ok_or(DecodeError::MemoryLimit)?;
    if worst_case > budget.limit as u64 {
        return Err(DecodeError::MemoryLimit);
    }
    let total = usize::try_from(total).map_err(|_| DecodeError::MemoryLimit)?;
    if total > budget.limit.saturating_sub(budget.current) {
        return Err(DecodeError::MemoryLimit);
    }
    budget.charge(total)?;
    let mut buffer = try_zeroed(total)?;
    if cancel.load(Ordering::Relaxed) {
        budget.release(total);
        return Err(DecodeError::Cancelled);
    }
    decoder.read_image(&mut buffer).map_err(|error| {
        budget.release(total);
        map_image_error(error)
    })?;
    if cancel.load(Ordering::Relaxed) {
        budget.release(total);
        return Err(DecodeError::Cancelled);
    }
    let source = Source {
        data: &buffer,
        width: width as usize,
        height: height as usize,
        kind,
    };
    let result = resample_full(source, orientation, spec, cancel, budget);
    budget.release(total);
    result
}

// ---------------- Shared resampler / compositor ----------------

#[derive(Clone, Copy)]
enum SourceKind {
    Rgb,
    Rgba,
    Gray,
    GrayAlpha,
}

impl SourceKind {
    const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb => 3,
            Self::Rgba => 4,
            Self::Gray => 1,
            Self::GrayAlpha => 2,
        }
    }
    fn rgba(self, data: &[u8], x: usize) -> [u8; 4] {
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
struct Source<'a> {
    data: &'a [u8],
    width: usize,
    height: usize,
    kind: SourceKind,
}

fn resample_full(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rthumb::config::{ThumbConfig, ThumbnailQuality};

    fn spec(q: ThumbnailQuality) -> ThumbSpec {
        q.spec()
    }

    fn cancel() -> Arc<AtomicBool> {
        Arc::new(AtomicBool::new(false))
    }

    fn decode_fixture(name: &str, q: ThumbnailQuality) -> Result<DecodeOutcome, DecodeError> {
        let bytes: &[u8] = match name {
            "sample.jpg" => include_bytes!("../../tests/fixtures/sample.jpg"),
            "orientation6.jpg" => include_bytes!("../../tests/fixtures/orientation6.jpg"),
            "alpha.png" => include_bytes!("../../tests/fixtures/alpha.png"),
            "large.png" => include_bytes!("../../tests/fixtures/large.png"),
            "sample.bmp" => include_bytes!("../../tests/fixtures/sample.bmp"),
            "anim.gif" => include_bytes!("../../tests/fixtures/anim.gif"),
            "sample.webp" => include_bytes!("../../tests/fixtures/sample.webp"),
            "corrupt.png" => include_bytes!("../../tests/fixtures/corrupt.png"),
            "corrupt.jpg" => include_bytes!("../../tests/fixtures/corrupt.jpg"),
            "bomb.png" => include_bytes!("../../tests/fixtures/bomb.png"),
            _ => panic!("unknown fixture {name}"),
        };
        decode_bytes(bytes, spec(q), &cancel())
    }

    #[test]
    fn all_formats_decode_in_economy_balanced_and_high() {
        for q in [
            ThumbnailQuality::Economy,
            ThumbnailQuality::Balanced,
            ThumbnailQuality::HighQuality,
        ] {
            let s = spec(q);
            for name in ["sample.jpg", "alpha.png", "sample.bmp", "anim.gif", "sample.webp", "large.png"] {
                let out = decode_fixture(name, q)
                    .unwrap_or_else(|e| panic!("{name} in {:?} failed: {e:?}", q));
                let t = out.thumbnail;
                assert!(t.width() > 0 && t.height() > 0);
                assert!(t.width() <= s.max_dim && t.height() <= s.max_dim);
                assert_eq!(t.format(), s.format);
                assert_eq!(t.pixels().len(), t.width() as usize * t.height() as usize * s.format.bytes_per_pixel());
                assert!(out.temp_peak <= s.temp_decode_bytes, "{name} {q:?}: {} > {}", out.temp_peak, s.temp_decode_bytes);
                assert!(out.temp_peak > 0);
            }
        }
    }

    #[test]
    fn aspect_ratio_is_preserved_never_cropped_or_stretched() {
        let eco = decode_fixture("sample.jpg", ThumbnailQuality::Economy).unwrap().thumbnail;
        assert_eq!((eco.width(), eco.height()), (32, 16));
        let hq = decode_fixture("alpha.png", ThumbnailQuality::HighQuality).unwrap().thumbnail;
        assert_eq!((hq.width(), hq.height()), (64, 32));
        let big = decode_fixture("large.png", ThumbnailQuality::Balanced).unwrap().thumbnail;
        assert_eq!((big.width(), big.height()), (128, 64));
    }

    #[test]
    fn exif_orientation_is_applied_and_can_swap_dimensions() {
        let out = decode_fixture("orientation6.jpg", ThumbnailQuality::Economy).unwrap();
        // Stored 240x120, orientation 6 -> oriented 120x240, fitted into 32 -> 16x32.
        assert_eq!((out.thumbnail.width(), out.thumbnail.height()), (16, 32));
        assert!(out.scaled);
        // Rotated left red/right blue: after 90 CW, red should be at top.
        let px_top = out.thumbnail.pixels()[..2].to_vec();
        let bottom = (31 * 16) * 2;
        let px_bottom = out.thumbnail.pixels()[bottom..bottom + 2].to_vec();
        let unpack = |p: &[u8]| {
            let v = u16::from_le_bytes([p[0], p[1]]);
            ((v >> 11) & 31, (v >> 5) & 63, v & 31)
        };
        let (rt, gt, bt) = unpack(&px_top);
        let (rb, gb, bb) = unpack(&px_bottom);
        assert!(rt > bt && rt > gt, "top should be red: {px_top:?}");
        assert!(bb > rb && bb > gb, "bottom should be blue: {px_bottom:?}");
    }

    #[test]
    fn alpha_is_preserved_in_rgba_and_composed_on_white_in_rgb565() {
        let hq = decode_fixture("alpha.png", ThumbnailQuality::HighQuality).unwrap().thumbnail;
        // Left half transparent, right half opaque green.
        let left = hq.pixels()[0..4].to_vec();
        let right_x = (hq.width() - 1) as usize;
        let right = hq.pixels()[right_x * 4..right_x * 4 + 4].to_vec();
        assert_eq!(left, vec![0, 0, 0, 0]);
        assert_eq!(right, vec![0, 200, 0, 255]);

        let eco = decode_fixture("alpha.png", ThumbnailQuality::Economy).unwrap().thumbnail;
        let left = &eco.pixels()[0..2];
        let right_x = (eco.width() - 1) as usize;
        let right = &eco.pixels()[right_x * 2..right_x * 2 + 2];
        assert_eq!(left, &[0xff, 0xff]); // transparent composed over white
        let rv = u16::from_le_bytes([right[0], right[1]]);
        assert!(((rv >> 5) & 63) > 40 && (rv >> 11) < 8);
    }

    #[test]
    fn gif_uses_only_the_first_frame() {
        let out = decode_fixture("anim.gif", ThumbnailQuality::Economy).unwrap().thumbnail;
        let v = u16::from_le_bytes([out.pixels()[0], out.pixels()[1]]);
        let r = (v >> 11) & 31;
        let b = v & 31;
        assert!(r > 20 && b < 5, "first frame must be red");
    }

    #[test]
    fn jpeg_uses_reduced_idct_for_large_sources() {
        for q in [ThumbnailQuality::Economy, ThumbnailQuality::Balanced, ThumbnailQuality::HighQuality] {
            let out = decode_fixture("sample.jpg", q).unwrap();
            assert!(out.scaled, "JPEG should use scaled decode in {q:?}");
            assert!(out.temp_peak < 256 * 1024, "scaled peak too high: {}", out.temp_peak);
        }
    }

    #[test]
    fn streaming_png_is_bounded_and_large_input_still_works() {
        let out = decode_fixture("large.png", ThumbnailQuality::Economy).unwrap();
        assert_eq!((out.thumbnail.width(), out.thumbnail.height()), (32, 16));
        // Budget independent of 1200x600*4 full RGBA (~2.8 MiB): only compressed
        // input (~117 KiB) plus tiny output/row accumulators are needed.
        assert!(out.temp_peak < 200 * 1024, "peak={}", out.temp_peak);
    }

    #[test]
    fn corrupt_bombs_and_unsupported_formats_are_rejected_safely() {
        assert!(matches!(decode_fixture("corrupt.png", ThumbnailQuality::Balanced), Err(DecodeError::Corrupt | DecodeError::Io)));
        assert!(matches!(decode_fixture("corrupt.jpg", ThumbnailQuality::Balanced), Err(DecodeError::Corrupt)));
        assert_eq!(decode_fixture("bomb.png", ThumbnailQuality::Balanced).unwrap_err(), DecodeError::TooLarge);
        let junk = vec![0u8; 1024];
        assert_eq!(decode_bytes(&junk, spec(ThumbnailQuality::Economy), &cancel()).unwrap_err(), DecodeError::Unsupported);
        // Truncated PNG must not panic or allocate insanely.
        let trunc = b"\x89PNG\r\n\x1a\n\x00\x00";
        assert!(decode_bytes(trunc, spec(ThumbnailQuality::Economy), &cancel()).is_err());
        // Minimal thresholds reject oversized dimensions before allocation.
        assert!(decode_bytes(&[0xff, 0xd8, 0xff, 0xd9], spec(ThumbnailQuality::Economy), &cancel()).is_err());
    }

    #[test]
    fn cancellation_flag_prevents_decoding_and_result() {
        let cancelled = Arc::new(AtomicBool::new(true));
        let data = include_bytes!("../../tests/fixtures/sample.jpg");
        assert_eq!(
            decode_bytes(data, spec(ThumbnailQuality::Economy), &cancelled).unwrap_err(),
            DecodeError::Cancelled
        );
    }

    #[test]
    fn file_identity_change_and_deletion_are_detected() {
        use std::os::unix::fs::MetadataExt;
        let base = std::env::temp_dir().join(format!(
            "rfiles-rthumb-decode-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("t").len()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("img.png");
        std::fs::write(&path, include_bytes!("../../tests/fixtures/alpha.png")).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let s = spec(ThumbnailQuality::Balanced);
        let make_key = |meta: &std::fs::Metadata| {
            ThumbKey::new(
                path.clone(),
                meta.dev(),
                meta.ino(),
                meta.len(),
                meta.mtime(),
                meta.mtime_nsec(),
                s,
            )
        };
        let key = make_key(&meta);
        let out = decode_file(&path, &key, s, &cancel()).unwrap();
        assert_eq!((out.thumbnail.width(), out.thumbnail.height()), (64, 32));

        // Modify contents (and size) after key creation -> Changed.
        std::fs::write(&path, include_bytes!("../../tests/fixtures/sample.bmp")).unwrap();
        assert_eq!(decode_file(&path, &key, s, &cancel()).unwrap_err(), DecodeError::Changed);

        // Delete after key creation -> Io/Changed, never panic.
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(decode_file(&path, &key, s, &cancel()), Err(DecodeError::Io | DecodeError::Changed)));
        let _ = std::fs::remove_dir_all(&base);
        let _ = ThumbConfig::default();
    }

    #[test]
    fn extension_filter_and_non_regular_files_are_safe() {
        use std::ffi::OsStr;
        assert!(is_supported_image_name(OsStr::new("photo.JPG")));
        assert!(is_supported_image_name(OsStr::new("a.webp")));
        assert!(!is_supported_image_name(OsStr::new("a.txt")));
        assert!(!is_supported_image_name(OsStr::new("a.svg")));
        // Directory with an image extension is rejected rather than opened.
        let dir = std::env::temp_dir().join(format!("rfiles-rthumb-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta = std::fs::metadata(&dir).unwrap();
        use std::os::unix::fs::MetadataExt;
        let s = spec(ThumbnailQuality::Economy);
        let key = ThumbKey::new(dir.clone(), meta.dev(), meta.ino(), meta.len(), meta.mtime(), meta.mtime_nsec(), s);
        assert!(matches!(decode_file(&dir, &key, s, &cancel()), Err(DecodeError::Io | DecodeError::Unsupported)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
