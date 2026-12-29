//! Bounded RPACK v2 writer; shares the native SVG -> IconOp compiler.
use crate::{compile_with_color, svg_view_box};
use rgui_core::Color;
use rgui_draw::icon::IconOp;
use rgui_icons::{
    ALIAS, GEOMETRY, HEADER, ICON, MAGIC, MAX_ALIASES, MAX_BYTES, MAX_EDGES, MAX_GEOMETRIES,
    MAX_ICONS, MAX_METADATA, MAX_NAME, MAX_OPS, MAX_TEXT, META, VERSION,
};
use std::{collections::BTreeMap, error::Error};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Debug)]
pub struct PackMetadata {
    pub title: String,
    pub license: String,
    pub license_text: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub source: Option<String>,
    pub size: u16,
    pub scale: u16,
    pub tint: bool,
}

impl PackMetadata {
    pub fn new(title: impl Into<String>, license: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            license: license.into(),
            license_text: String::new(),
            author: None,
            description: None,
            source: None,
            size: 48,
            scale: 1,
            tint: false,
        }
    }
    pub fn license_text(mut self, text: impl Into<String>) -> Self {
        self.license_text = text.into();
        self
    }
    pub fn author(mut self, value: impl Into<String>) -> Self {
        self.author = Some(value.into());
        self
    }
    pub fn source(mut self, value: impl Into<String>) -> Self {
        self.source = Some(value.into());
        self
    }
    fn entries(&self) -> Result<Vec<(&'static str, &str)>> {
        if !(1..=4096).contains(&self.size) || !(1..=16).contains(&self.scale) {
            return Err("invalid icon size or scale".into());
        }
        let mut values = BTreeMap::new();
        values.insert("title", self.title.as_str());
        values.insert("license", self.license.as_str());
        if !self.license_text.is_empty() {
            values.insert("license-text", self.license_text.as_str());
        }
        if self.tint {
            values.insert("tint", "foreground");
        }
        for (key, value) in [
            ("author", self.author.as_deref()),
            ("description", self.description.as_deref()),
            ("source", self.source.as_deref()),
        ] {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                values.insert(key, value);
            }
        }
        if values.len() > MAX_METADATA {
            return Err("too many metadata entries".into());
        }
        for (key, value) in &values {
            if value.is_empty() || value.len() > MAX_TEXT || value.contains('\0') {
                return Err(format!("invalid metadata value: {key}").into());
            }
        }
        Ok(values.into_iter().collect())
    }
}

fn put16(out: &mut Vec<u8>, v: usize) -> Result<()> {
    out.extend(u16::try_from(v)?.to_le_bytes());
    Ok(())
}
fn put32(out: &mut Vec<u8>, v: usize) -> Result<()> {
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

fn bounds(op: IconOp<'_>, extents: &mut Option<[f32; 4]>) {
    let mut include = |x: f32, y: f32| {
        let Some([min_x, min_y, max_x, max_y]) = extents else {
            *extents = Some([x, y, x, y]);
            return;
        };
        *extents = Some([min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y)]);
    };
    match op {
        IconOp::Rect { x, y, w, h, .. } => {
            include(x, y);
            include(x + w, y + h);
        }
        IconOp::Circle { x, y, r, .. } => {
            include(x - r, y - r);
            include(x + r, y + r);
        }
        IconOp::Path { edges, .. } => {
            for &(ax, ay, bx, by) in edges {
                include(ax, ay);
                include(bx, by);
            }
        }
    }
}

struct CompiledIcon {
    bytes: Vec<u8>,
    count: usize,
    view_box: [f32; 4],
}

/// Compile explicitly selected SVG sources into one v2 native pack.
pub fn compile_pack_with(
    sources: &[(&str, &str)],
    aliases: &[(&str, &str)],
    metadata: &PackMetadata,
) -> Result<Vec<u8>> {
    compile_pack_with_color(sources, aliases, metadata, Color::rgb(0, 0, 0))
}

