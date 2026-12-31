//! Deterministic 64-shard hypergraph federation for 100M `LoC` scaling (`Task 4.11`).
//!
//! Layout under `base_dir`:
//! - `catalog.sqlite`: shard registry + `CrossShardSummaryCsr` cross-shard summary edges.
//! - `shards/shard_00.sqlite` .. `shards/shard_63.sqlite`: independent WAL-mode shard stores.
//!
//! Enforces `ATTACH DATABASE` cap `K <= 4` (`MAX_ATTACHED_SHARDS`), lazy LRU shard CSR
//! eviction `W <= 2` (`MAX_RESIDENT_SHARD_CSRS`), and non-blocking `CheckpointMode::Passive`.

use crate::fastrange::{fast_range_shard, mix64};
use crate::packed_csr::PackedCsrGraph;
use crate::sqlite_store::{QueryFactory, SqliteHyperGraph};
use prpl_constants::graph::{
    DEFAULT_SHARD_COUNT, MAX_ATTACHED_SHARDS, MAX_RESIDENT_SHARD_CSRS, SHARD_CATALOG_FILE,
    SHARD_DIR_NAME,
};
use prpl_diag::error_text;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// Deterministic `FastRange`-backed router mapping node keys to `0..shard_count`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShardRouter {
    /// Total number of shards (default `64`).
    pub shard_count: usize,
}

impl Default for ShardRouter {
    fn default() -> Self {
        Self {
            shard_count: DEFAULT_SHARD_COUNT,
        }
    }
}

impl ShardRouter {
    /// Create a router with `shard_count` shards (clamped to `>= 1`).
    #[must_use]
    pub const fn new(shard_count: usize) -> Self {
        let count = if shard_count == 0 { 1 } else { shard_count };
        Self { shard_count: count }
    }

    /// Deterministically route a UTF-8 key into `0..self.shard_count` via `FastRange`.
    #[must_use]
    pub fn shard_for_key(&self, key: &str) -> usize {
        fast_range_shard(mix64(fnv1a_64(key.as_bytes())), self.shard_count)
    }

    /// Compute the canonical shard database path (`shards/shard_XX.sqlite`).
    #[must_use]
    pub fn shard_path(&self, base_dir: &Path, shard_id: usize) -> PathBuf {
        base_dir
            .join(SHARD_DIR_NAME)
            .join(format!("shard_{shard_id:02}.sqlite"))
    }
}

/// Compact cross-shard summary CSR stored in `catalog.sqlite` for O(1) inter-shard pruning.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CrossShardSummaryCsr {
    /// Number of shards (`<= 64`).
    pub shard_count: usize,
    /// CSR row offsets (length `shard_count + 1`).
    pub offsets: Vec<u32>,
    /// Target `(dst_shard, edge_weight)` entries.
    pub targets: Vec<(u8, u32)>,
}

impl CrossShardSummaryCsr {
    /// Build a compact summary CSR from `(src_shard, dst_shard, weight)` triples.
    #[must_use]
    pub fn from_edges(shard_count: usize, edges: &[(u8, u8, u32)]) -> Self {
        let mut buckets: Vec<BTreeMap<u8, u32>> = vec![BTreeMap::new(); shard_count];
        for &(s, d, w) in edges {
            if (s as usize) < shard_count && (d as usize) < shard_count {
                *buckets[s as usize].entry(d).or_insert(0) += w;
            }
        }
        let mut offsets = Vec::with_capacity(shard_count + 1);
        let mut targets = Vec::new();
        offsets.push(0);
        for map in buckets {
            for (d, w) in map {
                targets.push((d, w));
            }
            offsets.push(u32::try_from(targets.len()).unwrap_or(u32::MAX));
        }
        Self {
            shard_count,
            offsets,
            targets,
        }
    }

    /// Return outgoing `(dst_shard, weight)` neighbors of `src_shard`.
    #[must_use]
    pub fn neighbors(&self, src_shard: usize) -> &[(u8, u32)] {
        if src_shard >= self.shard_count {
            return &[];
        }
        let s = self.offsets[src_shard] as usize;
        let e = self.offsets[src_shard + 1] as usize;
        &self.targets[s..e]
    }
}

/// One node row returned by a federated `K <= 4` keyset merge query.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FederatedNodeRow {
    /// Owning shard identifier (`0..shard_count`).
    pub shard_id: usize,
    /// Node `UUIDv7` identifier.
    pub node_id: String,
    /// Node UTF-8 key.
    pub key: String,
}

/// WAL passive checkpoint statistics (`PRAGMA wal_checkpoint(PASSIVE)`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PassiveCheckpointStats {
    /// Whether checkpoint encountered a busy reader (`0` = clean).
    pub busy: i64,
    /// Total frames in the WAL file.
    pub log_frames: i64,
    /// Frames checkpointed back to the main DB file.
    pub checkpointed_frames: i64,
}

/// Bounded lazy LRU cache for shard [`PackedCsrGraph`] projections (`W <= 2`).
#[derive(Debug)]
pub struct LruShardCsrCache {
    max_resident: usize,
    tick: u64,
    evictions: u64,
    entries: Vec<(usize, u64, PackedCsrGraph)>,
}

