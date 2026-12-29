//! Small, opt-in RPACK reader. No SVG parser or background worker.
use rgui_core::Color;
use rgui_draw::icon::IconOp;
use std::{
    borrow::Cow,
    collections::BTreeSet,
    fs,
    io::{self, Read},
    ops::Range,
    path::Path,
};

pub const MAGIC: &[u8; 8] = b"RPACK\0\0\0";
pub const VERSION: u16 = 2;
pub const HEADER: usize = 64;
pub const ICON: usize = 36;
pub const ALIAS: usize = 12;
pub const GEOMETRY: usize = 12;
pub const META: usize = 16;
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ICONS: usize = 65_535;
pub const MAX_ALIASES: usize = 65_535;
pub const MAX_GEOMETRIES: usize = 65_535;
pub const MAX_METADATA: usize = 16;
pub const MAX_OPS: usize = 4_096;
pub const MAX_EDGES: usize = 8_192;
pub const MAX_TEXT: usize = 64 * 1024;
pub const MAX_NAME: usize = 255;
const KNOWN_KEYS: [&str; 7] = [
    "author",
    "description",
    "license",
    "license-text",
    "source",
    "tint",
    "title",
];

fn read<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    Some(bytes.get(at..at.checked_add(N)?)?.try_into().ok()?)
}
fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(read(bytes, at)?).into())
}
fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(read(bytes, at)?)).ok()
}
fn float(bytes: &[u8], at: usize) -> Option<f32> {
    let value = f32::from_le_bytes(read(bytes, at)?);
    value.is_finite().then_some(value)
}
fn range(at: usize, len: usize, total: usize) -> Option<Range<usize>> {
    let end = at.checked_add(len)?;
    (end <= total).then_some(at..end)
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid RPACK")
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
fn text<'a>(
    bytes: &'a [u8],
    at: usize,
    len: usize,
    total: usize,
    limit: usize,
) -> io::Result<&'a str> {
    if len == 0 || len > limit || at < HEADER {
        return Err(invalid());
    }
    let value = bytes
        .get(range(at, len, total).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    let value = std::str::from_utf8(value).map_err(|_| invalid())?;
    if value.contains('\0') {
        return Err(invalid());
    }
    Ok(value)
}

/// Holds a single selected package, not a global cache of installed themes.
pub struct IconPack {
    bytes: Vec<u8>,
    count: usize,
    alias_count: usize,
    geometry_count: usize,
    metadata_count: usize,
    data_start: usize,
}

struct Header {
    count: usize,
    alias_count: usize,
    geometry_count: usize,
    metadata_count: usize,
    icon_at: usize,
    alias_at: usize,
    geometry_at: usize,
    metadata_at: usize,
    data_start: usize,
}

impl IconPack {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let mut file = fs::File::open(path)?;
        if file.metadata()?.len() > MAX_BYTES as u64 {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        file.by_ref()
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        Self::from_bytes(bytes)
    }

