//! Unit and integration tests for `SQLite` hypergraph 100x optimizations:
//! `blob_prefix_bounds`, `KeysetCursor`/`KeysetPage`, `HypergraphBatchWriter`,
//! optimal PRAGMA profile, covering indexes, and optimized read/GC queries.

use prpl_constants::graph::{EDGE_IDX_FILE, EDGE_IDX_FN, EDGE_IDX_MUT_SITE, VEC_KIND_FN_STRUCT};
use prpl_query::mutate_engine::discover_schemata_mutants;
use prpl_query::repo_index::collect_heuristic_fn_advisories;
use prpl_query::sqlite_store::{
    BATCH_EDGE_CHUNK_SIZE, DEFAULT_PAGE_SIZE, HypergraphBatchWriter, KeysetCursor, MAX_PAGE_SIZE,
    SQLITE_CACHE_SIZE_KIB, SQLITE_JOURNAL_SIZE_LIMIT_BYTES, SQLITE_MMAP_SIZE_BYTES,
    SQLITE_WAL_AUTOCHECKPOINT_PAGES, SqliteHyperGraph, SqliteStorageConfig, blob_prefix_bounds,
};
use prpl_query::vector_embed::NodeVectorRecord;
use prpl_query::{HyperGraph, uuid_v7};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn temp_db_path(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!("prpl_sqlite_100x_{label}_{}.sqlite", uuid_v7()))
}

struct TempDbGuard(PathBuf);

impl Drop for TempDbGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

type BoundsCase = (&'static [u8], Option<(&'static [u8], &'static [u8])>);

#[test]
fn blob_prefix_bounds_table_driven_cases() {
    let cases: &[BoundsCase] = &[
        (b"", None),
        (&[0xFF], None),
        (&[0xFF, 0xFF, 0xFF], None),
        (b"a", Some((b"a", b"b"))),
        (b"idx:", Some((b"idx:", b"idx;"))),
        (b"compiler:", Some((b"compiler:", b"compiler;"))),
        (b"file_sha:", Some((b"file_sha:", b"file_sha;"))),
        (&[0x61, 0xFF], Some((&[0x61, 0xFF], &[0x62]))),
        (
            &[0x00, 0xFE, 0xFF],
            Some((&[0x00, 0xFE, 0xFF], &[0x00, 0xFF])),
        ),
    ];
    for &(prefix, expected) in cases {
        let got = blob_prefix_bounds(prefix);
        let want = expected.map(|(lo, hi)| (lo.to_vec(), hi.to_vec()));
        assert_eq!(got, want, "prefix={prefix:?}");
    }
}

#[test]
fn blob_prefix_bounds_bijection_matches_starts_with() {
    let prefixes: &[&[u8]] = &[b"idx:", b"fn:a.rs::", &[0x10, 0xFF], &[0x00]];
    let probes: &[&[u8]] = &[
        b"",
        b"idx",
        b"idx:",
        b"idx:file",
        b"idx;",
        b"fn:a.rs:",
        b"fn:a.rs::foo",
        b"fn:a.rs:;",
        &[0x10, 0xFE],
        &[0x10, 0xFF],
        &[0x10, 0xFF, 0x00],
        &[0x10, 0xFF, 0xFF],
        &[0x11],
        &[0x00],
        &[0x00, 0x42],
        &[0x01],
    ];
    for &prefix in prefixes {
        let (lo, hi) = blob_prefix_bounds(prefix).expect("valid prefix bounds");
        for &probe in probes {
            let in_range = probe >= lo.as_slice() && probe < hi.as_slice();
            assert_eq!(
                in_range,
                probe.starts_with(prefix),
                "prefix={prefix:?}, probe={probe:?}"
            );
        }
    }
}

#[test]
fn schema_pragmas_and_covering_indexes_configured() {
    let path = temp_db_path("pragmas");
    let _guard = TempDbGuard(path.clone());
    let store = SqliteHyperGraph::open(&path).expect("open store");

    let mode: String = store
        .conn()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .expect("journal_mode");
    assert_eq!(mode.to_ascii_lowercase(), "wal");

    let cache_size: i64 = store
        .conn()
        .query_row("PRAGMA cache_size", [], |r| r.get(0))
        .expect("cache_size");
    assert_eq!(cache_size, SQLITE_CACHE_SIZE_KIB);

    let mmap_size: i64 = store
        .conn()
        .query_row("PRAGMA mmap_size", [], |r| r.get(0))
        .expect("mmap_size");
    assert_eq!(mmap_size, SQLITE_MMAP_SIZE_BYTES);

    let wal_ckpt: i64 = store
        .conn()
        .query_row("PRAGMA wal_autocheckpoint", [], |r| r.get(0))
        .expect("wal_autocheckpoint");
    assert_eq!(wal_ckpt, SQLITE_WAL_AUTOCHECKPOINT_PAGES);

    let journal_limit: i64 = store
        .conn()
        .query_row("PRAGMA journal_size_limit", [], |r| r.get(0))
        .expect("journal_size_limit");
    assert_eq!(journal_limit, SQLITE_JOURNAL_SIZE_LIMIT_BYTES);

    let legacy_idx: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='incidence_by_node'",
            [],
            |r| r.get(0),
        )
        .expect("check dropped legacy index");
    assert_eq!(legacy_idx, 0);

    let vec_idx: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_node_vectors_kind_node'",
            [],
            |r| r.get(0),
        )
        .expect("check covering vector index");
    assert_eq!(vec_idx, 1);
}

