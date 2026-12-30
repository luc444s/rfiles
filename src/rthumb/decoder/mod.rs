//! Bounded, CPU-only image decoding for thumbnails.
//!
//! Supported formats: JPEG, PNG, WebP, BMP and GIF (first frame only).
//! Formats are identified by magic bytes, never executed as active content.
//! JPEG uses reduced-IDCT (scaled) decoding when available; PNG uses a
//! streaming box downsampler for non-interlaced images. All decoders receive
//! strict dimension limits and a bounded temporary-memory budget.

mod image_codecs;
mod jpeg;
mod png;
mod resample;
mod source;

use self::image_codecs::{decode_image_codec, ImageKind};
use self::jpeg::decode_jpeg;
use self::png::decode_png;
use self::source::{read_verified_file, sniff, Kind};
use super::cache::ThumbKey;
use super::config::ThumbSpec;
use super::format::{Orientation, Thumbnail};
use std::{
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

#[cfg(test)]
mod tests;