/// Like `compile_pack_with`, with an explicit color for SVG `currentColor`.
pub fn compile_pack_with_color(
    sources: &[(&str, &str)],
    aliases: &[(&str, &str)],
    metadata: &PackMetadata,
    current_color: Color,
) -> Result<Vec<u8>> {
    if sources.is_empty() || sources.len() > MAX_ICONS {
        return Err("invalid icon count".into());
    }
    if aliases.len() > MAX_ALIASES {
        return Err("too many aliases".into());
    }
    let metadata_entries = metadata.entries()?;
    let mut source_by_name = BTreeMap::new();
    let mut previous: Option<&str> = None;
    for &(name, _) in sources {
        if name.is_empty()
            || name.len() > MAX_NAME
            || name.contains('\0')
            || previous.is_some_and(|prev| name <= prev)
        {
            return Err("icon names must be nonempty, unique and sorted".into());
        }
        previous = Some(name);
        source_by_name.insert(name, name);
    }
    let mut alias_targets = BTreeMap::new();
    for &(alias, target) in aliases {
        if alias.is_empty()
            || alias.len() > MAX_NAME
            || alias.contains('\0')
            || !source_by_name.contains_key(target)
            || source_by_name.contains_key(alias)
            || alias_targets.insert(alias, target).is_some()
        {
            return Err("aliases must be unique, safe and target an icon".into());
        }
    }
    let indices: BTreeMap<&str, usize> = sources
        .iter()
        .enumerate()
        .map(|(index, &(name, _))| (name, index))
        .collect();

    let mut compiled = BTreeMap::<&str, CompiledIcon>::new();
    for &(_, svg) in sources {
        if !compiled.contains_key(svg) {
            let mut bytes = Vec::new();
            let mut oversized = false;
            let mut extents = None;
            let count = compile_with_color(svg, current_color, |op| {
                if let IconOp::Path { edges, .. } = op {
                    if edges.len() > MAX_EDGES {
                        oversized = true;
                        return;
                    }
                }
                bounds(op, &mut extents);
                record(&mut bytes, op);
            })?;
            if oversized || count > MAX_OPS || bytes.len() > 4 * 1024 * 1024 {
                return Err("icon exceeds geometry limits".into());
            }
            let view_box = match svg_view_box(svg)? {
                Some(view) => view,
                None => {
                    let [min_x, min_y, max_x, max_y] =
                        extents.ok_or("SVG contains no supported geometry")?;
                    [
                        min_x,
                        min_y,
                        (max_x - min_x).max(1.0),
                        (max_y - min_y).max(1.0),
                    ]
                }
            };
            compiled.insert(
                svg,
                CompiledIcon {
                    bytes,
                    count,
                    view_box,
                },
            );
        }
    }
    let entries: Vec<_> = sources
        .iter()
        .map(|&(name, svg)| {
            (
                name,
                compiled[svg].bytes.as_slice(),
                compiled[svg].count,
                compiled[svg].view_box,
            )
        })
        .collect();

    let mut dedup = BTreeMap::<&[u8], usize>::new();
    let mut geometries = Vec::<&[u8]>::new();
    let mut icons = Vec::with_capacity(entries.len());
    for (name, bytes, count, view) in entries {
        let geometry_index = if let Some(&index) = dedup.get(bytes) {
            index
        } else {
            let index = geometries.len();
            geometries.push(bytes);
            dedup.insert(bytes, index);
            index
        };
        icons.push((name, geometry_index, count, view));
    }
    if geometries.len() > MAX_GEOMETRIES {
        return Err("too many distinct geometries".into());
    }
    let aliases: Vec<(&str, usize)> = alias_targets
        .into_iter()
        .map(|(alias, target)| (alias, indices[target]))
        .collect();

    let icon_at = HEADER;
    let alias_at = icon_at + icons.len() * ICON;
    let geometry_at = alias_at + aliases.len() * ALIAS;
    let metadata_at = geometry_at + geometries.len() * GEOMETRY;
    let data_start = metadata_at + metadata_entries.len() * META;
    let mut payload = Vec::new();
    let base = data_start;

    let mut icon_rows = Vec::with_capacity(icons.len() * ICON);
    for &(name, geometry_index, count, view) in &icons {
        let name_at = base + payload.len();
        payload.extend(name.as_bytes());
        put32(&mut icon_rows, name_at)?;
        put16(&mut icon_rows, name.len())?;
        put16(&mut icon_rows, count)?;
        put32(&mut icon_rows, geometry_index)?;
        put16(&mut icon_rows, metadata.size as usize)?;
        put16(&mut icon_rows, metadata.scale as usize)?;
        for value in view {
            put_float(&mut icon_rows, value);
        }
        put32(&mut icon_rows, 0)?;
    }
    assert_eq!(icon_rows.len(), icons.len() * ICON);

    let mut alias_rows = Vec::with_capacity(aliases.len() * ALIAS);
    for &(alias, target) in &aliases {
        let name_at = base + payload.len();
        payload.extend(alias.as_bytes());
        put32(&mut alias_rows, name_at)?;
        put16(&mut alias_rows, alias.len())?;
        put16(&mut alias_rows, 0)?;
        put32(&mut alias_rows, target)?;
    }
    assert_eq!(alias_rows.len(), aliases.len() * ALIAS);

    let mut metadata_rows = Vec::with_capacity(metadata_entries.len() * META);
    for &(key, value) in &metadata_entries {
        let key_at = base + payload.len();
        payload.extend(key.as_bytes());
        let value_at = base + payload.len();
        payload.extend(value.as_bytes());
        put32(&mut metadata_rows, key_at)?;
        put16(&mut metadata_rows, key.len())?;
        put16(&mut metadata_rows, value.len())?;
        put32(&mut metadata_rows, value_at)?;
        put32(&mut metadata_rows, 0)?;
    }
    assert_eq!(metadata_rows.len(), metadata_entries.len() * META);

    let mut geometry_rows = Vec::with_capacity(geometries.len() * GEOMETRY);
    for &geometry in &geometries {
        let offset = base + payload.len();
        payload.extend(geometry);
        put32(&mut geometry_rows, offset)?;
        put32(&mut geometry_rows, geometry.len())?;
        put32(&mut geometry_rows, 0)?;
    }
    assert_eq!(geometry_rows.len(), geometries.len() * GEOMETRY);
    let total = data_start
        .checked_add(payload.len())
        .ok_or("pack size overflow")?;
    if total > MAX_BYTES {
        return Err("pack exceeds size limit".into());
    }

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(MAGIC);
    put16(&mut out, VERSION as usize)?;
    put16(&mut out, 0)?;
    put32(&mut out, total)?;
    put32(&mut out, icons.len())?;
    put32(&mut out, aliases.len())?;
    put32(&mut out, geometries.len())?;
    put32(&mut out, metadata_entries.len())?;
    put32(&mut out, icon_at)?;
    put32(&mut out, alias_at)?;
    put32(&mut out, geometry_at)?;
    put32(&mut out, metadata_at)?;
    put32(&mut out, data_start)?;
    put32(&mut out, 0)?; // checksum placeholder
    put32(&mut out, 0)?;
    put32(&mut out, 0)?;
    assert_eq!(out.len(), HEADER);
    out.extend_from_slice(&icon_rows);
    out.extend_from_slice(&alias_rows);
    out.extend_from_slice(&geometry_rows);
    out.extend_from_slice(&metadata_rows);
    assert_eq!(out.len(), data_start);
    out.extend_from_slice(&payload);
    assert_eq!(out.len(), total);
    let checksum = crc32(&out[HEADER..]);
    out[52..56].copy_from_slice(&checksum.to_le_bytes());
    Ok(out)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

/// Geometry-only convenience API with explicit placeholder metadata.
pub fn compile_pack(sources: &[(&str, &str)]) -> Result<Vec<u8>> {
    compile_pack_with(sources, &[], &PackMetadata::new("Untitled", "Unspecified"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgui_core::Color;

    #[test]
    fn rpack_roundtrip_uses_metadata_viewbox_aliases_and_dedup() {
        let svg = r##"<svg viewBox="0 0 24 24"><rect x="1" y="2" width="3" height="4" fill="#112233"/>
            <path d="M0 0L4 4" fill="none" stroke="#ffffff"/></svg>"##;
        let mut metadata = PackMetadata::new("Demo", "CC0-1.0")
            .license_text("License body")
            .author("Example")
            .source("fixture");
        metadata.tint = true;
        let bytes =
            compile_pack_with(&[("a", svg), ("b", svg)], &[("alias", "b")], &metadata).unwrap();
        let pack = rgui_icons::IconPack::from_bytes(bytes).unwrap();
        assert_eq!(pack.len(), 2);
        assert_eq!(pack.alias_count(), 1);
        assert_eq!(pack.title(), "Demo");
        assert_eq!(pack.license(), "CC0-1.0");
        assert_eq!(pack.license_text(), Some("License body"));
        assert!(pack.tint());
        assert!(pack.resolve("missing").is_none());
        let resolved = pack.resolve("a").unwrap();
        assert_eq!(resolved.view_box(), [0.0, 0.0, 24.0, 24.0]);
        assert_eq!((resolved.size(), resolved.scale()), (48, 1));
        let icon = pack.resolve("alias").unwrap().prepare();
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
        assert!(pack.bytes_len() < 500);
    }

    #[test]
    fn corrupt_offsets_counts_checksum_and_floats_are_rejected() {
        let source = r##"<svg><rect x="1" width="2" height="2" fill="#112233"/></svg>"##;
        let original = compile_pack(&[("rect", source)]).unwrap();
        let mut corrupted = Vec::new();
        let mut bad = original.clone();
        bad[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        bad[8..10].copy_from_slice(&99u16.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        bad[10..12].copy_from_slice(&1u16.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        bad[HEADER + 8..HEADER + 12].copy_from_slice(&u32::MAX.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        let geometry_table = u32::from_le_bytes(bad[40..44].try_into().unwrap()) as usize;
        let geometry_at =
            u32::from_le_bytes(bad[geometry_table..geometry_table + 4].try_into().unwrap())
                as usize;
        bad[geometry_at + 5..geometry_at + 9].copy_from_slice(&f32::NAN.to_le_bytes());
        corrupted.push(bad);
        let mut bad = original.clone();
        bad.pop();
        corrupted.push(bad);
        let mut bad = original.clone();
        bad[52] ^= 1;
        corrupted.push(bad);
        for data in corrupted {
            assert!(rgui_icons::IconPack::from_bytes(data).is_err());
        }
    }

    #[test]
    fn derives_viewbox_from_geometry_and_rejects_bad_aliases() {
        let source = r##"<svg><rect x="2" y="3" width="10" height="5" fill="#112233"/></svg>"##;
        let pack = rgui_icons::IconPack::from_bytes(
            compile_pack_with(&[("rect", source)], &[], &PackMetadata::new("Demo", "MIT")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            pack.resolve("rect").unwrap().view_box(),
            [2.0, 3.0, 10.0, 5.0]
        );
        assert!(compile_pack_with(
            &[("rect", source)],
            &[("rect", "rect")],
            &PackMetadata::new("Demo", "MIT"),
        )
        .is_err());
        assert!(compile_pack_with(
            &[("rect", source)],
            &[("other", "rect")],
            &PackMetadata::new("", "MIT"),
        )
        .is_err());
    }
}