#[test]
fn keyset_cursor_clamping_and_empty_page() {
    assert_eq!(KeysetCursor::default().effective_limit(), DEFAULT_PAGE_SIZE);
    assert_eq!(KeysetCursor::new(0).effective_limit(), 1);
    assert_eq!(
        KeysetCursor::new(MAX_PAGE_SIZE + 500).effective_limit(),
        MAX_PAGE_SIZE
    );

    let path = temp_db_path("pagination_empty");
    let _guard = TempDbGuard(path.clone());
    let store = SqliteHyperGraph::open(&path).expect("open store");
    let empty_page = store
        .query_mut_sites_page(&KeysetCursor::new(3))
        .expect("empty page");
    assert!(empty_page.items.is_empty());
    assert!(!empty_page.has_more);
    assert!(empty_page.next_cursor.is_none());
}

fn seed_seven_mut_sites(store: &mut SqliteHyperGraph) -> BTreeSet<String> {
    let mut expected_muts = BTreeSet::new();
    let mut writer = store.batch_writer().expect("batch writer");
    for idx in 0..7usize {
        let mut_id = format!("mut_id:m{idx}");
        let line = format!("line:{}", idx + 10);
        let file = if idx % 2 == 0 {
            "file:crates/alpha/src/lib.rs"
        } else {
            "file:crates/beta/src/lib.rs"
        };
        writer.queue_edge(
            &[
                EDGE_IDX_MUT_SITE,
                file,
                "fn:crates/alpha/src/lib.rs::f",
                "op:add",
                "repl:sub",
                &mut_id,
                &line,
            ],
            1,
            0,
        );
        expected_muts.insert(mut_id);
    }
    writer.flush().expect("flush mut sites");
    expected_muts
}

