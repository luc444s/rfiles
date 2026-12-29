//! Provisional RPACK writer; shares the native SVG -> IconOp callback.
use crate::compile_with;
use rgui_draw::icon::IconOp;
use rgui_icons::{HEADER, INDEX, MAGIC, MAX_BYTES, MAX_EDGES, MAX_ICONS, MAX_OPS};
use std::{collections::BTreeMap, error::Error};

fn put16(out: &mut Vec<u8>, v: usize) -> Result<(), Box<dyn Error>> {
    out.extend(u16::try_from(v)?.to_le_bytes());
    Ok(())
}
fn put32(out: &mut Vec<u8>, v: usize) -> Result<(), Box<dyn Error>> {
    out.extend(u32::try_from(v)?.to_le_bytes());
    Ok(())
}
fn put_float(out: &mut Vec<u8>, v: f32) {
    out.extend(v.to_le_bytes());
}
fn record(out: &mut Vec<u8>, op: IconOp<'_>) {
    let (kind, color) = match op {
        IconOp::Rect { color, .. } => (0, color),
        IconOp::Circle { color, .. } => (1, color),
        IconOp::Path { color, .. } => (2, color),
    };
    out.extend([kind, color.r, color.g, color.b, color.a]);
    match op {
        IconOp::Rect { x, y, w, h, r, .. } => {
            for v in [x, y, w, h, r] {
                put_float(out, v);
            }
        }
        IconOp::Circle { x, y, r, .. } => {
            for v in [x, y, r] {
                put_float(out, v);
            }
        }
        IconOp::Path {
            edges, fill, width, ..
        } => {
            out.push(u8::from(fill));
            put_float(out, width);
            out.extend((edges.len() as u16).to_le_bytes());
            for &(ax, ay, bx, by) in edges {
                for v in [ax, ay, bx, by] {
                    put_float(out, v);
                }
            }
        }
    }
}

/// Compile explicitly selected SVG sources into one version-1 native pack.
/// Not a theme importer; unsupported SVG and missing metadata are errors.
pub fn compile_pack(sources: &[(&str, &str)]) -> Result<Vec<u8>, Box<dyn Error>> {
    if sources.len() > MAX_ICONS {
        return Err("too many icons".into());
    }
    let data_start = HEADER
        .checked_add(sources.len() * INDEX)
        .ok_or("pack size overflow")?;
    let mut out = vec![0; data_start];
    let mut entries = Vec::with_capacity(sources.len());
    let mut dedup = BTreeMap::<Vec<u8>, (usize, usize)>::new();
    let mut compiled = BTreeMap::<&str, (Vec<u8>, usize)>::new();
    let mut previous: Option<&str> = None;
    for &(name, svg) in sources {
        if name.is_empty()
            || name.len() > 255
            || name.contains('\0')
            || previous.is_some_and(|prev| name <= prev)
        {
            return Err("icon names must be nonempty, unique and sorted".into());
        }
        previous = Some(name);
        let name_at = out.len();
        out.extend(name.as_bytes());
        let (bytes, count) = if let Some((bytes, count)) = compiled.get(svg) {
            (bytes.clone(), *count)
        } else {
            let mut bytes = Vec::new();
            let mut oversized = false;
            let count = compile_with(svg, |op| {
                if let IconOp::Path { edges, .. } = op {
                    if edges.len() > MAX_EDGES {
                        oversized = true;
                        return;
                    }
                }
                record(&mut bytes, op);
            })?;
            if oversized {
                return Err("icon exceeds geometry limits".into());
            }
            compiled.insert(svg, (bytes.clone(), count));
            (bytes, count)
        };
        if count > MAX_OPS || bytes.len() > 4 * 1024 * 1024 {
            return Err("icon exceeds geometry limits".into());
        }
        let (geometry_at, geometry_len) = if let Some(&location) = dedup.get(&bytes) {
            location
        } else {
            let location = (out.len(), bytes.len());
            out.extend(&bytes);
            dedup.insert(bytes, location);
            location
        };
        entries.push((name_at, name.len(), count, geometry_at, geometry_len));
        if out.len() > MAX_BYTES {
            return Err("pack exceeds size limit".into());
        }
    }
    let mut header = Vec::with_capacity(HEADER);
    header.extend(MAGIC);
    put16(&mut header, 1)?;
    put16(&mut header, 0)?;
    put32(&mut header, out.len())?;
    put32(&mut header, sources.len())?;
    put32(&mut header, HEADER)?;
    put32(&mut header, data_start)?;
    put32(&mut header, 0)?;
    out[..HEADER].copy_from_slice(&header);
    for (i, (name_at, name_len, count, geometry_at, geometry_len)) in
        entries.into_iter().enumerate()
    {
        let mut entry = Vec::with_capacity(INDEX);
        put32(&mut entry, name_at)?;
        put16(&mut entry, name_len)?;
        put16(&mut entry, count)?;
        put32(&mut entry, geometry_at)?;
        put32(&mut entry, geometry_len)?;
        out[HEADER + i * INDEX..HEADER + (i + 1) * INDEX].copy_from_slice(&entry);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgui_core::Color;

    #[test]
    fn rpack_roundtrip_reuses_native_ops_and_deduplicates() {
        let svg = r##"<svg><rect x="1" y="2" width="3" height="4" fill="#112233"/>
            <path d="M0 0L4 4" fill="none" stroke="#ffffff"/></svg>"##;
        let bytes = compile_pack(&[("a", svg), ("b", svg)]).unwrap();
        let pack = rgui_icons::IconPack::from_bytes(bytes).unwrap();
        assert_eq!(pack.len(), 2);
        assert!(pack.resolve("missing").is_none());
        let icon = pack.resolve("b").unwrap().prepare();
        let mut seen = 0;
        icon.visit(|op| {
            match op {
                IconOp::Rect { x, color, .. } => {
                    assert_eq!(x, 1.0);
                    assert_eq!(color, Color::rgb(17, 34, 51));
                }
                IconOp::Path { edges, .. } => assert_eq!(edges.len(), 1),
                _ => panic!("unexpected op"),
            }
            seen += 1;
        });
        assert_eq!(seen, 2);
        assert!(pack.bytes_len() < 2 * 100 + HEADER + 2 * INDEX);
    }

    #[test]
    fn corrupt_offsets_counts_flags_and_floats_are_rejected() {
        let source = r##"<svg><rect x="1" width="2" height="2" fill="#112233"/></svg>"##;
        let original = compile_pack(&[("rect", source)]).unwrap();
        let mut corrupted = Vec::new();
        let mut bad = original.clone();
        bad[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        bad[8..10].copy_from_slice(&2u16.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        bad[10..12].copy_from_slice(&1u16.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        bad[HEADER + 8..HEADER + 12].copy_from_slice(&u32::MAX.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        let geometry_at =
            u32::from_le_bytes(bad[HEADER + 8..HEADER + 12].try_into().unwrap()) as usize;
        bad[geometry_at + 5..geometry_at + 9].copy_from_slice(&f32::NAN.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        bad.pop();
        corrupted.push(bad);
        for data in corrupted {
            assert!(rgui_icons::IconPack::from_bytes(data).is_err());
        }
    }
}
