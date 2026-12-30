//! Bounded LRU memory cache, thumbnail identity keys, and optional on-disk cache.

mod disk;
mod disk_fs;
mod key;
mod memory;
#[cfg(test)]
mod tests;

pub use disk::DiskCache;
pub use key::ThumbKey;
pub use memory::ThumbCache;