#[test]
fn keyset_pagination_disjoint_complete_and_discover() {
    let path = temp_db_path("pagination");
    let _guard = TempDbGuard(path.clone());
    let mut store = SqliteHyperGraph::open(&path).expect("open store");
    let expected_muts = seed_seven_mut_sites(&mut store);

    let mut cursor = KeysetCursor::new(3);
    let mut seen_edges = BTreeSet::new();
    let mut seen_muts = BTreeSet::new();
    let mut page_sizes = Vec::new();
    loop {
        let page = store.query_mut_sites_page(&cursor).expect("query page");
        page_sizes.push(page.items.len());
        for row in &page.items {
            assert!(
                seen_edges.insert(row.edge_id.clone()),
                "duplicate edge_id across pages"
            );
            seen_muts.insert(row.mut_key.clone());
        }
        if !page.has_more {
            assert!(page.next_cursor.is_none());
            break;
        }
        cursor = KeysetCursor::after(page.next_cursor.expect("next cursor"), 3);
    }
    assert_eq!(page_sizes, vec![3, 3, 1]);
    assert_eq!(seen_muts, expected_muts);

    let exact = store
        .query_mut_sites_page(&KeysetCursor::new(7))
        .expect("exact boundary");
    assert_eq!(exact.items.len(), 7);
    assert!(!exact.has_more);
    assert!(exact.next_cursor.is_none());

    let alpha_muts =
        discover_schemata_mutants(&store, &["alpha".to_string()]).expect("discover alpha");
    assert_eq!(alpha_muts.len(), 4);
    assert!(alpha_muts.iter().all(|m| m.unit == "alpha"));
}

#[test]
fn query_vectors_page_streams_by_kind() {
    let path = temp_db_path("vectors_page");
    let _guard = TempDbGuard(path.clone());
    let mut store = SqliteHyperGraph::open(&path).expect("open store");

    let mut recs = Vec::new();
    for i in 0..5usize {
        recs.push(NodeVectorRecord {
            node_key: format!("fn:src/a.rs::f{i}"),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: [i8::try_from(i + 1).unwrap_or(1); 64],
            body_t2_hash: format!("hash{i}"),
        });
    }
    recs.push(NodeVectorRecord {
        node_key: "mut:src/a.rs::m0".to_string(),
        vec_kind: "mut_site_v1".to_string(),
        qvec: [7i8; 64],
        body_t2_hash: String::new(),
    });
    store.flush_vectors(&recs).expect("flush vectors");

    let mut cursor = KeysetCursor::new(2);
    let mut keys = BTreeSet::new();
    let mut pages = 0usize;
    loop {
        let page = store
            .query_vectors_page(VEC_KIND_FN_STRUCT, &cursor)
            .expect("query vector page");
        pages += 1;
        for row in &page.items {
            assert_eq!(row.vec_kind, VEC_KIND_FN_STRUCT);
            assert!(keys.insert(row.node_key.clone()));
        }
        if !page.has_more {
            break;
        }
        cursor.after_id = page.next_cursor;
    }
    assert_eq!(pages, 3);
    assert_eq!(keys.len(), 5);
}

#[test]
fn batch_writer_empty_and_nodes_only_flush() {
    let path = temp_db_path("batch_nodes_only");
    let _guard = TempDbGuard(path.clone());
    let mut store = SqliteHyperGraph::open(&path).expect("open store");
    let mut writer = HypergraphBatchWriter::new(&mut store).expect("writer");

    let empty = writer.flush().expect("empty flush");
    assert_eq!(empty.edges_written, 0);
    assert_eq!(empty.nodes_written, 0);

    let standalone_id = writer.intern_node("standalone:node");
    assert_eq!(standalone_id.len(), 36);
    let nodes_only = writer.flush().expect("nodes-only flush");
    assert_eq!(nodes_only.nodes_written, 1);
    assert_eq!(nodes_only.edges_written, 0);
    assert_eq!(writer.pending_node_count(), 0);

    let second = writer.flush().expect("idempotent second flush");
    assert_eq!(second.nodes_written, 0);
    assert_eq!(second.edges_written, 0);
    assert_eq!(second.incidences_written, 0);
}

