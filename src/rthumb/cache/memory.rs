use super::key::ThumbKey;
use crate::rthumb::format::Thumbnail;
use std::collections::HashMap;

const CACHE_ENTRY_OVERHEAD: usize = 96;
const CACHE_INDEX_OVERHEAD: usize = 64;

pub(super) struct CacheEntry {
    key: ThumbKey,
    thumbnail: Thumbnail,
    last_used: u64,
    cost: usize,
}

/// Byte-bounded LRU cache. Cost includes pixel buffer capacity, metadata,
/// keys and index entries. It never retains a second pixel copy.
pub struct ThumbCache {
    pub(super) entries: Vec<CacheEntry>,
    index: HashMap<ThumbKey, usize>,
    bytes: usize,
    budget: usize,
    tick: u64,
    evictions: u64,
    hits: u64,
    misses: u64,
}

impl ThumbCache {
    pub fn new(budget: usize) -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
            bytes: 0,
            budget,
            tick: 0,
            evictions: 0,
            hits: 0,
            misses: 0,
        }
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }

    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
        if budget == 0 {
            self.clear_and_shrink();
            return;
        }
        self.evict_to_budget();
        self.shrink_spare_capacity();
    }

    fn evict_to_budget(&mut self) {
        while self.bytes > self.budget {
            let Some((index, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_used)
            else {
                self.bytes = 0;
                break;
            };
            self.remove_at(index);
            self.evictions += 1;
        }
    }

    fn shrink_spare_capacity(&mut self) {
        if self.entries.is_empty() {
            self.entries = Vec::new();
            self.index = HashMap::new();
            self.bytes = 0;
            return;
        }
        if self.entries.capacity() > self.entries.len().saturating_mul(2) {
            self.entries.shrink_to_fit();
        }
        if self.index.capacity() > self.index.len().saturating_mul(2) {
            self.index.shrink_to_fit();
        }
    }

    fn remove_at(&mut self, index: usize) {
        let removed = self.entries.swap_remove(index);
        self.bytes = self.bytes.saturating_sub(removed.cost);
        self.index.remove(&removed.key);
        if index < self.entries.len() {
            let moved_key = self.entries[index].key.clone();
            self.index.insert(moved_key, index);
        }
    }

    pub fn contains(&self, key: &ThumbKey) -> bool {
        self.index.contains_key(key)
    }

    /// Returns a borrowed thumbnail and refreshes its LRU position. No pixel
    /// data is cloned; the renderer reads directly from the cache entry.
    pub fn get(&mut self, key: &ThumbKey) -> Option<&Thumbnail> {
        let Some(&index) = self.index.get(key) else {
            self.misses += 1;
            return None;
        };
        self.hits += 1;
        self.tick = self.tick.wrapping_add(1);
        self.entries[index].last_used = self.tick;
        Some(&self.entries[index].thumbnail)
    }

    /// Insert moving ownership of `thumbnail` into the cache. Returns false if
    /// the single entry exceeds the whole budget (the thumbnail is dropped).
    pub fn insert(&mut self, key: ThumbKey, thumbnail: Thumbnail) -> bool {
        if self.budget == 0 {
            return false;
        }
        let cost = thumbnail
            .retained_bytes()
            .saturating_add(key.retained_bytes())
            .saturating_add(CACHE_ENTRY_OVERHEAD)
            .saturating_add(CACHE_INDEX_OVERHEAD);
        if cost > self.budget {
            return false;
        }
        if let Some(&index) = self.index.get(&key) {
            let old = self.entries[index].cost;
            self.bytes = self.bytes.saturating_sub(old);
            self.entries[index].cost = cost;
            self.entries[index].thumbnail = thumbnail;
            self.tick = self.tick.wrapping_add(1);
            self.entries[index].last_used = self.tick;
            self.bytes = self.bytes.saturating_add(cost);
            self.evict_to_budget();
            return self.index.contains_key(&key);
        }
        while self.bytes.saturating_add(cost) > self.budget {
            let Some((index, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_used)
            else {
                break;
            };
            self.remove_at(index);
            self.evictions += 1;
        }
        self.tick = self.tick.wrapping_add(1);
        let index = self.entries.len();
        self.index.insert(key.clone(), index);
        self.entries.push(CacheEntry {
            key,
            thumbnail,
            last_used: self.tick,
            cost,
        });
        self.bytes = self.bytes.saturating_add(cost);
        true
    }

    /// Drop every entry and release backing allocations when thumbnails are
    /// disabled or the quality mode changes.
    pub fn clear_and_shrink(&mut self) {
        self.entries = Vec::new();
        self.index = HashMap::new();
        self.bytes = 0;
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
        self.bytes = 0;
        self.shrink_spare_capacity();
    }
}