    /// Validates the complete package, including checksum and ranges, before
    /// exposing any icon or metadata.
    pub fn from_bytes(bytes: Vec<u8>) -> io::Result<Self> {
        let header = validate_header(&bytes)?;
        if u32::from_le_bytes(read(&bytes, 52).ok_or_else(invalid)?) != crc32(&bytes[HEADER..]) {
            return Err(invalid());
        }
        let data_start = header.data_start;

        let mut previous: Option<&str> = None;
        let mut geometries = BTreeSet::new();
        for n in 0..header.count {
            let at = header.icon_at + n * ICON;
            let name_at = u32_at(&bytes, at).ok_or_else(invalid)?;
            let name_len = u16_at(&bytes, at + 4).ok_or_else(invalid)?;
            let op_count = u16_at(&bytes, at + 6).ok_or_else(invalid)?;
            let geometry_index = u32_at(&bytes, at + 8).ok_or_else(invalid)?;
            let size = u16_at(&bytes, at + 12).ok_or_else(invalid)?;
            let scale = u16_at(&bytes, at + 14).ok_or_else(invalid)?;
            let view: Vec<f32> = (0..4)
                .map(|i| float(&bytes, at + 16 + i * 4).ok_or_else(invalid))
                .collect::<io::Result<_>>()?;
            let flags = u32_at(&bytes, at + 32).ok_or_else(invalid)?;
            if name_at < data_start
                || name_len > MAX_NAME
                || op_count == 0
                || op_count > MAX_OPS
                || geometry_index >= header.geometry_count
                || !(1..=4096).contains(&size)
                || !(1..=16).contains(&scale)
                || view[2] <= 0.0
                || view[3] <= 0.0
                || flags != 0
            {
                return Err(invalid());
            }
            let name = text(&bytes, name_at, name_len, bytes.len(), MAX_NAME)?;
            if previous.is_some_and(|p| name <= p) {
                return Err(invalid());
            }
            previous = Some(name);
            let geometry = header.geometry_at + geometry_index * GEOMETRY;
            let geometry_at = u32_at(&bytes, geometry).ok_or_else(invalid)?;
            let geometry_len = u32_at(&bytes, geometry + 4).ok_or_else(invalid)?;
            if u32_at(&bytes, geometry + 8) != Some(0)
                || geometry_at < data_start
                || geometry_len == 0
                || geometry_len > 4 * 1024 * 1024
            {
                return Err(invalid());
            }
            geometries.insert((geometry_at, geometry_len));
            let data = bytes
                .get(range(geometry_at, geometry_len, bytes.len()).ok_or_else(invalid)?)
                .ok_or_else(invalid)?;
            validate_geometry(data, op_count)?;
        }
        // The geometry table is validated even when no icon references an entry.
        if header.geometry_count != geometries.len() {
            return Err(invalid());
        }
        for n in 0..header.geometry_count {
            let at = header.geometry_at + n * GEOMETRY;
            let offset = u32_at(&bytes, at).ok_or_else(invalid)?;
            let len = u32_at(&bytes, at + 4).ok_or_else(invalid)?;
            if u32_at(&bytes, at + 8) != Some(0) || !geometries.contains(&(offset, len)) {
                return Err(invalid());
            }
        }

        let mut previous_alias: Option<&str> = None;
        for n in 0..header.alias_count {
            let at = header.alias_at + n * ALIAS;
            let name_at = u32_at(&bytes, at).ok_or_else(invalid)?;
            let name_len = u16_at(&bytes, at + 4).ok_or_else(invalid)?;
            let target = u32_at(&bytes, at + 8).ok_or_else(invalid)?;
            if name_at < data_start
                || name_len > MAX_NAME
                || target >= header.count
                || u16_at(&bytes, at + 6) != Some(0)
            {
                return Err(invalid());
            }
            let name = text(&bytes, name_at, name_len, bytes.len(), MAX_NAME)?;
            if previous_alias.is_some_and(|p| name <= p) || binary_icon_name(&bytes, &header, name)
            {
                return Err(invalid());
            }
            previous_alias = Some(name);
        }

        let mut previous_key: Option<&str> = None;
        let mut has_title = false;
        let mut has_license = false;
        for n in 0..header.metadata_count {
            let at = header.metadata_at + n * META;
            let key_at = u32_at(&bytes, at).ok_or_else(invalid)?;
            let key_len = u16_at(&bytes, at + 4).ok_or_else(invalid)?;
            let value_len = u16_at(&bytes, at + 6).ok_or_else(invalid)?;
            let value_at = u32_at(&bytes, at + 8).ok_or_else(invalid)?;
            if u32_at(&bytes, at + 12) != Some(0) {
                return Err(invalid());
            }
            let key = text(&bytes, key_at, key_len, bytes.len(), 32)?;
            let value = text(&bytes, value_at, value_len, bytes.len(), MAX_TEXT)?;
            if !KNOWN_KEYS.contains(&key) || previous_key.is_some_and(|p| key <= p) {
                return Err(invalid());
            }
            if key_at < data_start || value_at < data_start {
                return Err(invalid());
            }
            if key == "title" {
                has_title = true;
            }
            if key == "license" {
                has_license = true;
            }
            if key == "tint" && value != "foreground" {
                return Err(invalid());
            }
            previous_key = Some(key);
        }
        if !has_title || !has_license {
            return Err(invalid());
        }

        Ok(Self {
            bytes,
            count: header.count,
            alias_count: header.alias_count,
            geometry_count: header.geometry_count,
            metadata_count: header.metadata_count,
            data_start,
        })
    }

