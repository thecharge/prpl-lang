//! Effectful runtime primitives (`std/fs`, `std/board`, `std/mem`, `std/probe`);
//! `STD_MODULES` and target metadata live in `prpl-stdlib-meta`.

pub use prpl_stdlib_meta::modules::*;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// `std/fs` safe-path sanitizer blocking path traversal (`..` / absolute escapes, `S-SEC-4`).
pub fn safe_path(base_dir: &Path, user_rel: &str) -> Result<PathBuf, &'static str> {
    let rel = Path::new(user_rel);
    if rel.is_absolute() {
        return Err(prpl_diag::error_text!(absolute_sandbox_path));
    }
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(prpl_diag::error_text!(parent_sandbox_path));
            }
        }
    }
    Ok(base_dir.join(clean))
}

/// `std/board`: MVCC snapshot-isolated blackboard (`S-MEM-14..16`).
#[derive(Debug, Clone)]
pub struct MvccBoard<T> {
    version: u64,
    snapshots: BTreeMap<u64, BTreeMap<String, T>>,
}

impl<T: Clone> Default for MvccBoard<T> {
    fn default() -> Self {
        let mut snapshots = BTreeMap::new();
        snapshots.insert(0, BTreeMap::new());
        Self {
            version: 0,
            snapshots,
        }
    }
}

impl<T: Clone> MvccBoard<T> {
    /// Open a fresh MVCC board at version 0.
    pub fn open() -> Self {
        Self::default()
    }

    /// Current committed version number.
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// Read `key` at a pinned snapshot version (`S-MEM-14`).
    pub fn get_at(&self, snapshot_ver: u64, key: &str) -> Option<T> {
        self.snapshots
            .range(..=snapshot_ver)
            .next_back()
            .and_then(|(_, map)| map.get(key).cloned())
    }

    /// Single-flight `get_or_make`: returns existing key or computes & commits once (`S-MEM-15`).
    pub fn get_or_make(&mut self, key: &str, make: impl FnOnce() -> T) -> T {
        if let Some(existing) = self.get_at(self.version, key) {
            return existing;
        }
        let val = make();
        self.put(key.to_owned(), val.clone());
        val
    }

    /// Commit a single key update as a new MVCC version.
    pub fn put(&mut self, key: String, val: T) -> u64 {
        let mut next = self
            .snapshots
            .get(&self.version)
            .cloned()
            .unwrap_or_default();
        next.insert(key, val);
        self.version += 1;
        self.snapshots.insert(self.version, next);
        self.version
    }

    /// Commit concurrent `cap` writes deterministically in ascending round order
    /// (highest round index wins on key collision, `S-MEM-16`).
    pub fn commit_cap_rounds(&mut self, mut writes: Vec<(usize, String, T)>) -> u64 {
        writes.sort_by_key(|(round, _, _)| *round);
        let mut next = self
            .snapshots
            .get(&self.version)
            .cloned()
            .unwrap_or_default();
        for (_, k, v) in writes {
            next.insert(k, v);
        }
        self.version += 1;
        self.snapshots.insert(self.version, next);
        self.version
    }

    /// Delete `key` from the board as a new MVCC version, returning whether it existed.
    pub fn delete(&mut self, key: &str) -> bool {
        let mut next = self
            .snapshots
            .get(&self.version)
            .cloned()
            .unwrap_or_default();
        let existed = next.remove(key).is_some();
        if existed {
            self.version += 1;
            self.snapshots.insert(self.version, next);
        }
        existed
    }

    /// Return all keys currently present at the latest snapshot version.
    pub fn keys(&self) -> Vec<String> {
        self.snapshots
            .get(&self.version)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Return the number of entries at the latest snapshot version.
    pub fn len(&self) -> usize {
        self.snapshots.get(&self.version).map_or(0, BTreeMap::len)
    }

    /// True when the latest snapshot has zero entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `std/mem`: zero-storage memory boundary tracker (`S-MEM-17..21`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemBoundary {
    /// Maximum bytes allowed inside this boundary.
    pub limit_bytes: u64,
    /// Bytes currently allocated inside this boundary.
    pub used_bytes: u64,
}

impl MemBoundary {
    /// Create a new `mem.limit` boundary.
    pub const fn new(limit_bytes: u64) -> Self {
        Self {
            limit_bytes,
            used_bytes: 0,
        }
    }

    /// Attempt to allocate `bytes`, returning `Err((needed, limit))` for `MemoryError.Full`.
    pub fn try_alloc(&mut self, bytes: u64) -> Result<(), (u64, u64)> {
        let next = self.used_bytes.saturating_add(bytes);
        if next > self.limit_bytes {
            return Err((bytes, self.limit_bytes));
        }
        self.used_bytes = next;
        Ok(())
    }

    /// Release `bytes` when an inner lexical scope exits cleanly.
    pub fn release(&mut self, bytes: u64) {
        self.used_bytes = self.used_bytes.saturating_sub(bytes);
    }

    /// O(1) scope reset reclaiming all boundary memory.
    pub fn reset(&mut self) {
        self.used_bytes = 0;
    }
}

/// `std/probe`: deterministic step and allocation byte counter (`B-TST-1`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProbeCounter {
    /// Exact executed VM/runtime steps.
    pub steps: u64,
    /// Exact allocated bytes recorded.
    pub bytes: u64,
}

impl ProbeCounter {
    /// Record `n` execution steps.
    pub fn add_steps(&mut self, n: u64) {
        self.steps = self.steps.saturating_add(n);
    }

    /// Record `n` allocated bytes.
    pub fn add_bytes(&mut self, n: u64) {
        self.bytes = self.bytes.saturating_add(n);
    }
}
