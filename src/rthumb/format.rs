//! Thumbnail pixel formats, dimensions and bounded ownership representation.
pub use rgui_draw::PixelFormat;

/// One decoded thumbnail. Pixel data is owned exactly once and moved from the
/// worker result into the cache; the renderer only borrows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    width: u32,
    height: u32,
    format: PixelFormat,
    pub(super) pixels: Vec<u8>,
}

impl Thumbnail {
    pub fn new(width: u32, height: u32, format: PixelFormat) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(format.bytes_per_pixel())?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(bytes).ok()?;
        pixels.resize(bytes, 0);
        Some(Self {
            width,
            height,
            format,
            pixels,
        })
    }

    pub fn from_pixels(
        width: u32,
        height: u32,
        format: PixelFormat,
        pixels: Vec<u8>,
    ) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(format.bytes_per_pixel())?;
        (pixels.len() == bytes).then_some(Self {
            width,
            height,
            format,
            pixels,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn format(&self) -> PixelFormat {
        self.format
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn pixel_bytes(&self) -> usize {
        self.pixels.capacity().max(self.pixels.len())
    }

    /// Memory retained by the thumbnail itself: pixel allocation capacity plus
    /// the fixed struct header. Cache keys and LRU metadata are accounted by
    /// the cache separately.
    pub fn retained_bytes(&self) -> usize {
        self.pixel_bytes() + std::mem::size_of::<Self>()
    }

    pub fn shrink_to_fit(&mut self) {
        self.pixels.shrink_to_fit();
    }
}

/// Fit `width x height` inside a square `max_dim` box preserving aspect ratio.
/// Never upscale. Returns `(0, 0)` only for zero-sized input or box.
pub fn fit_dimensions(width: u32, height: u32, max_dim: u32) -> (u32, u32) {
    if width == 0 || height == 0 || max_dim == 0 {
        return (0, 0);
    }
    let long = width.max(height);
    if long <= max_dim {
        return (width, height);
    }
    let scale = max_dim as u64;
    let w = width as u64;
    let h = height as u64;
    if width >= height {
        let out_w = max_dim;
        let out_h = ((h * scale + w / 2) / w).max(1) as u32;
        (out_w, out_h)
    } else {
        let out_h = max_dim;
        let out_w = ((w * scale + h / 2) / h).max(1) as u32;
        (out_w, out_h)
    }
}

/// EXIF orientation, normalised to the 1..=8 codes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Normal,
    FlipH,
    Rotate180,
    FlipV,
    Transpose,
    Rotate90,
    Transverse,
    Rotate270,
}

impl Orientation {
    pub fn from_exif(value: u8) -> Self {
        match value {
            2 => Self::FlipH,
            3 => Self::Rotate180,
            4 => Self::FlipV,
            5 => Self::Transpose,
            6 => Self::Rotate90,
            7 => Self::Transverse,
            8 => Self::Rotate270,
            _ => Self::Normal,
        }
    }

    pub fn swaps_axes(self) -> bool {
        matches!(
            self,
            Self::Transpose | Self::Rotate90 | Self::Transverse | Self::Rotate270
        )
    }

    /// Continuous inverse mapping from destination coordinates to source
    /// coordinates. `dst` dimensions already reflect any axis swap.
    pub fn source_point(
        self,
        x: f64,
        y: f64,
        src_w: f64,
        src_h: f64,
    ) -> (f64, f64) {
        match self {
            Self::Normal => (x, y),
            Self::FlipH => (src_w - x, y),
            Self::Rotate180 => (src_w - x, src_h - y),
            Self::FlipV => (x, src_h - y),
            Self::Transpose => (y, x),
            Self::Rotate90 => (y, src_h - x),
            Self::Transverse => (src_w - y, src_h - x),
            Self::Rotate270 => (src_w - y, x),
        }
    }
}

/// Apply an EXIF orientation to RGBA pixels (small thumbnails only). Used by
/// callers that already hold the final output buffer.
pub fn orient_thumbnail(src: Thumbnail, orientation: Orientation) -> Option<Thumbnail> {
    if orientation == Orientation::Normal {
        return Some(src);
    }
    let (w, h) = (src.width, src.height);
    let (out_w, out_h) = if orientation.swaps_axes() { (h, w) } else { (w, h) };
    let bpp = src.format.bytes_per_pixel();
    let mut out = Thumbnail::new(out_w, out_h, src.format)?;
    for dy in 0..out_h {
        for dx in 0..out_w {
            // Sample source centre of the destination pixel.
            let (sx, sy) = orientation.source_point(
                dx as f64 + 0.5,
                dy as f64 + 0.5,
                w as f64,
                h as f64,
            );
            let sx = (sx.floor() as i64).clamp(0, w as i64 - 1) as usize;
            let sy = (sy.floor() as i64).clamp(0, h as i64 - 1) as usize;
            let si = (sy * w as usize + sx) * bpp;
            let di = (dy as usize * out_w as usize + dx as usize) * bpp;
            out.pixels[di..di + bpp].copy_from_slice(&src.pixels[si..si + bpp]);
        }
    }
    Some(out)
}

pub fn pack_rgb565(r: u8, g: u8, b: u8) -> [u8; 2] {
    let v = (u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3);
    v.to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_preserves_aspect_and_never_upscales() {
        assert_eq!(fit_dimensions(4000, 3000, 128), (128, 96));
        assert_eq!(fit_dimensions(3000, 4000, 128), (96, 128));
        assert_eq!(fit_dimensions(32, 64, 128), (32, 64));
        assert_eq!(fit_dimensions(1, 10000, 32), (1, 32));
        assert_eq!(fit_dimensions(u32::MAX, u32::MAX, 256), (256, 256));
        assert_eq!(fit_dimensions(0, 10, 32), (0, 0));
    }

    #[test]
    fn exif_orientations_swap_and_map_axes() {
        for o in [Orientation::Transpose, Orientation::Rotate90, Orientation::Transverse, Orientation::Rotate270] {
            assert!(o.swaps_axes());
        }
        // 2x1 source: left red, right blue. Rotate90 yields 1x2, red on top.
        let mut src = Thumbnail::new(2, 1, PixelFormat::Rgba8888).unwrap();
        src.pixels.copy_from_slice(&[255, 0, 0, 255, 0, 0, 255, 255]);
        let out = orient_thumbnail(src, Orientation::Rotate90).unwrap();
        assert_eq!((out.width(), out.height()), (1, 2));
        assert_eq!(&out.pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&out.pixels[4..8], &[0, 0, 255, 255]);
    }

    #[test]
    fn rgb565_packing_matches_spec() {
        assert_eq!(pack_rgb565(255, 0, 0), [0x00, 0xf8]);
        assert_eq!(pack_rgb565(0, 255, 0), [0xe0, 0x07]);
        assert_eq!(pack_rgb565(0, 0, 255), [0x1f, 0x00]);
    }

    #[test]
    fn retained_bytes_counts_capacity_and_header() {
        let t = Thumbnail::new(32, 32, PixelFormat::Rgb565).unwrap();
        assert!(t.retained_bytes() >= 32 * 32 * 2 + std::mem::size_of::<Thumbnail>());
    }
}
