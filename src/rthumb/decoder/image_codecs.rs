use super::{
    image_orientation, try_zeroed, validate_dimensions, Budget, DecodeError,
    MAX_SOURCE_DIM,
};
use crate::rthumb::config::ThumbSpec;
use crate::rthumb::format::{Orientation, Thumbnail};
use super::resample::{resample_full, Source, SourceKind};
use std::{
    io::Cursor,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

fn map_image_error(error: image::ImageError) -> DecodeError {
    use image::ImageError;
    match error {
        ImageError::Limits(_) => DecodeError::MemoryLimit,
        ImageError::Unsupported(_) => DecodeError::Unsupported,
        ImageError::IoError(_) => DecodeError::Io,
        _ => DecodeError::Corrupt,
    }
}

// ---------------- BMP / GIF / WebP via image crate ----------------

#[derive(Clone, Copy)]
pub(super) enum ImageKind {
    Bmp,
    Gif,
    WebP,
}

pub(super) fn decode_image_codec(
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
