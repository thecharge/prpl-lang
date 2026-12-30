//! Deterministic keyset cursor pagination for streaming `SQLite` hypergraph queries.
//!
//! Eliminates unbounded `SELECT` materialization and `OFFSET` scans by streaming pages
//! strictly ordered by indexed primary/covering keys in `O(page_size)` memory.

use super::{QueryFactory, SqliteHyperGraph};
use crate::vector_embed::bytes_to_sq8;
use prpl_constants::graph::{EDGE_IDX_MUT_SITE, HYPERVEC_DIM};
use rusqlite::params;
use serde::{Deserialize, Serialize};

/// Default number of rows fetched per keyset-paginated query page.
pub const DEFAULT_PAGE_SIZE: usize = 256;

/// Hard upper bound on rows fetched per keyset-paginated query page.
pub const MAX_PAGE_SIZE: usize = 4_096;

/// Minimum number of rows fetched per keyset-paginated query page.
const MIN_PAGE_SIZE: usize = 1;

/// Extra probe row fetched beyond `limit` to determine `has_more` without a `COUNT(*)`.
const LOOKAHEAD_ROW_COUNT: usize = 1;

/// Result column indices for `QueryFactory::SQL_MUT_SITES_PAGE`.
const MUT_COL_EDGE_ID: usize = 0;
const MUT_COL_FILE_KEY: usize = 1;
const MUT_COL_FN_KEY: usize = 2;
const MUT_COL_MUT_KEY: usize = 3;
const MUT_COL_LINE_KEY: usize = 4;

/// Result column indices for `QueryFactory::SQL_VECTORS_PAGE`.
const VEC_COL_NODE_ID: usize = 0;
const VEC_COL_NODE_KEY: usize = 1;
const VEC_COL_KIND: usize = 2;
const VEC_COL_QVEC: usize = 3;
const VEC_COL_T2_HASH: usize = 4;

/// Deterministic keyset cursor for streaming `SQLite` hypergraph pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeysetCursor {
    /// Exclusive lower bound identifier (`id > after_id`); `None` starts at the first row.
    pub after_id: Option<String>,
    /// Requested maximum number of rows for this page (clamped to `[1, MAX_PAGE_SIZE]`).
    pub page_size: usize,
}

impl Default for KeysetCursor {
    fn default() -> Self {
        Self {
            after_id: None,
            page_size: DEFAULT_PAGE_SIZE,
        }
    }
}

impl KeysetCursor {
    /// Create a cursor starting from the beginning with `page_size`.
    #[must_use]
    pub const fn new(page_size: usize) -> Self {
        Self {
            after_id: None,
            page_size,
        }
    }

    /// Create a cursor continuing strictly after `after_id`.
    #[must_use]
    pub fn after(after_id: impl Into<String>, page_size: usize) -> Self {
        Self {
            after_id: Some(after_id.into()),
            page_size,
        }
    }

    /// Return `page_size` clamped into `[1, MAX_PAGE_SIZE]`.
    #[must_use]
    pub fn effective_limit(&self) -> usize {
        self.page_size.clamp(MIN_PAGE_SIZE, MAX_PAGE_SIZE)
    }
}

/// One bounded page returned by a keyset-paginated `SQLite` hypergraph query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeysetPage<T> {
    /// Rows materialized for the current page in strict ascending key order.
    pub items: Vec<T>,
    /// Cursor token (`after_id`) to fetch the next page when `has_more` is `true`.
    pub next_cursor: Option<String>,
    /// Whether additional rows exist strictly after `next_cursor`.
    pub has_more: bool,
}

/// One indexed `idx:mut_site` row returned by [`SqliteHyperGraph::query_mut_sites_page`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutSitePageRow {
    /// Hyperedge `UUIDv7` used as the monotonic keyset cursor key.
    pub edge_id: String,
    /// Slot 1 node key (`file:<rel>`).
    pub file_key: String,
    /// Slot 2 node key (`fn:<rel>::<name>`).
    pub fn_key: String,
    /// Slot 5 node key (`mut_id:<id>`).
    pub mut_key: String,
    /// Slot 6 node key (`line:<n>`).
    pub line_key: String,
}