#[test]
fn batch_writer_chunked_atomicity_dedup_and_parity() {
    let path_batch = temp_db_path("batch_parity_a");
    let path_direct = temp_db_path("batch_parity_b");
    let _guard_a = TempDbGuard(path_batch.clone());
    let _guard_b = TempDbGuard(path_direct.clone());

    let mut store_batch = SqliteHyperGraph::open(&path_batch).expect("open batch store");
    let store_direct = SqliteHyperGraph::open(&path_direct).expect("open direct store");

    let edge_count = BATCH_EDGE_CHUNK_SIZE + 11;
    let stats = {
        let mut writer = HypergraphBatchWriter::new(&mut store_batch).expect("writer");
        for i in 0..edge_count {
            let file_k = format!("file:crates/c/src/f{i}.rs");
            let sha_k = format!("file_sha:sha{i}");
            let eid = writer.queue_edge(
                &[EDGE_IDX_FILE, &file_k, "lang:rust", "crate:c", &sha_k],
                10,
                20,
            );
            assert_eq!(eid.len(), 36);
            store_direct
                .record_edge(
                    &[EDGE_IDX_FILE, &file_k, "lang:rust", "crate:c", &sha_k],
                    10,
                    20,
                )
                .expect("record direct");
        }
        assert_eq!(writer.pending_edge_count(), edge_count);
        assert!(writer.pending_node_count() > edge_count);
        let flushed = writer.flush().expect("flush batch");
        assert_eq!(writer.pending_node_count(), 0);
        assert_eq!(writer.pending_edge_count(), 0);
        let repeat = writer.flush().expect("repeat flush");
        assert_eq!(repeat.incidences_written, 0);
        flushed
    };

    assert_eq!(stats.edges_written, edge_count);
    assert_eq!(stats.incidences_written, edge_count * 5);

    let s_batch = store_batch.stats().expect("batch stats");
    let s_direct = store_direct.stats().expect("direct stats");
    assert_eq!(s_batch.nodes, s_direct.nodes);
    assert_eq!(s_batch.edges, s_direct.edges);
    assert_eq!(s_batch.incidence, s_direct.incidence);
    assert_eq!(s_batch.indexed_files, s_direct.indexed_files);
    assert_flush_graph_deduplicates(&mut store_batch, s_batch.nodes, s_batch.edges);
}

fn assert_flush_graph_deduplicates(store: &mut SqliteHyperGraph, prev_nodes: u64, prev_edges: u64) {
    let mut g = HyperGraph::new();
    g.add_edge(
        &[
            EDGE_IDX_FILE,
            "file:crates/c/src/f0.rs",
            "lang:rust",
            "crate:c",
            "file_sha:sha0",
        ],
        1,
        1,
    );
    store.flush_graph(&g).expect("flush hypergraph");
    let after = store.stats().expect("after stats");
    assert_eq!(after.nodes, prev_nodes);
    assert_eq!(after.edges, prev_edges + 1);
}

#[test]
fn optimized_closure_sha_and_brace_buckets() {
    let path = temp_db_path("optimized_closure_buckets");
    let _guard = TempDbGuard(path.clone());
    let mut store = SqliteHyperGraph::open(&path).expect("open store");

    let mut writer = store.batch_writer().expect("writer");
    writer.queue_edge(
        &[
            EDGE_IDX_FILE,
            "file:crates/a/src/lib.rs",
            "lang:rust",
            "crate:a",
            "file_sha:aaa111",
            "loc_bucket:ok",
        ],
        20,
        0,
    );
    writer.queue_edge(
        &[
            EDGE_IDX_FILE,
            "file:crates/b/src/lib.rs",
            "lang:rust",
            "crate:b",
            "file_sha:bbb222",
            "loc_bucket:ok",
        ],
        15,
        0,
    );
    writer.queue_edge(&["idx:dep", "crate:a", "crate:b"], 1, 0);
    writer.queue_edge(
        &[
            EDGE_IDX_FN,
            "file:crates/a/src/lib.rs",
            "fn:crates/a/src/lib.rs::hot_fn",
            "cc_bucket:over_15",
            "fnlen_bucket:over_80",
            "nesting_bucket:over_4",
        ],
        19,
        95,
    );
    writer.queue_edge(
        &[
            EDGE_IDX_FN,
            "file:crates/a/src/lib.rs",
            "fn:crates/a/src/lib.rs::clean_fn",
            "cc_bucket:ok",
            "fnlen_bucket:ok",
            "nesting_bucket:ok",
        ],
        3,
        10,
    );
    writer.flush().expect("flush fixtures");

    assert_eq!(
        store
            .stored_file_sha("file:crates/a/src/lib.rs")
            .expect("stored sha"),
        Some("file_sha:aaa111".to_string())
    );

    let digest_a = store.crate_closure_digest("a").expect("digest a");
    let digest_b = store.crate_closure_digest("b").expect("digest b");
    assert_eq!(digest_a.len(), 64);
    assert_ne!(digest_a, digest_b);

    let advisories =
        collect_heuristic_fn_advisories(&store, std::path::Path::new(".")).expect("advisories");
    assert_eq!(advisories.len(), 3);
    assert!(
        advisories
            .iter()
            .all(|v| v.subject == "fn:crates/a/src/lib.rs::hot_fn")
    );
}