impl LruShardCsrCache {
    /// Construct a bounded LRU cache holding at most `max_resident` shard CSRs (clamped to `1..=MAX_RESIDENT_SHARD_CSRS`).
    #[must_use]
    pub fn new(max_resident: usize) -> Self {
        let cap = max_resident.clamp(1, MAX_RESIDENT_SHARD_CSRS);
        Self {
            max_resident: cap,
            tick: 0,
            evictions: 0,
            entries: Vec::with_capacity(cap),
        }
    }

    /// Number of currently resident shard CSRs (`<= W`).
    #[must_use]
    pub fn resident_count(&self) -> usize {
        self.entries.len()
    }

    /// Total number of LRU evictions performed.
    #[must_use]
    pub const fn eviction_count(&self) -> u64 {
        self.evictions
    }

    /// Return cached CSR for `shard_id`, or load it via `loader` while enforcing `len <= W`.
    pub fn get_or_load<F>(&mut self, shard_id: usize, loader: F) -> io::Result<&PackedCsrGraph>
    where
        F: FnOnce(usize) -> io::Result<PackedCsrGraph>,
    {
        self.tick += 1;
        let now = self.tick;
        if let Some(pos) = self.entries.iter().position(|(id, _, _)| *id == shard_id) {
            self.entries[pos].1 = now;
            return Ok(&self.entries[pos].2);
        }
        let csr = loader(shard_id)?;
        if self.entries.len() >= self.max_resident
            && let Some((evict_idx, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, (_, last_used, _))| *last_used)
        {
            self.entries.remove(evict_idx);
            self.evictions += 1;
        }
        self.entries.push((shard_id, now, csr));
        let last = self.entries.len() - 1;
        Ok(&self.entries[last].2)
    }
}

/// 64-shard deterministic hypergraph federation coordinator (`Task 4.11`).
pub struct FederatedHyperGraph {
    base_dir: PathBuf,
    router: ShardRouter,
    catalog: Connection,
    csr_cache: LruShardCsrCache,
}

impl FederatedHyperGraph {
    /// Open or initialize a federated hypergraph store at `base_dir` with `shard_count` shards.
    pub fn open(base_dir: &Path, shard_count: usize) -> io::Result<Self> {
        let router = ShardRouter::new(shard_count);
        std::fs::create_dir_all(base_dir.join(SHARD_DIR_NAME))?;
        let catalog_path = base_dir.join(SHARD_CATALOG_FILE);
        let catalog = Connection::open(&catalog_path).map_err(sqlite_to_io)?;
        catalog
            .execute_batch(QueryFactory::SQL_SHARD_CATALOG_INIT)
            .map_err(sqlite_to_io)?;
        Ok(Self {
            base_dir: base_dir.to_path_buf(),
            router,
            catalog,
            csr_cache: LruShardCsrCache::new(MAX_RESIDENT_SHARD_CSRS),
        })
    }

    /// Access the deterministic [`ShardRouter`].
    #[must_use]
    pub const fn router(&self) -> ShardRouter {
        self.router
    }

    /// Access the bounded LRU shard CSR cache (`W <= 2`).
    #[must_use]
    pub const fn csr_cache(&self) -> &LruShardCsrCache {
        &self.csr_cache
    }

