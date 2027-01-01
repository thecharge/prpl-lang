//! Complete `std/*` registry with capability, taint, and target gating
//! plus effectful runtime primitives (`std/fs`, `std/board`, `std/mem`, `std/probe`, `Task 5.3`).

use crate::builtins::{TaintRole, TargetProfile, TargetSupport};
use prpl_diag::Diagnostic;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// Metadata descriptor for one standard library module (`std/*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StdModuleSpec {
    /// Canonical import path (e.g. `"std/http"`).
    pub path: &'static str,
    /// True if effectful/runtime; false if pure data module.
    pub effectful: bool,
    /// Required capability from `pkg.toml` (None if capability-free).
    pub capability: Option<&'static str>,
    /// Target profile availability (`Native`, `Wasm`, `Embedded`).
    pub targets: TargetSupport,
    /// Primary taint behavior.
    pub taint: TaintRole,
}

impl StdModuleSpec {
    /// Return the declared profiles for a registered operation. Importing a
    /// mixed module does not grant access to all of its hosted methods.
    #[must_use]
    pub fn member_targets(&self, method: &str) -> Option<TargetSupport> {
        let short = self.path.strip_prefix("std/")?;
        if !crate::std_module_has_member(short, method) {
            return None;
        }
        let mut targets = self.targets;
        if short == "stats" && crate::inference::arity(method).is_some() {
            targets.embedded = false;
        }
        Some(targets)
    }
}

/// Complete catalog of standard modules.
pub const STD_MODULES: &[StdModuleSpec] = &[
    StdModuleSpec {
        path: "std/fixed",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/interpolate",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/sparse",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/spatial",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/ndimage",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/integrate",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/optimize",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/plot",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/linalg",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/signal",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/fft",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/frame",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/array",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/math",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    // 14 Pure / Data modules (Task 5.2 + std/sort & std/search)
    StdModuleSpec {
        path: "std/sort",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/search",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/bits",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/text",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/time",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/decimal",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/iso",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/map",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/graph",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/path",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/set",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/buf",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/bytes",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/crypto",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/bpe",
        effectful: false,
        capability: None,
        targets: TargetSupport::NATIVE_ONLY,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/encoding",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/csv",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/data",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/json",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/stats",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/html",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Sanitizer,
    },
    StdModuleSpec {
        path: "std/queue",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/meta",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/once",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/cert",
        effectful: false,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/compress",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/ui",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/hid",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/usb",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/sdio",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/ram",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/ble",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/wifi",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/mqtt",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/coap",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/quic",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/grpc",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/rpc",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/pqc",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/regex",
        effectful: true,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Source,
    },
    // 10 Effectful / Runtime modules (Task 5.3)
    StdModuleSpec {
        path: "std/http",
        effectful: true,
        capability: Some("net"),
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Source,
    },
    StdModuleSpec {
        path: "std/net",
        effectful: true,
        capability: Some("net"),
        targets: TargetSupport::NATIVE_ONLY,
        taint: TaintRole::Source,
    },
    StdModuleSpec {
        path: "std/db",
        effectful: true,
        capability: Some("fs:write"),
        targets: TargetSupport::NATIVE_ONLY,
        taint: TaintRole::Sink,
    },
    StdModuleSpec {
        path: "std/fs",
        effectful: true,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Sanitizer,
    },
    StdModuleSpec {
        path: "std/os",
        effectful: true,
        capability: Some("exec"),
        targets: TargetSupport::NATIVE_ONLY,
        taint: TaintRole::Sink,
    },
    StdModuleSpec {
        path: "std/board",
        effectful: true,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/mem",
        effectful: true,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/pool",
        effectful: true,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/gpu",
        effectful: true,
        capability: Some("gpu"),
        targets: TargetSupport::NATIVE_ONLY,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/testing",
        effectful: true,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/probe",
        effectful: true,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    },
    StdModuleSpec {
        path: "std/log",
        effectful: true,
        capability: None,
        targets: TargetSupport::HOSTED,
        taint: TaintRole::Neutral,
    },
];

/// Look up a `std/*` module specification by path.
pub fn lookup_std_module(path: &str) -> Option<&'static StdModuleSpec> {
    STD_MODULES.iter().find(|m| m.path == path)
}

/// Statically verify a `std/*` import is supported on `target`, returning a clear
/// target-capability diagnostic when unsupported (e.g. `std/http` on `Embedded`).
pub fn check_module_target_support(
    module_path: &str,
    target: TargetProfile,
    file: &str,
    line: usize,
) -> Result<(), Box<Diagnostic>> {
    let Some(spec) = lookup_std_module(module_path) else {
        return Err(Box::new(prpl_diag::modules::unknown_module(
            file,
            line,
            module_path,
        )));
    };
    if !spec.targets.supports(target) {
        return Err(Box::new(prpl_diag::modules::unsupported_target(
            file,
            line,
            module_path,
            &target,
        )));
    }
    Ok(())
}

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

/// Return the byte multiplier for a PRPL memory-size unit (`B`, `KB`, `MB`, `GB`, `TB`,
/// `KiB`, `MiB`, `GiB`, `TiB`). Returns `None` for non-memory units (e.g. `m`, `s`).
pub fn parse_mem_unit_multiplier(unit: &str) -> Option<u64> {
    let trimmed = unit.trim();
    prpl_constants::memory::UNITS
        .iter()
        .find(|(name, _)| *name == trimmed)
        .map(|(_, mult)| *mult)
}

/// Parse a PRPL memory budget string such as `"64MB"`, `"512KB"`, `"1GB"`, or `"200B"`.
/// Returns `None` for empty, zero, negative, or unrecognized units.
pub fn parse_mem_size_str(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let split_idx = s
        .find(|c: char| !c.is_ascii_digit() && c != '_')
        .unwrap_or(s.len());
    let num_str = s[..split_idx].trim().replace('_', "");
    let unit_str = s[split_idx..].trim();
    let num = num_str.parse::<u64>().ok()?;
    if num == 0 {
        return None;
    }
    let mult = if unit_str.is_empty() {
        1
    } else {
        parse_mem_unit_multiplier(unit_str)?
    };
    num.checked_mul(mult)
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