/// One persisted `node_vectors` row returned by [`SqliteHyperGraph::query_vectors_page`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorPageRow {
    /// Node `UUIDv7` used as the monotonic keyset cursor key.
    pub node_id: String,
    /// UTF-8 node key (e.g. `fn:<rel>::<name>`).
    pub node_key: String,
    /// Vector kind tag (e.g. `fn_struct_v1`).
    pub vec_kind: String,
    /// Quantized 64-byte SQ8 vector payload.
    pub qvec: [i8; HYPERVEC_DIM],
    /// Normalized Type-2 body hash.
    pub body_t2_hash: String,
}

impl SqliteHyperGraph {
    /// Stream one keyset-paginated page of `idx:mut_site` rows ordered by `edge_id ASC`.
    pub fn query_mut_sites_page(
        &self,
        cursor: &KeysetCursor,
    ) -> rusqlite::Result<KeysetPage<MutSitePageRow>> {
        let limit = cursor.effective_limit();
        let fetch_limit =
            i64::try_from(limit.saturating_add(LOOKAHEAD_ROW_COUNT)).unwrap_or(i64::MAX);
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_MUT_SITES_PAGE)?;
        let rows = stmt.query_map(
            params![
                EDGE_IDX_MUT_SITE.as_bytes(),
                cursor.after_id.as_deref(),
                fetch_limit
            ],
            |r| {
                Ok(MutSitePageRow {
                    edge_id: r.get(MUT_COL_EDGE_ID)?,
                    file_key: r.get(MUT_COL_FILE_KEY)?,
                    fn_key: r.get(MUT_COL_FN_KEY)?,
                    mut_key: r.get(MUT_COL_MUT_KEY)?,
                    line_key: r.get(MUT_COL_LINE_KEY)?,
                })
            },
        )?;
        let items = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(build_keyset_page(items, limit, |row| row.edge_id.clone()))
    }

    /// Stream one keyset-paginated page of `node_vectors` rows for `vec_kind` ordered by `node_id ASC`.
    pub fn query_vectors_page(
        &self,
        vec_kind: &str,
        cursor: &KeysetCursor,
    ) -> rusqlite::Result<KeysetPage<VectorPageRow>> {
        let limit = cursor.effective_limit();
        let fetch_limit =
            i64::try_from(limit.saturating_add(LOOKAHEAD_ROW_COUNT)).unwrap_or(i64::MAX);
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_VECTORS_PAGE)?;
        let rows = stmt.query_map(
            params![vec_kind, cursor.after_id.as_deref(), fetch_limit],
            |r| {
                Ok((
                    r.get::<_, String>(VEC_COL_NODE_ID)?,
                    r.get::<_, String>(VEC_COL_NODE_KEY)?,
                    r.get::<_, String>(VEC_COL_KIND)?,
                    r.get::<_, Vec<u8>>(VEC_COL_QVEC)?,
                    r.get::<_, String>(VEC_COL_T2_HASH)?,
                ))
            },
        )?;
        let mut items = Vec::with_capacity(limit.saturating_add(LOOKAHEAD_ROW_COUNT));
        for row in rows {
            let (node_id, node_key, kind, blob, body_t2_hash) = row?;
            if let Some(qvec) = bytes_to_sq8(&blob) {
                items.push(VectorPageRow {
                    node_id,
                    node_key,
                    vec_kind: kind,
                    qvec,
                    body_t2_hash,
                });
            }
        }
        Ok(build_keyset_page(items, limit, |row| row.node_id.clone()))
    }
}

fn build_keyset_page<T, F>(mut items: Vec<T>, limit: usize, key_fn: F) -> KeysetPage<T>
where
    F: Fn(&T) -> String,
{
    let has_more = items.len() > limit;
    items.truncate(limit);
    let next_cursor = if has_more {
        items.last().map(key_fn)
    } else {
        None
    };
    KeysetPage {
        items,
        next_cursor,
        has_more,
    }
}
