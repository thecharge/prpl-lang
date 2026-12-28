//! Round-3 mutation-killing tests across `pipeline`, `lib`, `vector_embed`,
//! `repo_index/{metrics,gates,walker,mod}`, `loop_leak`, `hypervec_analysis`,
//! `sqlite_store/{vectors,cache,mod}`, and `mutate_engine/{runner,discover}`.
#![forbid(unsafe_code)]
#![cfg(not(target_arch = "wasm32"))]

use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_CALL_IN_LOOP, EDGE_IDX_DEP, EDGE_IDX_EXT_DEP, EDGE_IDX_FN,
    EDGE_IDX_FN_ALLOC, EDGE_IDX_FN_CALL, EDGE_IDX_FORMAL, EDGE_IDX_LOOP,
    EDGE_IDX_LOOP_REWIND_STATUS, EDGE_IDX_MUT_SITE, EDGE_IDX_SECURITY, EDGE_IDX_STRIDE,
    OWNERSHIP_TOML_REL, STRIDE_TOML_REL, VEC_KIND_FN_STRUCT, VEC_KIND_MUT_SITE,
};
use prpl_query::hypervec_analysis::{
    FuzzTraceRecord, compute_temporal_drift, ingest_fuzz_trace, propagate_risk, rank_fuzz_targets,
    record_snapshot,
};
use prpl_query::loop_leak::check_loop_memory_leaks;
use prpl_query::mutate_engine::run_bundled_mutations_with_options;
use prpl_query::pipeline::{CacheMatrixKey, index_prpl_source_with_vectors};
use prpl_query::repo_index::{index_repo, run_quality_gates};
use prpl_query::sqlite_store::MutantRunRecord;
use prpl_query::vector_embed::{NodeVectorRecord, embed_function_struct};
use prpl_query::{HyperGraph, QueryDb, SqliteHyperGraph, default_repo_hypergraph_path};
use prpl_test_support::{TempWorkspace, minimal_manifest, minimal_workspace_manifest};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

const BRACE_RUST_FIXTURE: &str = r#"
pub fn multi_line_sig(
    x: i32,
) -> i32 {
    * fn comment_fake() { if x == 1 && x == 2 { } }
    fn inner_ignored() { let _ = 1; }
    let a = x *
        2;
    if x > 0 { a } else { 0 }
}
pub fn nest_single_line_ok(x: i32) -> i32 {
    if x > 0 { if x > 1 { if x > 2 {
        if x > 3 { return 1; }
        if x > 4 { return 2; }
    } } }
    0
}
pub fn nest_no_brace_ok(x: i32) -> i32 {
    if x > 0
        && x > 1
    {
        if x > 2
            && x > 3
        { return 1; }
    }
    0
}
pub fn nest_match_else_peak(x: i32) -> i32 {
    if x > 0 { 1 } else {
        match x {
            _ => {
                if x > 1 {
                    ""   if x > 2 {
                        else { return 9; }
                    }
                }
            }
        }
    }
    if x == 0 { return 0; }
    0
}
pub fn char_and_lifetime<'a>(s: &'a str) -> usize {
    let _u = "unterminated string { if x && y
    let _q = "escaped \" if a && b";
    let _c1 = '{';if s.len() > 1 { return 1; }
    let _c2 = '\'';if s.len() > 2 { return 2; }
    let _c3 = 'a
    s.len()
}
"#;

const PY_FIXTURE: &str = r"def ():
    pass
def first_fn(x):
    # if x and y or z:
    if x:
        return 1
    return 0
def second_fn(a):
    def nested_ok(b):
        return b + 1
    return nested_ok(a)
class Box:
    def deep_method(self, x):
        if x:
            if x:
                if x:
                    if x:
                        if x:
                            return 5
        return 1
class Outer:
    class Inner:
        def indented_ok(self, x):
            return x
";

const LOOP_EXPRS_FIXTURE: &str = r"
use `std/mem`
fn local_id(x: int[]): int { return x[0] }
fn get_fn(x: int[]): fn(int[]): int { return local_id }
fn list_and_for_val(): int {
    for i in 0..2 { let _ = [[1]] }
    let _ = for i in 0..2 { i }
    return 0
}
fn pipe_and_bin_and_or(): int {
    let _ = [1] |> local_id
    let _ = [1] == [2]
    let _ = ([1]) or [2]
    let _ = local_id([1]) + local_id([2])
    return 0
}
fn index_ternary_record_str(): int {
    let _ = ([1])[[2][0]]
    let _ = ([1][0] > 0)? [2]: [3]
    let _ = { a: [1] }
    let _ = `plain text`
    let _ = `val={[1][0]}`
    return 0
}
fn iter_while_memlimit_and_calls(): int {
    for x in [1, 2] { let _ = x }
    for x in 0..2 { let _ = x }
    for [1][0] < 0 { let _ = 1 }
    mem.limit(2<MB>) { let _ = local_id([1]) }
    let _ = get_fn([1])([2])
    let _ = ext_unknown([1])
    return 0
}
";