#[test]
fn optimized_gc_memos_and_delete_file_vectors() {
    let path = temp_db_path("optimized_gc_vecs");
    let _guard = TempDbGuard(path.clone());
    let mut store = SqliteHyperGraph::open(&path).expect("open store");

    let mut writer = store.batch_writer().expect("writer");
    writer.queue_edge(
        &[
            "pass:check",
            "subject:fn:a",
            "compiler:new_sha",
            "out:o1",
            "status:ok",
            "in:i1",
        ],
        1,
        5,
    );
    writer.queue_edge(
        &[
            "pass:check",
            "subject:fn:b",
            "compiler:old_sha",
            "out:o2",
            "status:ok",
            "in:i2",
        ],
        1,
        5,
    );
    writer.flush().expect("flush compiler edges");

    let memos = store.hydrate_query_memos("new_sha").expect("hydrate memos");
    assert_eq!(
        memos.get("check:fn:a"),
        Some(&("i1".to_string(), "o1".to_string()))
    );
    let (removed_edges, removed_nodes) = store.gc_stale_edges("new_sha").expect("gc stale");
    assert_eq!(removed_edges, 1);
    assert!(removed_nodes >= 1);

    store
        .flush_vectors(&[
            NodeVectorRecord {
                node_key: "fn:crates/a/src/lib.rs::hot_fn".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: [2i8; 64],
                body_t2_hash: "h1".to_string(),
            },
            NodeVectorRecord {
                node_key: "fn:crates/b/src/lib.rs::keep_fn".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: [3i8; 64],
                body_t2_hash: "h2".to_string(),
            },
        ])
        .expect("flush vecs");
    let deleted = store
        .delete_file_vectors("crates/a/src/lib.rs")
        .expect("delete file vectors");
    assert_eq!(deleted, 1);
    assert_eq!(store.vector_count().expect("vector count"), 1);
}

#[test]
fn legacy_schema_migrates_snapshot_columns_and_drops_redundant_index() {
    let path = temp_db_path("legacy_migrate");
    let _guard = TempDbGuard(path.clone());
    {
        let conn = rusqlite::Connection::open(&path).expect("open raw sqlite");
        conn.execute_batch(
            "CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER);
             CREATE INDEX incidence_by_node ON incidence(node_id, edge_id);
             CREATE TABLE graph_snapshots (
                 snap_id TEXT PRIMARY KEY,
                 created_at TEXT NOT NULL,
                 edges_json TEXT NOT NULL,
                 vectors_json TEXT NOT NULL
             );",
        )
        .expect("seed legacy schema");
    }
    let store = SqliteHyperGraph::open(&path).expect("reopen with migration");
    let migrated_cols: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('graph_snapshots') \
             WHERE name IN ('git_commit', 'compiler_digest', 'schema_version', 'index_digest', 'merkle_root')",
            [],
            |r| r.get(0),
        )
        .expect("check migrated columns");
    assert_eq!(migrated_cols, 5);
    let legacy_idx: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='incidence_by_node'",
            [],
            |r| r.get(0),
        )
        .expect("check dropped legacy index");
    assert_eq!(legacy_idx, 0);
}