    pub fn len(&self) -> usize {
        self.count
    }
    pub fn alias_count(&self) -> usize {
        self.alias_count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    pub fn metadata(&self) -> impl Iterator<Item = (&str, &str)> {
        (0..self.metadata_count).map(move |n| {
            let at = HEADER
                + self.count * ICON
                + self.alias_count * ALIAS
                + self.geometry_count * GEOMETRY
                + n * META;
            let key_at = u32_at(&self.bytes, at).unwrap();
            let key_len = u16_at(&self.bytes, at + 4).unwrap();
            let value_len = u16_at(&self.bytes, at + 6).unwrap();
            let value_at = u32_at(&self.bytes, at + 8).unwrap();
            (
                std::str::from_utf8(&self.bytes[key_at..key_at + key_len]).unwrap(),
                std::str::from_utf8(&self.bytes[value_at..value_at + value_len]).unwrap(),
            )
        })
    }
    pub fn title(&self) -> &str {
        self.metadata_value("title").unwrap_or("")
    }
    pub fn license(&self) -> &str {
        self.metadata_value("license").unwrap_or("")
    }
    pub fn license_text(&self) -> Option<&str> {
        self.metadata_value("license-text")
    }
    pub fn metadata_value(&self, key: &str) -> Option<&str> {
        self.metadata().find_map(|(k, v)| (k == key).then_some(v))
    }
    /// True when monochrome geometry should inherit the host theme text color.
    pub fn tint(&self) -> bool {
        self.metadata_value("tint") == Some("foreground")
    }

    pub fn resolve(&self, name: &str) -> Option<Icon<'_>> {
        if let Some(index) = binary_icon(&self.bytes, self.count, name) {
            return Some(self.icon(index));
        }
        let alias_at = HEADER + self.count * ICON;
        let mut low = 0;
        let mut high = self.alias_count;
        while low < high {
            let mid = low + (high - low) / 2;
            let at = alias_at + mid * ALIAS;
            let offset = u32_at(&self.bytes, at)?;
            let len = u16_at(&self.bytes, at + 4)?;
            let alias = std::str::from_utf8(&self.bytes[offset..offset + len]).ok()?;
            match alias.cmp(name) {
                std::cmp::Ordering::Less => low = mid + 1,
                std::cmp::Ordering::Greater => high = mid,
                std::cmp::Ordering::Equal => {
                    let target = u32_at(&self.bytes, at + 8)?;
                    return Some(self.icon(target));
                }
            }
        }
        None
    }
    fn icon(&self, index: usize) -> Icon<'_> {
        let at = HEADER + index * ICON;
        let geometry_index = u32_at(&self.bytes, at + 8).unwrap();
        let geometry =
            HEADER + self.count * ICON + self.alias_count * ALIAS + geometry_index * GEOMETRY;
        let start = u32_at(&self.bytes, geometry).unwrap();
        let len = u32_at(&self.bytes, geometry + 4).unwrap();
        Icon {
            geometry: &self.bytes[start..start + len],
            count: u16_at(&self.bytes, at + 6).unwrap(),
            view_box: [
                float(&self.bytes, at + 16).unwrap(),
                float(&self.bytes, at + 20).unwrap(),
                float(&self.bytes, at + 24).unwrap(),
                float(&self.bytes, at + 28).unwrap(),
            ],
            size: u16_at(&self.bytes, at + 12).unwrap() as u16,
            scale: u16_at(&self.bytes, at + 14).unwrap() as u16,
        }
    }
    pub fn bytes_len(&self) -> usize {
        self.bytes.len()
    }
    pub fn data_offset(&self) -> usize {
        self.data_start
    }
}