const LOOP_BLOCKERS_FIXTURE: &str = r"
use `std/queue`
use `std/map`
use `std/text`
fn local_clean_and_managed(): int {
    let mut ring_typed: Ring<int> = queue.ring(4)
    let mut ring_ref = queue.ring
    let mut other = [0]
    for i in 0..3 {
        let mut loc = [i]
        loc = [i + 1]
        ring_typed = [i]
        ring_typed.push(i)
        ring_ref.push(i)
        queue.push(ring_typed, i)
        let _ = other.len()
        if i == 2 { return 1 }
    }
    return 0
}
fn outer_assign_and_index(): int {
    let mut outer = [0]
    for i in 0..3 { outer = [i] }
    for i in 0..3 { outer[0] = i }
    return 0
}
fn call_alloc_classifiers(x: int): text {
    let _ = clone(x)
    let _ = x.clone()
    let _ = map.new()
    let t = text.concat(`a`, `b`)
    let _ = plain_noop(x)
    return t
}
";

fn open_store(ws: &TempWorkspace) -> SqliteHyperGraph {
    SqliteHyperGraph::open(&ws.path().join("graph.sqlite")).expect("open sqlite hypergraph")
}

fn query_fn_map(store: &SqliteHyperGraph) -> BTreeMap<String, (String, String, String, i64)> {
    let sql = "SELECT CAST(n2.key AS TEXT), CAST(n3.key AS TEXT), CAST(n4.key AS TEXT), \
               CAST(n5.key AS TEXT), e.samples FROM edges e \
               JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 \
               JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1 \
               JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2 \
               JOIN nodes n2 ON n2.id = i2.node_id \
               JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3 \
               JOIN nodes n3 ON n3.id = i3.node_id \
               JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4 \
               JOIN nodes n4 ON n4.id = i4.node_id \
               JOIN incidence i5 ON i5.edge_id = e.id AND i5.position = 5 \
               JOIN nodes n5 ON n5.id = i5.node_id ORDER BY 1";
    let mut stmt = store.conn().prepare(sql).expect("prep fn");
    stmt.query_map([EDGE_IDX_FN.as_bytes()], |r| {
        Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
    })
    .expect("q fn")
    .map(|r| r.expect("row"))
    .collect()
}

fn query_edge_pairs(
    store: &SqliteHyperGraph,
    kind: &str,
    pos_a: i64,
    pos_b: i64,
) -> Vec<(String, String)> {
    let sql = "SELECT CAST(na.key AS TEXT), CAST(nb.key AS TEXT) FROM edges e \
               JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 \
               JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1 \
               JOIN incidence ia ON ia.edge_id = e.id AND ia.position = ?2 \
               JOIN nodes na ON na.id = ia.node_id \
               JOIN incidence ib ON ib.edge_id = e.id AND ib.position = ?3 \
               JOIN nodes nb ON nb.id = ib.node_id ORDER BY 1, 2";
    let mut stmt = store.conn().prepare(sql).expect("prep pairs");
    stmt.query_map(rusqlite::params![kind.as_bytes(), pos_a, pos_b], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
    .expect("q pairs")
    .map(|r| r.expect("row"))
    .collect()
}

fn count_edges_by_kind(store: &SqliteHyperGraph, kind: &str) -> i64 {
    store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM incidence i JOIN nodes n ON n.id = i.node_id \
             WHERE i.position = 0 AND n.key = ?1",
            [kind.as_bytes()],
            |r| r.get(0),
        )
        .expect("count kind")
}

fn setup_workspace_manifests(ws: &TempWorkspace, crates: &[&str]) {
    let members: Vec<String> = crates.iter().map(|c| format!("crates/{c}")).collect();
    let refs: Vec<&str> = members.iter().map(String::as_str).collect();
    let ws_toml = format!(
        "{}\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&refs)
    );
    ws.write_file("Cargo.toml", &ws_toml);
    for c in crates {
        let ct = format!(
            "{}\n[lints]\nworkspace = true\n",
            minimal_manifest(c, "0.1.0")
        );
        ws.write_file(&format!("crates/{c}/Cargo.toml"), &ct);
    }
    ws.write_file(STRIDE_TOML_REL, "[controls]\nSTRIDE_001 = \"ok\"\n");
    ws.write_file("formal/proof.smt2", "(check-sat)\n");
}

fn make_matrix_key() -> CacheMatrixKey {
    CacheMatrixKey {
        target_triple: "x86_64-unknown-linux-musl".to_string(),
        opt_level: 2,
        mem_engine: "tree".to_string(),
        backend: "c11".to_string(),
        sanitize: false,
        tsan: false,
        small: false,
        deterministic: true,
        compiler_sha: "sha-abc".to_string(),
    }
}

fn make_vec(node_key: &str, qvec: [i8; 64], hash: &str) -> NodeVectorRecord {
    NodeVectorRecord {
        node_key: node_key.to_string(),
        vec_kind: VEC_KIND_FN_STRUCT.to_string(),
        qvec,
        body_t2_hash: hash.to_string(),
    }
}