    /// Open (or create) one shard's [`SqliteHyperGraph`] store.
    pub fn open_shard(&self, shard_id: usize) -> io::Result<SqliteHyperGraph> {
        if shard_id >= self.router.shard_count {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    error_text!(shard_invalid_id),
                    shard_id, self.router.shard_count
                ),
            ));
        }
        let path = self.router.shard_path(&self.base_dir, shard_id);
        let store = SqliteHyperGraph::open(&path)?;
        let shard_i64 = i64::try_from(shard_id).unwrap_or(0);
        let rel = format!("{SHARD_DIR_NAME}/shard_{shard_id:02}.sqlite");
        let mut stmt = QueryFactory::prepare(&self.catalog, QueryFactory::SQL_SHARD_UPSERT_META)
            .map_err(sqlite_to_io)?;
        stmt.execute(params![shard_i64, rel])
            .map_err(sqlite_to_io)?;
        Ok(store)
    }

    /// Route an edge to its primary shard (`slot 1` key) and record cross-shard summary edges
    /// in `catalog.sqlite` whenever incident keys span distinct shards.
    pub fn record_federated_edge(
        &self,
        keys: &[&str],
        samples: u64,
        total_ns: u64,
    ) -> io::Result<usize> {
        let primary_key = keys.get(1).or_else(|| keys.first()).copied().unwrap_or("");
        let primary_shard = self.router.shard_for_key(primary_key);
        let store = self.open_shard(primary_shard)?;
        store
            .record_edge(keys, samples, total_ns)
            .map_err(sqlite_to_io)?;

        for &k in keys.iter().skip(1) {
            let dst_shard = self.router.shard_for_key(k);
            if dst_shard != primary_shard {
                let mut stmt =
                    QueryFactory::prepare(&self.catalog, QueryFactory::SQL_SHARD_UPSERT_CROSS_EDGE)
                        .map_err(sqlite_to_io)?;
                let s_i64 = i64::try_from(primary_shard).unwrap_or(0);
                let d_i64 = i64::try_from(dst_shard).unwrap_or(0);
                stmt.execute(params![s_i64, d_i64, 1i64])
                    .map_err(sqlite_to_io)?;
            }
        }
        Ok(primary_shard)
    }

    /// Load the compact [`CrossShardSummaryCsr`] from `catalog.sqlite`.
    pub fn load_cross_shard_csr(&self) -> io::Result<CrossShardSummaryCsr> {
        let mut stmt =
            QueryFactory::prepare(&self.catalog, QueryFactory::SQL_SHARD_LOAD_CROSS_EDGES)
                .map_err(sqlite_to_io)?;
        let rows = stmt
            .query_map([], |r| {
                let s: i64 = r.get(0)?;
                let d: i64 = r.get(1)?;
                let w: i64 = r.get(2)?;
                Ok((
                    u8::try_from(s).unwrap_or(0),
                    u8::try_from(d).unwrap_or(0),
                    u32::try_from(w).unwrap_or(1),
                ))
            })
            .map_err(sqlite_to_io)?;
        let mut edges = Vec::new();
        for r in rows {
            edges.push(r.map_err(sqlite_to_io)?);
        }
        Ok(CrossShardSummaryCsr::from_edges(
            self.router.shard_count,
            &edges,
        ))
    }

    /// Run a bounded `ATTACH DATABASE` (`K <= 4`) federated keyset merge query across `shard_ids`.
    pub fn federated_keyset_nodes(
        &self,
        shard_ids: &[usize],
        after_key: &str,
        limit: usize,
    ) -> io::Result<Vec<FederatedNodeRow>> {
        if shard_ids.len() > MAX_ATTACHED_SHARDS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    error_text!(shard_attach_limit),
                    shard_ids.len(),
                    MAX_ATTACHED_SHARDS
                ),
            ));
        }
        let coord = Connection::open_in_memory().map_err(sqlite_to_io)?;
        let mut attached = Vec::new();
        for (slot, &sid) in shard_ids.iter().enumerate() {
            if sid >= self.router.shard_count {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(error_text!(shard_invalid_id), sid, self.router.shard_count),
                ));
            }
            let path = self.router.shard_path(&self.base_dir, sid);
            if !path.exists() {
                continue;
            }
            let attach_sql = QueryFactory::shard_attach_sql(slot);
            coord
                .execute(attach_sql, params![path.to_string_lossy().as_ref()])
                .map_err(sqlite_to_io)?;
            attached.push((slot, sid));
        }

        let mut merged = Vec::new();
        let per_shard_limit = i64::try_from(limit.max(1)).unwrap_or(100);
        for &(slot, sid) in &attached {
            let query_sql = QueryFactory::shard_keyset_nodes_sql(slot);
            let mut stmt = QueryFactory::prepare(&coord, query_sql).map_err(sqlite_to_io)?;
            let rows = stmt
                .query_map(params![after_key.as_bytes(), per_shard_limit], |r| {
                    Ok(FederatedNodeRow {
                        shard_id: sid,
                        node_id: r.get(0)?,
                        key: r.get(1)?,
                    })
                })
                .map_err(sqlite_to_io)?;
            for row in rows {
                merged.push(row.map_err(sqlite_to_io)?);
            }
        }
        for &(slot, _) in &attached {
            let detach_sql = QueryFactory::shard_detach_sql(slot);
            let _ = coord.execute(detach_sql, []);
        }
        merged.sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.shard_id.cmp(&b.shard_id)));
        merged.truncate(limit);
        Ok(merged)
    }

    /// Lazily load and cache a shard's [`PackedCsrGraph`] under the `W <= 2` LRU cap.
    pub fn shard_csr(&mut self, shard_id: usize) -> io::Result<&PackedCsrGraph> {
        let router = self.router;
        let base = self.base_dir.clone();
        self.csr_cache.get_or_load(shard_id, move |sid| {
            let path = router.shard_path(&base, sid);
            let store = SqliteHyperGraph::open(&path)?;
            PackedCsrGraph::from_sqlite(&store)
        })
    }

    /// Run a non-blocking `PRAGMA wal_checkpoint(PASSIVE)` on a single shard database.
    pub fn checkpoint_shard_passive(&self, shard_id: usize) -> io::Result<PassiveCheckpointStats> {
        let store = self.open_shard(shard_id)?;
        let mut stmt = QueryFactory::prepare(
            store.conn(),
            QueryFactory::SQL_PRAGMA_WAL_CHECKPOINT_PASSIVE,
        )
        .map_err(sqlite_to_io)?;
        stmt.query_row([], |r| {
            Ok(PassiveCheckpointStats {
                busy: r.get(0)?,
                log_frames: r.get(1)?,
                checkpointed_frames: r.get(2)?,
            })
        })
        .map_err(sqlite_to_io)
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn sqlite_to_io(err: rusqlite::Error) -> io::Error {
    io::Error::other(err)
}
