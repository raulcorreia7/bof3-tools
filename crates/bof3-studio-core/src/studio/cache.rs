//! Bounded byte-budgeted LRU asset cache with hit/miss/eviction metrics.
//!
//! Caches decoded textures/sprites, PBR maps, 3D area meshes, and resampled PCM clips without
//! unbounded memory growth, supporting explicit invalidation on edits or `dev/` overlay sync.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Default byte budget for Studio's decoded asset cache (64 MiB).
pub const DEFAULT_CACHE_BUDGET_BYTES: usize = 64 * 1024 * 1024;

/// Logical cache category used for selective invalidation and telemetry.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CacheBucket {
    Texture,
    Pbr,
    AreaMesh,
    AudioPcm,
}

/// Unique key identifying one cached decoded asset.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CacheKey {
    pub bucket: CacheBucket,
    pub path: String,
}

impl CacheKey {
    pub fn new(bucket: CacheBucket, path: impl Into<String>) -> Self {
        Self { bucket, path: path.into() }
    }
}

/// Snapshot of cache hit, miss, eviction, invalidation, and budget statistics.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize)]
pub struct CacheMetrics {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub invalidations: u64,
    pub used_bytes: usize,
    pub max_bytes: usize,
    pub entry_count: usize,
}

impl CacheMetrics {
    /// Returns the cache hit ratio in `0.0..=1.0`, or `0.0` if no lookups occurred.
    pub fn hit_rate(&self) -> f64 {
        let total = self.hits.saturating_add(self.misses);
        if total == 0 { 0.0 } else { self.hits as f64 / total as f64 }
    }
}

struct CacheEntry<V> {
    value: V,
    bytes: usize,
    stamp: u64,
}

/// Bounded byte-budgeted LRU cache using monotonic access stamps for O(1) amortized eviction.
pub struct StudioAssetCache<V = Arc<Vec<u8>>> {
    max_bytes: usize,
    used_bytes: usize,
    stamp: u64,
    hits: u64,
    misses: u64,
    evictions: u64,
    invalidations: u64,
    entries: HashMap<CacheKey, CacheEntry<V>>,
    lru_queue: VecDeque<(CacheKey, u64)>,
}

impl<V: Clone> Default for StudioAssetCache<V> {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_BUDGET_BYTES)
    }
}

impl<V: Clone> StudioAssetCache<V> {
    pub fn new(max_bytes: usize) -> Self {
        Self { max_bytes, used_bytes: 0, stamp: 0, hits: 0, misses: 0, evictions: 0, invalidations: 0, entries: HashMap::new(), lru_queue: VecDeque::new() }
    }

    /// Looks up `key`, promoting it to most-recently-used on hit.
    pub fn get(&mut self, key: &CacheKey) -> Option<V> {
        let Some(entry) = self.entries.get_mut(key) else {
            self.misses = self.misses.saturating_add(1);
            return None;
        };
        self.stamp = self.stamp.saturating_add(1);
        entry.stamp = self.stamp;
        let value = entry.value.clone();
        self.lru_queue.push_back((key.clone(), self.stamp));
        self.hits = self.hits.saturating_add(1);
        self.compact_queue_if_needed();
        Some(value)
    }