fn high_cc_fn(lang: &str, name: &str) -> String {
    let mut s = if lang == "rs" {
        format!("pub fn {name}(x: i32) -> i32 {{\n    let mut n = 0;\n")
    } else {
        format!("fn {name}(x: int): int {{\n    let mut n = 0\n")
    };
    for i in 0..18 {
        if lang == "rs" {
            let _ = writeln!(s, "    if x == {i} {{ n += 1; }}");
        } else {
            let _ = writeln!(s, "    if x == {i} {{ n = n + 1 }}");
        }
    }
    s.push_str(if lang == "rs" {
        "    n\n}\n"
    } else {
        "    return n\n}\n"
    });
    s
}

fn git_ok(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run git");
    assert!(out.status.success(), "git {args:?} failed");
}

#[test]
fn pipeline_cache_matrix_key_lib_path_and_prpl_ast_vectors() {
    let repo_path = default_repo_hypergraph_path(Path::new("/tmp/prpl-repo"));
    assert_eq!(
        repo_path,
        Path::new("/tmp/prpl-repo").join(prpl_constants::graph::DEFAULT_REPO_GRAPH_REL)
    );

    let base = make_matrix_key();
    let d0 = base.digest("fn main() { }");
    assert_eq!(d0.len(), 64);
    let mut payload = b"prpl-matrix-v1:".to_vec();
    for p in ["sha-abc", "x86_64-unknown-linux-musl", "tree", "c11"] {
        payload.extend_from_slice(p.as_bytes());
        payload.push(0);
    }
    payload.extend_from_slice(&[2, 0, 0, 0, 1, 0]);
    payload.extend_from_slice(b"fn main() { }");
    assert_eq!(d0, QueryDb::digest_bytes(&payload));
    assert_ne!(d0, base.digest("fn main() { 1 }"));

    let mut k1 = base.clone();
    k1.compiler_sha = "ab".to_string();
    k1.target_triple = "c".to_string();
    let mut k2 = base.clone();
    k2.compiler_sha = "a".to_string();
    k2.target_triple = "bc".to_string();
    assert_ne!(k1.digest("x"), k2.digest("x"));

    let mut k_opt = base.clone();
    k_opt.opt_level = 3;
    let mut k_addr_san = base.clone();
    k_addr_san.sanitize = true;
    let mut k_thread_san = base.clone();
    k_thread_san.tsan = true;
    let mut k_small = base.clone();
    k_small.small = true;
    let mut k_det = base.clone();
    k_det.deterministic = false;
    for alt in [k_opt, k_addr_san, k_thread_san, k_small, k_det] {
        assert_ne!(d0, alt.digest("fn main() { }"));
    }

    let src = "fn f(a: int, b: int): int {\nlet x = a + b\nlet y = x + 1\n\
               let z = y + 2\nif a == b {\nreturn z\n}\nreturn y\n}\n";
    let mut graph = HyperGraph::new();
    let mut vectors = Vec::new();
    let _ = index_prpl_source_with_vectors(&mut graph, &mut vectors, "src/sample.prpl", src);
    assert!(vectors.iter().any(|v| v.vec_kind == VEC_KIND_MUT_SITE));
    let fn_vec = vectors
        .iter()
        .find(|v| v.vec_kind == VEC_KIND_FN_STRUCT && v.node_key == "fn:src/sample.prpl::f")
        .expect("fn vec");
    let (exp_q, exp_h) = embed_function_struct(src.trim_end(), 2, 9, 1);
    assert_eq!(
        (fn_vec.qvec, fn_vec.body_t2_hash.as_str()),
        (exp_q, exp_h.as_str())
    );

    let mut_edges: Vec<_> = graph
        .edges()
        .filter(|e| graph.node_key(&e.nodes[0]) == Some(EDGE_IDX_MUT_SITE.as_bytes()))
        .collect();
    assert!(!mut_edges.is_empty());
    for e in mut_edges {
        let mid = graph.node_key(&e.nodes[5]).expect("mut_id");
        assert_eq!(mid.len(), "mut_id:".len() + 16);
    }
}

