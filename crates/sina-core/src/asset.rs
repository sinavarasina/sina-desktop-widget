//! Bounded O(1)-hit LRU asset cache and cross-widget asset pin registry.

use std::collections::HashMap;

use waywi::image::{AssetId, ImageAsset};

/// Maximum cached entries for resolved icon and album-art paths.
pub const PATH_ASSET_CACHE_CAP: usize = 256;

/// Bounded least-recently-used cache keyed by resolution signatures (icon names, file paths,
/// content hashes). Lookups update recency in O(1) via monotonic access stamps.
#[derive(Debug)]
pub struct LruCache<V> {
    map: HashMap<String, (V, u64)>,
    cap: usize,
    clock: u64,
}

/// Cache of image assets for tray/notification icons and media art.
pub type PathAssetCache = LruCache<ImageAsset>;

impl<V> Default for LruCache<V> {
    fn default() -> Self {
        Self::with_cap(PATH_ASSET_CACHE_CAP)
    }
}

impl<V> LruCache<V> {
    /// Creates a cache using the default capacity ([`PATH_ASSET_CACHE_CAP`]).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a cache bounded at `cap` entries.
    #[must_use]
    pub fn with_cap(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            cap: cap.max(1),
            clock: 0,
        }
    }

    /// Returns the cached value for `sig` without mutating recency order.
    #[must_use]
    pub fn peek(&self, sig: &str) -> Option<&V> {
        self.map.get(sig).map(|(v, _)| v)
    }

    /// Returns the cached value for `sig`, refreshing its recency in O(1).
    pub fn get(&mut self, sig: &str) -> Option<&V> {
        let entry = self.map.get_mut(sig)?;
        self.clock = self.clock.wrapping_add(1);
        entry.1 = self.clock;
        Some(&entry.0)
    }

    /// Caches `value` under `sig`, evicting the least-recently-used entry when over capacity.
    pub fn insert(&mut self, sig: impl Into<String>, value: V) {
        let sig = sig.into();
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;

        if let Some(existing) = self.map.get_mut(&sig) {
            existing.0 = value;
            existing.1 = stamp;
            return;
        }

        if self.map.len() >= self.cap
            && let Some(oldest_key) = self
                .map
                .iter()
                .min_by_key(|(_, (_, s))| *s)
                .map(|(k, _)| k.clone())
        {
            self.map.remove(&oldest_key);
        }

        self.map.insert(sig, (value, stamp));
    }

    /// Number of entries currently stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Returns `true` when the cache has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Ref-counted set of `AssetId`s currently pinned by another widget (e.g., screenshot preview
/// thumbnails) so unrelated eviction sweeps (such as clipboard thumbnail cleanup) do not unload
/// shared assets prematurely.
#[derive(Debug, Default, Clone)]
pub struct AssetPinSet {
    pins: HashMap<AssetId, u32>,
}

impl AssetPinSet {
    pub fn pin(&mut self, id: AssetId) {
        let count = self.pins.entry(id).or_insert(0);
        *count = count.saturating_add(1);
    }

    pub fn unpin(&mut self, id: AssetId) {
        if let Some(count) = self.pins.get_mut(&id) {
            if *count <= 1 {
                self.pins.remove(&id);
            } else {
                *count -= 1;
            }
        }
    }

    #[must_use]
    pub fn is_pinned(&self, id: AssetId) -> bool {
        self.pins.contains_key(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_returns_value_and_refreshes_recency() {
        let mut cache: LruCache<u64> = LruCache::default();
        cache.insert("a", 1);
        cache.insert("b", 2);
        cache.insert("c", 3);

        assert_eq!(cache.get("a"), Some(&1));
        assert_eq!(cache.get("missing"), None);

        let mut next = 0u64;
        while cache.len() < PATH_ASSET_CACHE_CAP {
            cache.insert(format!("fill:{next}"), next);
            next += 1;
        }
        cache.insert("one-more", 999);

        assert_eq!(cache.get("b"), None);
        assert_eq!(cache.get("a"), Some(&1));
        assert_eq!(cache.get("one-more"), Some(&999));
    }

    #[test]
    fn insert_existing_key_updates_without_eviction() {
        let mut cache: LruCache<u64> = LruCache::with_cap(2);
        cache.insert("a", 1);
        cache.insert("b", 2);
        cache.insert("a", 3);
        assert_eq!(cache.get("a"), Some(&3));
        assert_eq!(cache.get("b"), Some(&2));
    }

    #[test]
    fn cache_is_bounded_at_cap() {
        let mut cache: LruCache<u64> = LruCache::with_cap(4);
        for i in 0..16u64 {
            cache.insert(format!("sig:{i}"), i);
        }
        assert_eq!(cache.len(), 4);
        assert_eq!(cache.get("sig:0"), None);
        assert_eq!(cache.get("sig:15"), Some(&15));
    }
}