fn binary_icon(bytes: &[u8], count: usize, name: &str) -> Option<usize> {
    let mut low = 0;
    let mut high = count;
    while low < high {
        let mid = low + (high - low) / 2;
        let at = HEADER + mid * ICON;
        let offset = u32_at(bytes, at)?;
        let len = u16_at(bytes, at + 4)?;
        let indexed = std::str::from_utf8(bytes.get(offset..offset + len)?).ok()?;
        match indexed.cmp(name) {
            std::cmp::Ordering::Less => low = mid + 1,
            std::cmp::Ordering::Greater => high = mid,
            std::cmp::Ordering::Equal => return Some(mid),
        }
    }
    None
}

fn binary_icon_name(bytes: &[u8], header: &Header, name: &str) -> bool {
    binary_icon(bytes, header.count, name).is_some()
}

fn validate_header(bytes: &[u8]) -> io::Result<Header> {
    if bytes.len() < HEADER
        || bytes.len() > MAX_BYTES
        || bytes.get(..8) != Some(MAGIC.as_slice())
        || u16_at(bytes, 8) != Some(VERSION as usize)
        || u16_at(bytes, 10) != Some(0)
        || u32_at(bytes, 12) != Some(bytes.len())
        || u32_at(bytes, 56) != Some(0)
        || u32_at(bytes, 60) != Some(0)
    {
        return Err(invalid());
    }
    let count = u32_at(bytes, 16).ok_or_else(invalid)?;
    let alias_count = u32_at(bytes, 20).ok_or_else(invalid)?;
    let geometry_count = u32_at(bytes, 24).ok_or_else(invalid)?;
    let metadata_count = u32_at(bytes, 28).ok_or_else(invalid)?;
    if count == 0
        || count > MAX_ICONS
        || alias_count > MAX_ALIASES
        || geometry_count == 0
        || geometry_count > MAX_GEOMETRIES
        || metadata_count == 0
        || metadata_count > MAX_METADATA
    {
        return Err(invalid());
    }
    let icon_at = HEADER;
    let alias_at = icon_at
        .checked_add(count.checked_mul(ICON).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    let geometry_at = alias_at
        .checked_add(alias_count.checked_mul(ALIAS).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    let metadata_at = geometry_at
        .checked_add(geometry_count.checked_mul(GEOMETRY).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    let data_start = metadata_at
        .checked_add(metadata_count.checked_mul(META).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    if u32_at(bytes, 32) != Some(icon_at)
        || u32_at(bytes, 36) != Some(alias_at)
        || u32_at(bytes, 40) != Some(geometry_at)
        || u32_at(bytes, 44) != Some(metadata_at)
        || u32_at(bytes, 48) != Some(data_start)
        || data_start > bytes.len()
    {
        return Err(invalid());
    }
    Ok(Header {
        count,
        alias_count,
        geometry_count,
        metadata_count,
        icon_at,
        alias_at,
        geometry_at,
        metadata_at,
        data_start,
    })
}

pub struct Icon<'a> {
    geometry: &'a [u8],
    count: usize,
    view_box: [f32; 4],
    size: u16,
    scale: u16,
}

impl<'a> Icon<'a> {
    pub fn view_box(&self) -> [f32; 4] {
        self.view_box
    }
    pub fn size(&self) -> u16 {
        self.size
    }
    pub fn scale(&self) -> u16 {
        self.scale
    }
    /// Decode once on selection, not on every frame.
    pub fn prepare(&self) -> PreparedIcon<'a> {
        let mut paths = Vec::new();
        let mut at = 0;
        for _ in 0..self.count {
            let kind = self.geometry[at];
            at += 5; // kind + RGBA
            match kind {
                0 => at += 20,
                1 => at += 12,
                2 => {
                    let edges = u16_at(self.geometry, at + 5).unwrap();
                    at += 7;
                    let mut path = Vec::with_capacity(edges);
                    for _ in 0..edges {
                        path.push((
                            float(self.geometry, at).unwrap(),
                            float(self.geometry, at + 4).unwrap(),
                            float(self.geometry, at + 8).unwrap(),
                            float(self.geometry, at + 12).unwrap(),
                        ));
                        at += 16;
                    }
                    paths.push(path);
                }
                _ => unreachable!("validated during open"),
            }
        }
        PreparedIcon {
            geometry: Cow::Borrowed(self.geometry),
            count: self.count,
            paths,
        }
    }

    /// Decodes only this icon and retains its bytes independently of the pack.
    pub fn prepare_owned(&self) -> PreparedIcon<'static> {
        let prepared = self.prepare();
        PreparedIcon {
            geometry: Cow::Owned(self.geometry.to_vec()),
            count: prepared.count,
            paths: prepared.paths,
        }
    }
}

/// Geometry decoded once; visiting it during painting performs no allocation.
pub struct PreparedIcon<'a> {
    geometry: Cow<'a, [u8]>,
    count: usize,
    paths: Vec<Vec<(f32, f32, f32, f32)>>,
}