    /// Inserts `value` accounting for `byte_size`, evicting least-recently-used entries until
    /// within the byte budget. Entries larger than `max_bytes` are not stored.
    pub fn insert(&mut self, key: CacheKey, value: V, byte_size: usize) -> bool {
        if self.max_bytes == 0 || byte_size > self.max_bytes {
            self.invalidate_key(&key);
            return false;
        }
        if let Some(prev) = self.entries.remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(prev.bytes);
        }
        while self.used_bytes.saturating_add(byte_size) > self.max_bytes {
            if !self.evict_one() {
                break;
            }
        }
        self.stamp = self.stamp.saturating_add(1);
        let stamp = self.stamp;
        self.entries.insert(key.clone(), CacheEntry { value, bytes: byte_size, stamp });
        self.lru_queue.push_back((key, stamp));
        self.used_bytes = self.used_bytes.saturating_add(byte_size);
        self.compact_queue_if_needed();
        true
    }

    /// Removes one key if present and returns whether it existed.
    pub fn invalidate_key(&mut self, key: &CacheKey) -> bool {
        if let Some(removed) = self.entries.remove(key) {
            self.used_bytes = self.used_bytes.saturating_sub(removed.bytes);
            self.invalidations = self.invalidations.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Invalidates all cached entries matching `path` across every bucket.
    pub fn invalidate_path(&mut self, path: &str) -> usize {
        let keys: Vec<CacheKey> = self.entries.keys().filter(|k| k.path == path).cloned().collect();
        let mut count = 0usize;
        for key in keys {
            if self.invalidate_key(&key) {
                count += 1;
            }
        }
        count
    }

    /// Invalidates all cached entries belonging to `bucket`.
    pub fn invalidate_bucket(&mut self, bucket: CacheBucket) -> usize {
        let keys: Vec<CacheKey> = self.entries.keys().filter(|k| k.bucket == bucket).cloned().collect();
        let mut count = 0usize;
        for key in keys {
            if self.invalidate_key(&key) {
                count += 1;
            }
        }
        count
    }

    /// Clears all entries while preserving cumulative hit/miss/eviction telemetry.
    pub fn clear(&mut self) {
        let count = self.entries.len() as u64;
        self.entries.clear();
        self.lru_queue.clear();
        self.used_bytes = 0;
        self.invalidations = self.invalidations.saturating_add(count);
    }

    /// Returns a point-in-time telemetry snapshot.
    pub fn metrics(&self) -> CacheMetrics {
        CacheMetrics {
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
            invalidations: self.invalidations,
            used_bytes: self.used_bytes,
            max_bytes: self.max_bytes,
            entry_count: self.entries.len(),
        }
    }

    fn evict_one(&mut self) -> bool {
        while let Some((key, stamp)) = self.lru_queue.pop_front() {
            if let Some(entry) = self.entries.get(&key)
                && entry.stamp == stamp
            {
                let removed = self.entries.remove(&key).expect("present");
                self.used_bytes = self.used_bytes.saturating_sub(removed.bytes);
                self.evictions = self.evictions.saturating_add(1);
                return true;
            }
        }
        false
    }

    fn compact_queue_if_needed(&mut self) {
        let threshold = self.entries.len().saturating_mul(4).max(64);
        if self.lru_queue.len() > threshold {
            self.lru_queue.retain(|(key, stamp)| self.entries.get(key).is_some_and(|e| e.stamp == *stamp));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_evicts_oldest_tracks_hit_rate_and_invalidates_paths() {
        let mut cache = StudioAssetCache::new(100);
        let a = CacheKey::new(CacheBucket::Texture, "textures/a.png");
        let b = CacheKey::new(CacheBucket::Texture, "textures/b.png");
        let c = CacheKey::new(CacheBucket::Pbr, "textures/a.png");

        assert!(cache.get(&a).is_none());
        assert!(cache.insert(a.clone(), Arc::new(vec![1u8; 40]), 40));
        assert!(cache.insert(b.clone(), Arc::new(vec![2u8; 40]), 40));
        // Touch `a` so `b` becomes least-recently-used.
        assert!(cache.get(&a).is_some());
        assert!(cache.insert(c.clone(), Arc::new(vec![3u8; 40]), 40));

        // `b` must have been evicted to stay within 100-byte budget.
        assert!(cache.get(&b).is_none());
        assert!(cache.get(&a).is_some());
        let m = cache.metrics();
        assert_eq!(m.evictions, 1);
        assert_eq!(m.used_bytes, 80);
        assert_eq!(m.hits, 2);
        assert_eq!(m.misses, 2);
        assert!((m.hit_rate() - 0.5).abs() < f64::EPSILON);

        // Oversized entry is rejected cleanly without polluting cache.
        let huge = CacheKey::new(CacheBucket::AreaMesh, "meshes/huge.glb");
        assert!(!cache.insert(huge, Arc::new(vec![0u8; 200]), 200));

        // Invalidating by path removes both Texture and Pbr buckets for that path.
        assert_eq!(cache.invalidate_path("textures/a.png"), 2);
        assert_eq!(cache.metrics().entry_count, 0);
        assert_eq!(cache.metrics().used_bytes, 0);
        assert_eq!(cache.metrics().invalidations, 2);
    }
}