#[test]
fn queries_and_writers_propagate_sqlite_errors_fail_closed() {
    let path = temp_db_path("error_propagation");
    let _guard = TempDbGuard(path.clone());
    let mut store = SqliteHyperGraph::open(&path).expect("open store");
    store
        .conn()
        .execute_batch(
            "DROP TABLE incidence; DROP TABLE node_vectors; DROP TABLE edges; DROP TABLE nodes;",
        )
        .expect("drop tables");

    assert!(
        store
            .query_mut_sites_page(&KeysetCursor::default())
            .is_err()
    );
    assert!(
        store
            .query_vectors_page(VEC_KIND_FN_STRUCT, &KeysetCursor::default())
            .is_err()
    );
    assert!(store.batch_writer().is_err());
    assert!(store.stats().is_err());
    assert!(store.stored_file_sha("file:a.rs").is_err());
    assert!(store.gc_stale_edges("sha").is_err());
    assert!(store.delete_file_vectors("a.rs").is_err());
    assert!(store.delete_static_file_edges("file:a.rs").is_err());
    assert!(store.hydrate_query_memos("sha").is_err());
    assert!(
        store
            .flush_vectors(&[NodeVectorRecord {
                node_key: "fn:a.rs::f".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: [1i8; 64],
                body_t2_hash: "h".to_string(),
            }])
            .is_err()
    );
}

#[test]
fn vector_and_query_error_propagation_fail_closed() {
    let path = temp_db_path("error_propagation_more");
    let _guard = TempDbGuard(path.clone());
    let store = SqliteHyperGraph::open(&path).expect("open store");
    store
        .conn()
        .execute_batch(
            "DROP TABLE incidence; DROP TABLE node_vectors; DROP TABLE edges; DROP TABLE nodes;",
        )
        .expect("drop tables");

    assert!(store.indexed_file_shas().is_err());
    assert!(store.parser_coverage().is_err());
    assert!(store.query_callee_summaries().is_err());
    assert!(store.crate_closure_digest("a").is_err());
    assert!(store.vector_count().is_err());
    assert!(store.query_type2_clones(5).is_err());
    assert!(store.query_type3_clones(0.5, 5).is_err());
    assert!(store.query_supply_chain().is_err());
    assert!(store.query_fuzz_crashes().is_err());
}

#[test]
fn sqlite_storage_config_toml_builders_and_open_with_config() {
    let parsed = SqliteStorageConfig::from_toml_str(
        "cache_size_kib = -32768\nbatch_chunk_size = 32\ndefault_page_size = 128\n",
    )
    .expect("parse partial toml config");
    assert_eq!(parsed.cache_size_kib, -32_768);
    assert_eq!(parsed.batch_chunk_size, 32);
    assert_eq!(parsed.default_page_size, 128);
    assert_eq!(parsed.mmap_size_bytes, SQLITE_MMAP_SIZE_BYTES);
    assert_eq!(parsed.max_page_size, MAX_PAGE_SIZE);

    let custom = SqliteStorageConfig::default()
        .with_cache_size_kib(-16_384)
        .with_mmap_size_bytes(67_108_864)
        .with_batch_chunk_size(0)
        .with_page_bounds(500, 200);
    assert_eq!(custom.cache_size_kib, -16_384);
    assert_eq!(custom.mmap_size_bytes, 67_108_864);
    assert_eq!(custom.batch_chunk_size, 1);
    assert_eq!(custom.max_page_size, 200);
    assert_eq!(custom.default_page_size, 200);

    let path = temp_db_path("custom_config");
    let _guard = TempDbGuard(path.clone());
    let store = SqliteHyperGraph::open_with_config(&path, custom.clone()).expect("open custom");
    assert_eq!(store.config(), &custom);
    let cache_size: i64 = store
        .conn()
        .query_row("PRAGMA cache_size", [], |r| r.get(0))
        .expect("pragma cache_size");
    assert_eq!(cache_size, -16_384);
}
