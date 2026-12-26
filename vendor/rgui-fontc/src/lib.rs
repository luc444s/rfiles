//! Build-time only font compiler. The runtime has no dependency on this crate.
use std::{collections::BTreeSet, error::Error};

pub struct Options {
    pub sizes: Vec<u16>,
    pub chars: BTreeSet<char>,
    pub alpha: u8,
    pub replacement: char,
    pub kerning: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            sizes: vec![14],
            chars: charset("latin").unwrap(),
            alpha: 4,
            replacement: '?',
            kerning: false,
        }
    }
}
pub fn charset(name: &str) -> Result<BTreeSet<char>, String> {
    let mut set = BTreeSet::new();
    let ranges: &[(u32, u32)] = match name {
        "ascii" => &[(0x20, 0x7e)],
        "latin" => &[
            (0x20, 0x7e),
            (0xa0, 0xff),
            (0x100, 0x17f),
            (0x180, 0x24f),
            (0x2000, 0x206f),
            (0x20a0, 0x20cf),
        ],
        "latin1" => &[(0x20, 0x7e), (0xa0, 0xff)],
        _ => return Err(format!("unknown charset: {name}")),
    };
    for &(a, b) in ranges {
        add_range(&mut set, a, b)?;
    }
    Ok(set)
}
pub fn add_range(set: &mut BTreeSet<char>, a: u32, b: u32) -> Result<(), String> {
    if a > b || b > 0x10ffff {
        return Err("invalid Unicode range".into());
    }
    for n in a..=b {
        if let Some(c) = char::from_u32(n) {
            set.insert(c);
        }
    }
    Ok(())
}
fn put16(b: &mut Vec<u8>, n: u16) {
    b.extend(n.to_le_bytes());
}
fn put32(b: &mut Vec<u8>, n: u32) {
    b.extend(n.to_le_bytes());
}
fn fixed(v: f32) -> Result<i16, Box<dyn Error>> {
    let v = (v * 64.0).round();
    if !v.is_finite() || v < i16::MIN as f32 || v > i16::MAX as f32 {
        return Err("metric exceeds signed 26.6 range".into());
    }
    Ok(v as i16)
}
fn offset(n: usize) -> Result<u32, Box<dyn Error>> {
    Ok(u32::try_from(n)?)
}

