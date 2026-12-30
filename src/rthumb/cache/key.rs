use crate::rthumb::format::PixelFormat;
use std::path::PathBuf;

/// Stable identity of a requested thumbnail. It includes the raw original
/// path bytes (never a lossy display string), file identity, size, mtime,
/// resolution and pixel format.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    pub mtime_sec: i64,
    pub mtime_nsec: i64,
    pub max_dim: u32,
    pub format: PixelFormat,
}

impl ThumbKey {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        path: PathBuf,
        dev: u64,
        ino: u64,
        size: u64,
        mtime_sec: i64,
        mtime_nsec: i64,
        spec: crate::rthumb::config::ThumbSpec,
    ) -> Self {
        Self {
            path,
            dev,
            ino,
            size,
            mtime_sec,
            mtime_nsec,
            max_dim: spec.max_dim,
            format: spec.format,
        }
    }

    /// Metadata retained by one key (raw path bytes plus key struct).
    pub fn retained_bytes(&self) -> usize {
        self.path.as_os_str().as_encoded_bytes().len() + std::mem::size_of::<Self>()
    }

    pub fn stable_hash(&self) -> u64 {
        let mut h = Fnv::new(0xcbf29ce484222325);
        h.bytes(self.path.as_os_str().as_encoded_bytes());
        h.bytes(&[0xff]);
        h.u64(self.dev);
        h.u64(self.ino);
        h.u64(self.size);
        h.u64(self.mtime_sec as u64);
        h.u64(self.mtime_nsec as u64);
        h.u64(u64::from(self.max_dim));
        h.u64(self.format as u64 + 1);
        h.finish()
    }

    pub(super) fn disk_name(&self) -> String {
        let mut a = Fnv::new(0x9e3779b97f4a7c15);
        a.bytes(self.path.as_os_str().as_encoded_bytes());
        a.u64(self.dev);
        a.u64(self.ino);
        a.u64(self.size);
        a.u64(self.mtime_sec as u64);
        a.u64(self.mtime_nsec as u64);
        a.u64(u64::from(self.max_dim));
        a.u64(self.format as u64 + 1);
        let mut b = Fnv::new(self.stable_hash() ^ 0xd6e8feb86659fd93);
        b.bytes(self.path.as_os_str().as_encoded_bytes());
        b.u64(self.size);
        b.u64(self.ino);
        format!("{:016x}{:016x}", a.finish(), b.finish())
    }
}

struct Fnv(u64);
impl Fnv {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }
    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }
    fn finish(self) -> u64 {
        self.0
    }
}