impl PreparedIcon<'_> {
    pub fn visit(&self, mut draw: impl FnMut(IconOp<'_>)) {
        let bytes = self.geometry.as_ref();
        let mut at = 0;
        let mut path = 0;
        for _ in 0..self.count {
            let kind = bytes[at];
            let color = Color::rgba(bytes[at + 1], bytes[at + 2], bytes[at + 3], bytes[at + 4]);
            at += 5;
            match kind {
                0 => {
                    draw(IconOp::Rect {
                        x: float(bytes, at).unwrap(),
                        y: float(bytes, at + 4).unwrap(),
                        w: float(bytes, at + 8).unwrap(),
                        h: float(bytes, at + 12).unwrap(),
                        r: float(bytes, at + 16).unwrap(),
                        color,
                    });
                    at += 20;
                }
                1 => {
                    draw(IconOp::Circle {
                        x: float(bytes, at).unwrap(),
                        y: float(bytes, at + 4).unwrap(),
                        r: float(bytes, at + 8).unwrap(),
                        color,
                    });
                    at += 12;
                }
                2 => {
                    let fill = bytes[at] == 1;
                    let width = float(bytes, at + 1).unwrap();
                    let edges = u16_at(bytes, at + 5).unwrap();
                    at += 7 + 16 * edges;
                    draw(IconOp::Path {
                        edges: &self.paths[path],
                        fill,
                        width,
                        color,
                    });
                    path += 1;
                }
                _ => unreachable!("validated during open"),
            }
        }
    }
}

fn validate_geometry(bytes: &[u8], count: usize) -> io::Result<()> {
    let mut at = 0;
    for _ in 0..count {
        let kind = *bytes.get(at).ok_or_else(invalid)?;
        at = at.checked_add(5).ok_or_else(invalid)?;
        if at > bytes.len() {
            return Err(invalid());
        }
        let floats = match kind {
            0 => 5,
            1 => 3,
            2 => 1,
            _ => return Err(invalid()),
        };
        let start = if kind == 2 { at + 1 } else { at };
        if kind == 2 && !matches!(bytes.get(at), Some(0 | 1)) {
            return Err(invalid());
        }
        for i in 0..floats {
            float(bytes, start + 4 * i).ok_or_else(invalid)?;
        }
        if kind == 2 {
            let edges = u16_at(bytes, at + 5).ok_or_else(invalid)?;
            if edges == 0 || edges > MAX_EDGES {
                return Err(invalid());
            }
            at = at.checked_add(7 + edges * 16).ok_or_else(invalid)?;
            if at > bytes.len() {
                return Err(invalid());
            }
            for i in 0..edges * 4 {
                float(bytes, at - edges * 16 + i * 4).ok_or_else(invalid)?;
            }
        } else {
            at = at.checked_add(floats * 4).ok_or_else(invalid)?;
            if at > bytes.len() {
                return Err(invalid());
            }
        }
    }
    if at == bytes.len() {
        Ok(())
    } else {
        Err(invalid())
    }
}