#[test]
fn vector_embed_exact_bigram_underscore_escape_and_fnv_kills() {
    let (_, h_under) = embed_function_struct("_1 + 2", 1, 1, 1);
    let (_, h_alpha) = embed_function_struct("a1 + 2", 1, 1, 1);
    let (_, h_num) = embed_function_struct("1 + 2", 1, 1, 1);
    assert_eq!(h_under, h_alpha);
    assert_ne!(h_under, h_num);

    let (_, h_esc) = embed_function_struct(r#""a\" + 1""#, 1, 1, 1);
    let (_, h_plain) = embed_function_struct(r#""x""#, 1, 1, 1);
    let (_, h_unquoted) = embed_function_struct(r#""a" + 1"#, 1, 1, 1);
    assert_eq!(h_esc, h_plain);
    assert_ne!(h_esc, h_unquoted);
    assert_eq!(embed_function_struct("\"\\", 1, 1, 1).1, h_plain);

    let (q1, _) = embed_function_struct("if for while match return let mut fn", 1, 1, 1);
    let (q2, _) = embed_function_struct("fn mut let return match while for if", 1, 1, 1);
    assert_ne!(&q1[32..48], &q2[32..48]);
    assert!(q1[0..32].iter().filter(|&&v| v > 0).count() >= 5);
}

#[test]
fn metrics_brace_lang_boundaries_comments_chars_and_nesting() {
    let ws = TempWorkspace::new("metrics_brace_r3");
    setup_workspace_manifests(&ws, &["demo"]);
    ws.write_file("scripts/helper.sh", "fn fake_sh() {\n  if true { }\n}\n");
    ws.write_file(
        "crates/demo/src/app.js",
        "#[cfg(test)]\nfunction () { return 1; }\nfunction after_cfg(x) {\n  return x;\n}\n",
    );
    ws.write_file(
        "crates/demo/src/helper.c",
        "struct SkipNoParen { int a; };\nif (x) {\n  return 1;\n}\n\
         for (int i = 0; i < 1; i++) {\n  break;\n}\n\
         int bad-name(int x) {\n  return x;\n}\nint good_c_fn(int x) {\n  return x;\n}\n",
    );
    ws.write_file("crates/demo/src/lib.rs", BRACE_RUST_FIXTURE);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let by_name = query_fn_map(&store);

    assert!(
        !by_name
            .keys()
            .any(|k| k.contains("helper.sh") || k.ends_with("::"))
    );
    assert!(by_name.contains_key("fn:crates/demo/src/app.js::after_cfg"));
    assert!(by_name.contains_key("fn:crates/demo/src/helper.c::good_c_fn"));
    for absent in [
        "bad-name",
        "helper.c::if",
        "helper.c::for",
        "inner_ignored",
        "comment_fake",
    ] {
        assert!(
            !by_name.keys().any(|k| k.contains(absent)),
            "unexpected {absent}"
        );
    }
    assert_eq!(by_name["fn:crates/demo/src/lib.rs::multi_line_sig"].3, 2);
    assert_eq!(
        by_name["fn:crates/demo/src/lib.rs::nest_single_line_ok"].2,
        "nesting_bucket:ok"
    );
    assert_eq!(
        by_name["fn:crates/demo/src/lib.rs::nest_no_brace_ok"].2,
        "nesting_bucket:ok"
    );
    assert_eq!(
        by_name["fn:crates/demo/src/lib.rs::nest_match_else_peak"].2,
        "nesting_bucket:over_4"
    );
    assert_eq!(by_name["fn:crates/demo/src/lib.rs::char_and_lifetime"].3, 3);
}

#[test]
fn metrics_python_comments_nested_defs_and_relative_indent() {
    let ws = TempWorkspace::new("metrics_py_r3");
    setup_workspace_manifests(&ws, &["demo"]);
    ws.write_file("scripts/py_check.py", PY_FIXTURE);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let by_name = query_fn_map(&store);

    assert!(!by_name.keys().any(|k| k.ends_with("::")));
    assert_eq!(by_name["fn:scripts/py_check.py::first_fn"].3, 2);
    assert!(by_name.contains_key("fn:scripts/py_check.py::second_fn"));
    assert!(by_name.contains_key("fn:scripts/py_check.py::nested_ok"));
    assert_eq!(
        by_name["fn:scripts/py_check.py::deep_method"].2,
        "nesting_bucket:over_4"
    );
    assert_eq!(
        by_name["fn:scripts/py_check.py::indented_ok"].2,
        "nesting_bucket:ok"
    );

    let vec_hash = |key: &[u8]| -> String {
        store
            .conn()
            .query_row(
                "SELECT nv.body_t2_hash FROM node_vectors nv \
                 JOIN nodes n ON n.id = nv.node_id WHERE n.key = ?1",
                [key],
                |r| r.get(0),
            )
            .expect("vec hash")
    };
    assert_ne!(
        vec_hash(b"fn:scripts/py_check.py::first_fn"),
        vec_hash(b"fn:scripts/py_check.py::indented_ok")
    );
}

fn populate_gates_fixture(ws: &TempWorkspace) {
    setup_workspace_manifests(ws, &["demo"]);
    std::fs::create_dir_all(ws.path().join("crates/empty_dir")).expect("mkdir");
    let mut long_fn = String::from("pub fn long_low_cc() -> i32 {\n    let mut x = 0;\n");
    for _ in 0..85 {
        long_fn.push_str("    x += 1;\n");
    }
    long_fn.push_str("    x\n}\n");
    ws.write_file("crates/demo/src/lib.rs", &long_fn);
    let env_cc = format!(
        "{}\npub fn read_e() {{ let _ = std::env::var(\"RAW_KEY\"); }}\n",
        high_cc_fn("rs", "exempt_fn")
    );
    let paths = [
        "site/gen.rs",
        "web/pkg/gen.rs",
        "web/vendor/gen.rs",
        "crates/demo/src/vend/sub/v.rs",
    ];
    for p in paths {
        ws.write_file(p, &env_cc);
    }
    ws.write_file("editors/ext.rs", &high_cc_fn("rs", "ed_fn"));
    ws.write_file(
        "crates/demo/src/non_rs.py",
        "def f():\n    return std::env::var(\"K\")\n",
    );
    ws.write_prpl("examples/other_ex/hi.prpl", &high_cc_fn("prpl", "ok_ex"));
    ws.write_prpl(
        "examples/prpl_task/hi.prpl",
        &high_cc_fn("prpl", "bad_task"),
    );
    let vbytes = std::fs::read(ws.path().join("crates/demo/src/vend/sub/v.rs")).expect("read");
    let mut d = Sha256::new();
    d.update(b"crates/demo/src/vend/sub/v.rs\0");
    d.update(Sha256::digest(&vbytes));
    let good_sha = format!("{:x}", d.finalize());
    let own = format!(
        "[complexity]\n[[complexity.vendor]]\nscope = \"crates/demo/src/vend\"\n\
         sha256 = \"{good_sha}\"\n[[complexity.vendor]]\n\
         scope = \"crates/demo/src/no_sha.rs\"\nsha256 = \"\"\n"
    );
    ws.write_file(OWNERSHIP_TOML_REL, &own);
}

#[test]
fn gates_vendor_exemptions_buckets_env_reads_and_forbid_unsafe() {
    let ws = TempWorkspace::new("gates_r3");
    populate_gates_fixture(&ws);
    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let rep = run_quality_gates(&store, ws.path(), "c-r3").expect("gates");
    let adv = prpl_query::repo_index::collect_heuristic_fn_advisories(&store, ws.path())
        .expect("advisories");
    let has = |rule: &str, sub: &str| {
        rep.violations
            .iter()
            .chain(adv.iter())
            .any(|v| v.rule == rule && v.subject.contains(sub))
    };
    assert!(has("max_fn_lines", "long_low_cc") && !has("max_cc", "long_low_cc"));
    assert!(has("max_cc", "bad_task"));
    for ex in [
        "site/",
        "web/pkg/",
        "web/vendor/",
        "editors/",
        "other_ex/",
        "vend/",
        "non_rs.py",
    ] {
        assert!(
            !rep.violations.iter().any(|v| v.subject.contains(ex)),
            "leaked {ex}"
        );
    }
    assert!(!has("unsafe_forbid", "") && !has("vendor_digest_mismatch", ""));

    ws.write_file(
        OWNERSHIP_TOML_REL,
        "[complexity]\n[[complexity.vendor]]\nscope = \"crates/demo/src/vend\"\nsha256 = \"bad\"\n",
    );
    let bad = run_quality_gates(&store, ws.path(), "c-r3-bad").expect("bad sha");
    assert!(
        bad.violations
            .iter()
            .any(|v| v.rule == "vendor_digest_mismatch")
    );
    ws.write_file(OWNERSHIP_TOML_REL, "not valid toml [[[");
    let _ = run_quality_gates(&store, ws.path(), "c-r3-inv").expect("invalid toml");
    ws.write_file(OWNERSHIP_TOML_REL, "[other]\nkey = 1\n");
    let _ = run_quality_gates(&store, ws.path(), "c-r3-no-c").expect("no complexity");
}

#[test]
fn loop_leak_subexpr_visitors_and_exact_alloc_coverage() {
    let ws = TempWorkspace::new("loop_leak_exprs_r3");
    setup_workspace_manifests(&ws, &["demo"]);
    ws.write_prpl("examples/exprs/main.prpl", LOOP_EXPRS_FIXTURE);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let allocs = query_edge_pairs(&store, EDGE_IDX_FN_ALLOC, 2, 3);
    let cnt = |f: &str, k: &str| allocs.iter().filter(|(o, ak)| o == f && ak == k).count();

    for (fn_name, kind, exp) in [
        ("list_and_for_val", "alloc_kind:list", 3),
        ("pipe_and_bin_and_or", "alloc_kind:list", 7),
        ("index_ternary_record_str", "alloc_kind:list", 7),
        ("index_ternary_record_str", "alloc_kind:record", 1),
        ("index_ternary_record_str", "alloc_kind:text", 1),
        ("iter_while_memlimit_and_calls", "alloc_kind:list", 6),
    ] {
        let fkey = format!("fn:examples/exprs/main.prpl::{fn_name}");
        assert_eq!(cnt(&fkey, kind), exp, "{fn_name} {kind}");
    }

    let loops = query_edge_pairs(&store, EDGE_IDX_LOOP, 3, 4);
    for lk in [
        "loop_kind:for_range",
        "loop_kind:for_each",
        "loop_kind:while",
    ] {
        assert!(loops.iter().any(|(_, k)| k == lk), "missing {lk}");
    }
    let calls = query_edge_pairs(&store, EDGE_IDX_FN_CALL, 2, 3);
    assert!(
        calls
            .iter()
            .any(|(_, t)| t == "fn:examples/exprs/main.prpl::local_id")
    );
    assert!(calls.iter().any(|(_, t)| t == "fn_sym:ext_unknown"));
    let _ = query_edge_pairs(&store, EDGE_IDX_CALL_IN_LOOP, 2, 4);
}

#[test]
fn loop_leak_blockers_managed_vars_call_allocs_and_vendor_filter() {
    let ws = TempWorkspace::new("loop_leak_blockers_r3");
    setup_workspace_manifests(&ws, &["demo"]);
    ws.write_prpl("examples/blockers/main.prpl", LOOP_BLOCKERS_FIXTURE);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let statuses = query_edge_pairs(&store, EDGE_IDX_LOOP_REWIND_STATUS, 3, 4);
    let reasons = query_edge_pairs(&store, EDGE_IDX_LOOP_REWIND_STATUS, 3, 5);

    assert!(
        statuses
            .iter()
            .any(|(l, s)| l.contains("local_clean_and_managed") && s == "rewind_status:rewindable")
    );
    assert!(reasons.iter().any(|(l, r)| l.contains("local_clean_and_managed") && r == "rewind_reason:arena_clean"));
    let outer_r: Vec<&str> = reasons
        .iter()
        .filter(|(l, _)| l.contains("outer_assign_and_index"))
        .map(|(_, r)| r.as_str())
        .collect();
    assert_eq!(outer_r, vec!["rewind_reason:outer_container_assign"; 2]);

    let allocs = query_edge_pairs(&store, EDGE_IDX_FN_ALLOC, 2, 3);
    let fkey = "fn:examples/blockers/main.prpl::call_alloc_classifiers";
    let fa: Vec<&str> = allocs
        .iter()
        .filter(|(o, _)| o == fkey)
        .map(|(_, k)| k.as_str())
        .collect();
    assert_eq!(fa.iter().filter(|&&k| k == "alloc_kind:clone").count(), 2);
    assert_eq!(fa.iter().filter(|&&k| k == "alloc_kind:map").count(), 1);
    assert_eq!(fa.iter().filter(|&&k| k == "alloc_kind:text").count(), 1);
    assert_eq!(fa.len(), 4);

    assert!(
        !check_loop_memory_leaks(&store, &BTreeMap::new())
            .expect("unfiltered")
            .is_empty()
    );
    let mut vendors = BTreeMap::new();
    vendors.insert("examples/blockers/".to_string(), String::new());
    assert!(
        check_loop_memory_leaks(&store, &vendors)
            .expect("filtered")
            .is_empty()
    );
}

#[test]
fn hypervec_analysis_empty_diffusion_ranking_and_drift_order() {
    let ws = TempWorkspace::new("hypervec_r3");
    let mut store = open_store(&ws);

    assert!(
        propagate_risk(&store, 0.5, 2, 10)
            .expect("empty prop")
            .is_empty()
    );
    assert!(
        rank_fuzz_targets(&store, 0.5, 2, 10)
            .expect("empty rank")
            .is_empty()
    );

    store
        .record_edge(&[EDGE_IDX_SECURITY, "file:solo.rs"], 1, 0)
        .expect("solo sec");
    store
        .record_edge(&[EDGE_IDX_SECURITY, "file:hub.rs", "rule:sec"], 1, 0)
        .expect("hub sec");
    for i in 0..3 {
        store
            .record_edge(
                &[EDGE_IDX_DEP, "file:hub.rs", &format!("file:leaf{i}.rs")],
                1,
                0,
            )
            .expect("dep");
    }

    let prop = propagate_risk(&store, 0.5, 3, 20).expect("prop");
    let solo = prop
        .iter()
        .find(|r| r.node_key == "file:solo.rs")
        .expect("solo");
    let hub = prop
        .iter()
        .find(|r| r.node_key == "file:hub.rs")
        .expect("hub");
    assert!(solo.diffused_risk > 0.85);
    assert!(hub.diffused_risk < 0.88);

    let (qa, ha) = embed_function_struct("if a == 1 { return 1; }", 2, 3, 1);
    let (qb, hb) = embed_function_struct("for i in 0..10 { while x { a + b * c; } }", 4, 8, 2);
    let (qc, hc) = embed_function_struct("let x = 1; return x;", 1, 2, 0);
    store
        .flush_vectors(&[
            make_vec("fn:a.rs::fa", qa, &ha),
            make_vec("fn:b.rs::fb", qb, &hb),
            make_vec("fn:c.rs::fc", qc, &hc),
        ])
        .expect("flush vecs");
    ingest_fuzz_trace(
        &store,
        &[FuzzTraceRecord {
            target: "fn:a.rs::fa".to_string(),
            status: "ok".to_string(),
            branch: "b1".to_string(),
            hits: 5,
        }],
    )
    .expect("fuzz trace");

    let ranked = rank_fuzz_targets(&store, 0.5, 2, 10).expect("rank");
    assert_eq!(ranked.len(), 3);
    assert!(!ranked[0].observed && !ranked[1].observed && ranked[2].observed);
    assert!(ranked[0].score >= ranked[1].score);
    assert!(ranked.iter().all(|r| r.anomaly <= 0.5));

    record_snapshot(&store, "snap1").expect("s1");
    let (qb2, hb2) = embed_function_struct("for i in 0..10 { while x { a + b; } }", 3, 8, 2);
    let (qc2, hc2) =
        embed_function_struct("match m { if a && b || c { for k in x { } } }", 6, 12, 3);
    store
        .flush_vectors(&[
            make_vec("fn:b.rs::fb", qb2, &hb2),
            make_vec("fn:c.rs::fc", qc2, &hc2),
        ])
        .expect("flush vecs 2");
    record_snapshot(&store, "snap2").expect("s2");
    let drift = compute_temporal_drift(&store, "snap1", "snap2", 10).expect("drift");
    assert_eq!(drift.drifted_nodes.len(), 2);
    assert!(drift.drifted_nodes[0].cosine_drift >= drift.drifted_nodes[1].cosine_drift);
}

#[test]
fn walker_repo_index_incremental_cleanup_and_c11_sinks() {
    let ws = TempWorkspace::new("walker_inc_r3");
    setup_workspace_manifests(&ws, &["alpha", "beta"]);
    let alpha_toml = format!(
        "{}\n[lints]\nworkspace = true\n[dependencies]\nbeta = {{ path = \"../beta\" }}\nfake_ext = \"1.0\"\n",
        minimal_manifest("alpha", "0.1.0")
    );
    ws.write_file("crates/alpha/Cargo.toml", &alpha_toml);
    ws.write_file(
        "crates/alpha/src/lib.rs",
        "pub fn old_alpha() -> i32 { 1 }\n",
    );
    ws.write_file("crates/beta/src/lib.rs", "pub fn beta_fn() -> i32 { 2 }\n");
    ws.write_file("formal/notes.md", "# not a formal proof\n");
    ws.write_file(
        "Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"ext_pkg\"\nversion = \"1.2.3\"\nsource = \"registry+https://example.invalid\"\n",
    );
    ws.write_file(
        "runtime/c11/mem.c",
        "// malloc(1)\n/* calloc(2) */\n* realloc(3)\nvoid f(void) {\n  malloc(4);\n}\n",
    );

    let mut store = open_store(&ws);
    assert!(index_repo(&mut store, ws.path()).expect("index 1").updated > 0);
    for (kind, exp_a, exp_b) in [
        (EDGE_IDX_DEP, "crate:alpha", "crate:beta"),
        (EDGE_IDX_FORMAL, "file:formal/proof.smt2", "proof:smt2"),
        (EDGE_IDX_C11_SINK, "file:runtime/c11/mem.c", "sink:malloc"),
    ] {
        assert_eq!(
            query_edge_pairs(&store, kind, 1, 2),
            vec![(exp_a.to_string(), exp_b.to_string())]
        );
    }
    assert_eq!(count_edges_by_kind(&store, EDGE_IDX_EXT_DEP), 1);
    assert_eq!(count_edges_by_kind(&store, EDGE_IDX_STRIDE), 1);

    ws.write_file(
        "crates/alpha/src/lib.rs",
        "pub fn new_alpha() -> i32 { 3 }\n",
    );
    ws.write_file(
        "crates/alpha/Cargo.toml",
        &format!(
            "{}\n[lints]\nworkspace = true\n",
            minimal_manifest("alpha", "0.1.0")
        ),
    );
    for rel in [
        STRIDE_TOML_REL,
        "formal/proof.smt2",
        "Cargo.lock",
        "runtime/c11/mem.c",
    ] {
        std::fs::remove_file(ws.path().join(rel)).expect("rm");
    }

    index_repo(&mut store, ws.path()).expect("index 2");
    let fn_keys = query_fn_map(&store);
    assert!(fn_keys.keys().any(|k| k.ends_with("::new_alpha")));
    assert!(!fn_keys.keys().any(|k| k.ends_with("::old_alpha")));
    for kind in [
        EDGE_IDX_DEP,
        EDGE_IDX_STRIDE,
        EDGE_IDX_FORMAL,
        EDGE_IDX_EXT_DEP,
        EDGE_IDX_C11_SINK,
    ] {
        assert_eq!(count_edges_by_kind(&store, kind), 0, "stale {kind}");
    }
}

#[test]
fn sqlite_store_vectors_clones_triage_and_cache_delete_kills() {
    let ws = TempWorkspace::new("store_vec_triage_r3");
    setup_workspace_manifests(&ws, &["demo"]);
    ws.write_file("crates/demo/src/lib.rs", "pub fn ok() -> i32 { 1 }\n");
    for i in 0..12 {
        ws.write_file(
            &format!("runtime/c11/s{i:02}.c"),
            "void f(void) { malloc(1); }\n",
        );
    }

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");

    let eid = store
        .record_edge(&["idx:custom_r3", "n1"], 1, 0)
        .expect("rec");
    assert_eq!(eid.len(), 36);
    store.delete_edges_by_kind("idx:custom_r3").expect("del");
    let left: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM edges WHERE id = ?1", [&eid], |r| {
            r.get(0)
        })
        .expect("check edge");
    assert_eq!(left, 0);

    let triage_sinks = store
        .query_fail_closed_triage(ws.path(), "c-triage-sinks", 12)
        .expect("sinks");
    assert_eq!(
        triage_sinks
            .iter()
            .filter(|e| e.rule == "c11_sink_density")
            .count(),
        10
    );

    let (q_base, h_dup) = embed_function_struct("if a > 0 { return a + 1; }", 2, 4, 1);
    let (q_near, _) = embed_function_struct("if b > 0 { return b + 2; }", 2, 4, 1);
    let (q_mid, _) = embed_function_struct("if c > 0 { for i in 0..5 { return c; } }", 3, 5, 2);
    let mut vecs = vec![
        make_vec("fn:z.rs::dup1", q_base, &h_dup),
        make_vec("fn:z.rs::dup2", q_base, &h_dup),
        make_vec("fn:a.rs::near", q_near, "h_near"),
        make_vec("fn:b.rs::mid", q_mid, "h_mid"),
    ];
    for i in 0..5 {
        vecs.push(make_vec(
            &format!("fn:extra{i}.rs::f"),
            q_near,
            &format!("h_extra_{i}"),
        ));
    }
    store.flush_vectors(&vecs).expect("flush clones");

    let all_clones = store.query_type3_clones(0.5, 10).expect("clones");
    assert!(!all_clones.iter().any(|c| {
        c.members.contains(&"fn:z.rs::dup1".to_string())
            && c.members.contains(&"fn:z.rs::dup2".to_string())
    }));
    assert!(all_clones.len() >= 2 && all_clones[0].similarity >= all_clones[1].similarity);

    let one_clone = store.query_type3_clones(0.5, 1).expect("limit 1");
    assert_eq!(one_clone.len(), 1);
    assert!((one_clone[0].similarity - all_clones[0].similarity).abs() < 1e-6);

    let triage_clones = store
        .query_fail_closed_triage(ws.path(), "c-triage-clones", 20)
        .expect("clones");
    assert_eq!(
        triage_clones
            .iter()
            .filter(|e| e.rule == "clone_candidate")
            .count(),
        15
    );
}

#[test]
fn mutate_engine_cached_prioritize_and_discover_filters() {
    let ws = TempWorkspace::new("mut_runner_r3");
    setup_workspace_manifests(&ws, &["alpha", "beta"]);
    ws.write_file("crates/alpha/src/lib.rs", "pub fn a() -> i32 { 1 }\n");
    ws.write_file("crates/beta/src/lib.rs", "pub fn b() -> i32 { 2 }\n");
    git_ok(ws.path(), &["init", "-q"]);
    git_ok(ws.path(), &["config", "user.email", "test@prpl.invalid"]);
    git_ok(ws.path(), &["config", "user.name", "PRPL Test"]);
    git_ok(ws.path(), &["add", "."]);
    git_ok(ws.path(), &["commit", "-q", "-m", "init"]);

    ws.write_file("crates/alpha/src/lib.rs", "pub fn a() -> i32 { 10 }\n");
    ws.write_file("crates/beta/src/lib.rs", "pub fn b() -> i32 { 20 }\n");
    ws.write_file("crates/not_a_crate/foo.rs", "pub fn nope() {}\n");
    git_ok(ws.path(), &["add", "."]);
    git_ok(ws.path(), &["commit", "-q", "-m", "change"]);

    let mut store = open_store(&ws);
    index_repo(&mut store, ws.path()).expect("index");
    let comp = "comp-r3";
    for krate in ["alpha", "beta"] {
        let closure = store.crate_closure_digest(krate).expect("closure");
        store
            .record_gate_run(&format!("mut_bundle:{krate}"), &closure, comp, "ok", 1, 10)
            .expect("gate");
    }
    for i in 0..3 {
        let mid = format!("mut-beta-{i}");
        store
            .record_mutant_run(&MutantRunRecord {
                mut_id: &mid,
                closure_digest: "c",
                compiler_digest: comp,
                status: "survived",
                killer: "none",
                unit: "beta",
                total_ns: 1,
            })
            .expect("rec mutant");
    }

    let rep_no =
        run_bundled_mutations_with_options(&store, ws.path(), "HEAD~1", comp, 0, 80.0, false)
            .expect("no");
    let names_no: Vec<&str> = rep_no
        .crates
        .iter()
        .map(|c| c.crate_name.as_str())
        .collect();
    assert_eq!(names_no, vec!["alpha", "beta"]);
    assert!(rep_no.passed && rep_no.elapsed_ms < 60_000);
    assert!(
        store
            .check_gate_cached("graph-mutate", "HEAD~1", comp)
            .expect("cached")
            .is_some()
    );

    let rep_pr =
        run_bundled_mutations_with_options(&store, ws.path(), "HEAD~1", comp, 1, 80.0, true)
            .expect("pr");
    let names_pr: Vec<&str> = rep_pr
        .crates
        .iter()
        .map(|c| c.crate_name.as_str())
        .collect();
    assert_eq!(names_pr, vec!["beta", "alpha"]);
}