/// Deterministic for a given fontdue version, source font and options.
pub fn compile(input: &[u8], options: &Options) -> Result<Vec<u8>, Box<dyn Error>> {
    if input.len() < 4
        || (&input[..4] != b"\x00\x01\x00\x00" && &input[..4] != b"true" && &input[..4] != b"OTTO")
    {
        return Err("unsupported font container (expected TTF or supported OTF outlines)".into());
    }
    let font = fontdue::Font::from_bytes(input, fontdue::FontSettings::default())
        .map_err(|_| "unsupported outlines or malformed font (CFF OTF may not be supported)")?;
    if !matches!(options.alpha, 1 | 4 | 8) || options.sizes.is_empty() {
        return Err("invalid sizes or alpha".into());
    }
    let mut sizes = options.sizes.clone();
    sizes.sort_unstable();
    sizes.dedup();
    if sizes[0] == 0 || sizes.len() > u32::MAX as usize {
        return Err("invalid pixel size".into());
    }
    let mut chars = options.chars.clone();
    chars.insert(options.replacement);
    chars.retain(|c| font.lookup_glyph_index(*c) != 0);
    if !chars.contains(&options.replacement) {
        return Err("replacement glyph absent from source font".into());
    }
    let mut out = vec![0; 24 + sizes.len() * 36];
    out[..8].copy_from_slice(b"RGFONT\0\0");
    out[12..16].copy_from_slice(&offset(sizes.len())?.to_le_bytes());
    for (index, size) in sizes.into_iter().enumerate() {
        let px = size as f32;
        let metrics = font
            .horizontal_line_metrics(px)
            .ok_or("font lacks horizontal metrics")?;
        let record = 24 + index * 36;
        out[record..record + 2].copy_from_slice(&size.to_le_bytes());
        out[record + 2] = options.alpha;
        if !metrics.descent.is_finite()
            || metrics.descent < i16::MIN as f32
            || metrics.descent > i16::MAX as f32
            || !metrics.ascent.is_finite()
            || metrics.ascent < i16::MIN as f32
            || metrics.ascent > i16::MAX as f32
        {
            return Err("line metrics out of range".into());
        }
        out[record + 8..record + 10]
            .copy_from_slice(&(metrics.descent.round() as i16).to_le_bytes());
        let height = metrics.new_line_size.round().max(1.0);
        if height > i16::MAX as f32 {
            return Err("line height too large".into());
        }
        out[record + 10..record + 12].copy_from_slice(&(height as i16).to_le_bytes());
        out[record + 12..record + 14]
            .copy_from_slice(&(metrics.ascent.round() as i16).to_le_bytes());
        out[record + 16..record + 20].copy_from_slice(&offset(chars.len())?.to_le_bytes());
        out[record + 32..record + 36].copy_from_slice(&(options.replacement as u32).to_le_bytes());
        let glyph_offset = offset(out.len())?;
        out.resize(
            out.len()
                .checked_add(chars.len().checked_mul(24).ok_or("too many glyphs")?)
                .ok_or("file too large")?,
            0,
        );
        out[record + 24..record + 28].copy_from_slice(&glyph_offset.to_le_bytes());
        let mut bitmaps = Vec::new();
        for (i, &c) in chars.iter().enumerate() {
            let (m, pixels) = font.rasterize(c, px);
            let p = glyph_offset as usize + i * 24;
            out[p..p + 4].copy_from_slice(&(c as u32).to_le_bytes());
            out[p + 4..p + 8].copy_from_slice(&offset(bitmaps.len())?.to_le_bytes());
            out[p + 8..p + 10].copy_from_slice(&u16::try_from(m.width)?.to_le_bytes());
            out[p + 10..p + 12].copy_from_slice(&u16::try_from(m.height)?.to_le_bytes());
            out[p + 12..p + 14].copy_from_slice(&i16::try_from(m.xmin)?.to_le_bytes());
            out[p + 14..p + 16]
                .copy_from_slice(&i16::try_from(m.ymin + m.height as i32)?.to_le_bytes());
            out[p + 16..p + 18].copy_from_slice(&fixed(m.advance_width)?.to_le_bytes());
            match options.alpha {
                8 => bitmaps.extend(pixels),
                4 => {
                    for pair in pixels.chunks(2) {
                        let a = ((u16::from(pair[0]) * 15 + 127) / 255) as u8;
                        let b = pair
                            .get(1)
                            .map_or(0, |v| ((u16::from(*v) * 15 + 127) / 255) as u8);
                        bitmaps.push((a << 4) | b);
                    }
                }
                _ => {
                    for chunk in pixels.chunks(8) {
                        let mut byte = 0u8;
                        for (bit, v) in chunk.iter().enumerate() {
                            if *v >= 128 {
                                byte |= 0x80 >> bit;
                            }
                        }
                        bitmaps.push(byte);
                    }
                }
            }
        }
        let kern_offset = offset(out.len())?;
        out[record + 28..record + 32].copy_from_slice(&kern_offset.to_le_bytes());
        if options.kerning {
            for &left in &chars {
                for &right in &chars {
                    if let Some(value) = font.horizontal_kern(left, right, px) {
                        let amount = fixed(value)?;
                        if amount != 0 {
                            put32(&mut out, left as u32);
                            put32(&mut out, right as u32);
                            put16(&mut out, amount as u16);
                            put16(&mut out, 0);
                        }
                    }
                }
            }
        }
        let count = (out.len() - kern_offset as usize) / 12;
        out[record + 20..record + 24].copy_from_slice(&offset(count)?.to_le_bytes());
        let bitmap_offset = offset(out.len())?;
        out[record + 4..record + 8].copy_from_slice(&bitmap_offset.to_le_bytes());
        out.extend(bitmaps);
    }
    let len = offset(out.len())?;
    out[16..20].copy_from_slice(&len.to_le_bytes());
    Ok(out)
}
