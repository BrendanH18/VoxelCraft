//! The cache generation workers share for what several chunks need: a Java
//! chunk's decoration, a column's monster rooms, geodes and so on.
//!
//! Each value is built once, outside the cache's locks, by whichever worker
//! asks first; others asking meanwhile wait for it. The oldest entries go
//! first when the cache is full, which suits loading: chunks load outwards
//! from the player, so the oldest entries are the ones already passed.
//!
//! A `build` must never ask the same cache for its own key, directly or
//! through another cache (it would wait for itself). Values are functions of
//! the seed and their key alone, so dropping one only costs time.

use std::collections::VecDeque;
use std::hash::{BuildHasher, Hash};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use rustc_hash::{FxBuildHasher, FxHashMap};

/// Locks the keys are spread over, so workers rarely wait on one.
const SHARDS: usize = 16;

pub(super) struct GenCache<K, V> {
    shards: [Mutex<Shard<K, V>>; SHARDS],
    /// How many entries each shard keeps.
    limit: usize,
}

struct Shard<K, V> {
    cells: FxHashMap<K, Arc<Cell<V>>>,
    /// The keys, oldest first.
    order: VecDeque<K>,
}

struct Cell<V> {
    /// Whether a worker has started building the value.
    started: AtomicBool,
    value: OnceLock<V>,
}

impl<K: Copy + Eq + Hash, V: Clone> GenCache<K, V> {
    /// A cache of about `entries` values.
    pub(super) fn new(entries: usize) -> Self {
        Self {
            shards: std::array::from_fn(|_| Mutex::new(Shard { cells: FxHashMap::default(), order: VecDeque::new() })),
            limit: entries.div_ceil(SHARDS).max(1),
        }
    }

    fn shard(&self, key: &K) -> MutexGuard<'_, Shard<K, V>> {
        // The map uses the hash's low bits, so spread by its high ones.
        let at = (FxBuildHasher.hash_one(key) >> 32) as usize % SHARDS;
        self.shards[at].lock().unwrap_or_else(|e| e.into_inner())
    }

    fn cell(&self, key: K) -> Arc<Cell<V>> {
        let mut shard = self.shard(&key);
        if let Some(cell) = shard.cells.get(&key) {
            return Arc::clone(cell);
        }
        while shard.cells.len() >= self.limit {
            let Some(old) = shard.order.pop_front() else { break };
            shard.cells.remove(&old);
        }
        let cell = Arc::new(Cell { started: AtomicBool::new(false), value: OnceLock::new() });
        shard.cells.insert(key, Arc::clone(&cell));
        shard.order.push_back(key);
        cell
    }

    /// The value of `key`, built on first use.
    pub(super) fn get(&self, key: K, build: impl FnOnce() -> V) -> V {
        let cell = self.cell(key);
        if let Some(v) = cell.value.get() {
            return v.clone();
        }
        cell.started.store(true, Ordering::Relaxed);
        cell.value.get_or_init(build).clone()
    }

    /// The values of `keys`, in order. Those no worker has started are built
    /// first, so workers needing the same ones share the building instead of
    /// waiting for each other in turn.
    pub(super) fn get_all(&self, keys: &[K], build: impl Fn(K) -> V) -> Vec<V> {
        let cells: Vec<_> = keys.iter().map(|&k| self.cell(k)).collect();
        for (cell, &key) in cells.iter().zip(keys) {
            if cell.value.get().is_none() && !cell.started.swap(true, Ordering::Relaxed) {
                cell.value.get_or_init(|| build(key));
            }
        }
        cells.iter().zip(keys).map(|(cell, &key)| cell.value.get_or_init(|| build(key)).clone()).collect()
    }

    #[cfg(test)]
    pub(super) fn clear(&self) {
        for shard in &self.shards {
            let mut shard = shard.lock().unwrap();
            shard.cells.clear();
            shard.order.clear();
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.shards.iter().map(|s| s.lock().unwrap().cells.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn values_are_built_once_and_the_oldest_go_first() {
        let cache: GenCache<i32, i32> = GenCache::new(SHARDS * 4);
        let built = AtomicUsize::new(0);
        let get = |k: i32| {
            cache.get(k, || {
                built.fetch_add(1, Ordering::Relaxed);
                k * 2
            })
        };
        assert_eq!((get(3), get(3)), (6, 6));
        assert_eq!(built.load(Ordering::Relaxed), 1);
        for k in 100..1100 {
            assert_eq!(get(k), k * 2);
        }
        assert!(cache.len() <= SHARDS * 4, "{}", cache.len());
        let before = built.load(Ordering::Relaxed);
        assert_eq!(get(1099), 2198);
        assert_eq!(built.load(Ordering::Relaxed), before, "the newest entry stays");
        assert_eq!(get(3), 6);
        assert_eq!(built.load(Ordering::Relaxed), before + 1, "the oldest entry went");
    }

    /// Workers asking for overlapping sets build each value once and get
    /// the values in the order they asked.
    #[test]
    fn workers_share_the_building() {
        let cache: GenCache<i32, i32> = GenCache::new(4096);
        let built = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for t in 0..8 {
                let (cache, built) = (&cache, &built);
                s.spawn(move || {
                    let keys: Vec<i32> = (t * 10..t * 10 + 50).collect();
                    let got = cache.get_all(&keys, |k| {
                        built.fetch_add(1, Ordering::Relaxed);
                        std::thread::yield_now();
                        k + 1
                    });
                    assert_eq!(got, keys.iter().map(|k| k + 1).collect::<Vec<_>>());
                });
            }
        });
        assert_eq!(built.load(Ordering::Relaxed), 120);
    }
}
