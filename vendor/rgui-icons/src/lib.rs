//! Small, opt-in RPACK geometry reader. No SVG parser or background worker.
use rgui_core::Color;
use rgui_draw::icon::IconOp;
use std::{
    borrow::Cow,
    fs,
    io::{self, Read},
    ops::Range,
    path::Path,
};

pub const MAGIC: &[u8; 8] = b"RPACK\0\0\0";
pub const HEADER: usize = 32;
pub const INDEX: usize = 16;
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ICONS: usize = 65_535;
pub const MAX_OPS: usize = 4_096;
pub const MAX_EDGES: usize = 8_192;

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

/// Holds a single selected package, not a global cache of installed themes.
pub struct IconPack {
    bytes: Vec<u8>,
    count: usize,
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

    /// Validates the complete package before any icon is exposed.
    pub fn from_bytes(bytes: Vec<u8>) -> io::Result<Self> {
        if bytes.len() < HEADER
            || bytes.len() > MAX_BYTES
            || bytes.get(..8) != Some(MAGIC.as_slice())
            || u16_at(&bytes, 8) != Some(1)
            || u16_at(&bytes, 10) != Some(0)
            || u32_at(&bytes, 12) != Some(bytes.len())
            || u32_at(&bytes, 20) != Some(HEADER)
            || u32_at(&bytes, 28) != Some(0)
        {
            return Err(invalid());
        }
        let count = u32_at(&bytes, 16).ok_or_else(invalid)?;
        let data_start = HEADER
            .checked_add(count.checked_mul(INDEX).ok_or_else(invalid)?)
            .ok_or_else(invalid)?;
        if count > MAX_ICONS || u32_at(&bytes, 24) != Some(data_start) || data_start > bytes.len() {
            return Err(invalid());
        }
        let mut previous: Option<&str> = None;
        for n in 0..count {
            let at = HEADER + n * INDEX;
            let name_at = u32_at(&bytes, at).ok_or_else(invalid)?;
            let name_len = u16_at(&bytes, at + 4).ok_or_else(invalid)?;
            let op_count = u16_at(&bytes, at + 6).ok_or_else(invalid)?;
            let geometry_at = u32_at(&bytes, at + 8).ok_or_else(invalid)?;
            let geometry_len = u32_at(&bytes, at + 12).ok_or_else(invalid)?;
            if name_len == 0
                || name_len > 255
                || op_count == 0
                || op_count > MAX_OPS
                || name_at < data_start
                || geometry_at < data_start
                || geometry_len > 4 * 1024 * 1024
            {
                return Err(invalid());
            }
            let name = bytes
                .get(range(name_at, name_len, bytes.len()).ok_or_else(invalid)?)
                .ok_or_else(invalid)?;
            let name = std::str::from_utf8(name).map_err(|_| invalid())?;
            if name.contains('\0') || previous.is_some_and(|p| name <= p) {
                return Err(invalid());
            }
            previous = Some(name);
            let geometry = bytes
                .get(range(geometry_at, geometry_len, bytes.len()).ok_or_else(invalid)?)
                .ok_or_else(invalid)?;
            validate_geometry(geometry, op_count)?;
        }
        Ok(Self {
            bytes,
            count,
            data_start,
        })
    }

    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn resolve(&self, name: &str) -> Option<Icon<'_>> {
        let mut low = 0;
        let mut high = self.count;
        while low < high {
            let n = low + (high - low) / 2;
            let at = HEADER + n * INDEX;
            let offset = u32_at(&self.bytes, at).unwrap();
            let len = u16_at(&self.bytes, at + 4).unwrap();
            let indexed = std::str::from_utf8(&self.bytes[offset..offset + len]).unwrap();
            match indexed.cmp(name) {
                std::cmp::Ordering::Less => low = n + 1,
                std::cmp::Ordering::Greater => high = n,
                std::cmp::Ordering::Equal => {
                    let start = u32_at(&self.bytes, at + 8)?;
                    let len = u32_at(&self.bytes, at + 12)?;
                    return Some(Icon {
                        geometry: &self.bytes[start..start + len],
                        count: u16_at(&self.bytes, at + 6)?,
                    });
                }
            }
        }
        None
    }
    pub fn bytes_len(&self) -> usize {
        self.bytes.len()
    }
    pub fn data_offset(&self) -> usize {
        self.data_start
    }
}

pub struct Icon<'a> {
    geometry: &'a [u8],
    count: usize,
}

impl<'a> Icon<'a> {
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
            let kind = self.geometry[at];
            let color = Color::rgba(
                self.geometry[at + 1],
                self.geometry[at + 2],
                self.geometry[at + 3],
                self.geometry[at + 4],
            );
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
                    let fill = self.geometry[at] == 1;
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
