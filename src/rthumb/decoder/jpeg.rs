use super::{
    image_orientation, try_zeroed, validate_dimensions, Budget, DecodeError,
    MAX_SOURCE_DIM,
};
use crate::rthumb::config::ThumbSpec;
use crate::rthumb::format::{fit_dimensions, Orientation, Thumbnail};
use super::resample::{resample_full, Source, SourceKind};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(super) fn decode_jpeg(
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
