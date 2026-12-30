#![forbid(unsafe_code)]
//! Targeted mutation-killing tests for `repo_index/metrics.rs`, `repo_index/gates.rs`,
//! and `sqlite_store/vectors.rs`.

use prpl_constants::graph::{HYPERVEC_DIM, VEC_KIND_FN_STRUCT};
use prpl_query::repo_index::{index_repo, run_quality_gates};
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_query::vector_embed::NodeVectorRecord;
use prpl_test_support::minimal_workspace_manifest;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prpl_sv_{tag}_{}", prpl_query::uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn metrics_and_gates_detect_c11_and_js_unsafe_sinks_and_private_keys() {
    let tmp = TempDir::new("sinks");
    let root = tmp.path();
    std::fs::create_dir_all(root.join("crates")).unwrap();
    let ws_toml = format!(
        "{}\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&[])
    );
    std::fs::write(root.join("Cargo.toml"), ws_toml).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();

    // C11 file: first occurrence preceded by `_` (ignored), second is a real banned call (`strcpy(`).
    std::fs::write(
        root.join("src/bad.c"),
        "void f(char *a, char *b) {\n    my_strcpy(a, b); strcpy(a, b);\n}\n",
    )
    .unwrap();
    // Safe C11 file: only alphanumeric/underscore-prefixed names, must NOT trigger.
    std::fs::write(
        root.join("src/safe.c"),
        "void g(char *a, char *b) {\n    safe1strcpy(a, b);\n    my_sprintf(a, b);\n}\n",
    )
    .unwrap();
    // JS file with eval( and TS file with document.write(, plus safe my_eval(.
    std::fs::write(
        root.join("src/bad.js"),
        "function h(x) { return eval(x); }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/bad.ts"),
        "export function w(s: string) { document.write(s); }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/safe.js"),
        "function s(x) { return my_eval(x); }\n",
    )
    .unwrap();

    // Private key header (real) vs partial header (not a private key).
    let begin_hdr = format!("-----BEGIN {}-----", "RSA PRIVATE KEY");
    std::fs::write(
        root.join("src/key.rs"),
        format!("const K: &str = \"{begin_hdr}\";\n"),
    )
    .unwrap();
    std::fs::write(
        root.join("src/not_key.rs"),
        "const H: &str = \"-----BEGIN CERTIFICATE-----\";\n",
    )
    .unwrap();

    let mut store = SqliteHyperGraph::open(&root.join("g.sqlite")).unwrap();
    let _ = index_repo(&mut store, root).unwrap();
    let report = run_quality_gates(&store, root, "comp1").unwrap();
    assert!(!report.passed);

    let has_v = |rule: &str, subj_substr: &str, detail_substr: &str| {
        report.violations.iter().any(|v| {
            v.rule == rule && v.subject.contains(subj_substr) && v.detail.contains(detail_substr)
        })
    };

    assert!(has_v("security_sink", "src/bad.c", "c11_banned_unsafe_api"));
    assert!(!has_v(
        "security_sink",
        "src/safe.c",
        "c11_banned_unsafe_api"
    ));
    assert!(has_v("security_sink", "src/bad.js", "js_unsafe_sink"));
    assert!(has_v("security_sink", "src/bad.ts", "js_unsafe_sink"));
    assert!(!has_v("security_sink", "src/safe.js", "js_unsafe_sink"));
    assert!(has_v("secret", "src/key.rs", "hardcoded_private_key"));
    assert!(!has_v("secret", "src/not_key.rs", "hardcoded_private_key"));
}

fn seed_incremental_clone_vectors(store: &mut SqliteHyperGraph) {
    let mut v1 = [0i8; HYPERVEC_DIM];
    let mut v2 = [0i8; HYPERVEC_DIM];
    for i in 0..16 {
        v1[i] = 100;
        v2[i] = if i == 0 { 99 } else { 100 };
    }
    let zero_v = [0i8; HYPERVEC_DIM];
    store
        .flush_vectors(&[
            NodeVectorRecord {
                node_key: "fn:a.rs::f1".to_owned(),
                vec_kind: VEC_KIND_FN_STRUCT.to_owned(),
                qvec: v1,
                body_t2_hash: "h1".to_owned(),
            },
            NodeVectorRecord {
                node_key: "fn:b.rs::f2".to_owned(),
                vec_kind: VEC_KIND_FN_STRUCT.to_owned(),
                qvec: v2,
                body_t2_hash: "h2".to_owned(),
            },
            NodeVectorRecord {
                node_key: "fn:c.rs::zero".to_owned(),
                vec_kind: VEC_KIND_FN_STRUCT.to_owned(),
                qvec: zero_v,
                body_t2_hash: "h3".to_owned(),
            },
        ])
        .unwrap();
}

#[test]
fn query_incremental_clones_validates_bounds_and_handles_zero_vectors() {
    let tmp = TempDir::new("inc_clones");
    let mut store = SqliteHyperGraph::open(&tmp.path().join("g.sqlite")).unwrap();

    for bad in [f32::NAN, f32::INFINITY, -1.01, 1.01] {
        let err = store.query_incremental_clones(&[], bad, 10).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput, "bad={bad}");
    }
    seed_incremental_clone_vectors(&mut store);

    let at_one = store
        .query_incremental_clones(&["fn:a.rs::f1".to_owned()], 1.0, 10)
        .unwrap();
    assert_eq!((at_one.scanned_functions, at_one.total_functions), (1, 3));

    let rep = store
        .query_incremental_clones(&["fn:a.rs::f1".to_owned()], 0.90, 10)
        .unwrap();
    assert_eq!(rep.clusters.len(), 1);
    let pair = &rep.clusters[0];
    assert!(pair.members.iter().any(|m| m == "fn:a.rs::f1"));
    assert!(pair.members.iter().any(|m| m == "fn:b.rs::f2"));
    assert!(pair.similarity > 0.99);

    assert!(
        store
            .query_incremental_clones(&["fn:a.rs::f1".to_owned()], 0.90, 0)
            .unwrap()
            .clusters
            .is_empty()
    );
    assert!(
        store
            .query_incremental_clones(&[], 0.90, 10)
            .unwrap()
            .clusters
            .is_empty()
    );

    let both = store
        .query_incremental_clones(
            &["fn:a.rs::f1".to_owned(), "fn:b.rs::f2".to_owned()],
            0.90,
            10,
        )
        .unwrap();
    assert_eq!(both.clusters.len(), 1);
    assert_eq!(both.clusters[0].scanned_functions, 2);
}
