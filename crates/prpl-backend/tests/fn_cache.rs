//! Integration tests for Task 5.6: per-function binary PIR/`.o` incremental
//! caching driven by 6-facet `FnFacetDigest` (`SymbolFacets` early cutoff).

use prpl_backend::fn_cache::{FnArtifactCache, FnFacetDigest, FnUnitSpec};
use std::env;
use std::fs;
use std::path::PathBuf;

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "prpl-fn-cache-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_unit(
    name: &str,
    ir_ver: &str,
    abi_ver: &str,
    dbg_ver: &str,
    callees: &[&str],
) -> FnUnitSpec {
    FnUnitSpec {
        name: name.to_owned(),
        facets: FnFacetDigest::from_symbol_facets(
            format!("ir:{name}:{ir_ver}"),
            format!("abi:{name}:{abi_ver}"),
            "eff:pure",
            "sec:clean",
            "res:bounded",
            format!("dbg:{name}:{dbg_ver}"),
        ),
        callees: callees.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn build_units(f0_ir: &str, f4_abi: &str, dbg: &str) -> Vec<FnUnitSpec> {
    vec![
        make_unit("f0", f0_ir, "v1", dbg, &[]),
        make_unit("f1", "v1", "v1", dbg, &[]),
        make_unit("f2", "v1", "v1", dbg, &[]),
        make_unit("f3", "v1", "v1", dbg, &[]),
        make_unit("f4", "v1", f4_abi, dbg, &[]),
        make_unit("f5", "v1", "v1", dbg, &["f4"]),
    ]
}

fn mock_compile(unit: &FnUnitSpec) -> (Vec<u8>, Vec<u8>) {
    let pir_bytes = format!("PIR:{}:{}", unit.name, unit.facets.ir_digest).into_bytes();
    let obj_bytes = format!("OBJ:{}:{}", unit.name, unit.facets.abi_digest).into_bytes();
    (pir_bytes, obj_bytes)
}

#[test]
fn single_function_edit_hits_cache_on_all_untouched_functions() {
    let dir = make_temp_dir("single_edit");
    let mut cache = FnArtifactCache::open(&dir, "x86_64-linux").expect("open cache");

    let base = build_units("v1", "v1", "line_1");
    let (cold_arts, cold_stats) = cache
        .compile_units_incremental(&base, |u| Ok(mock_compile(u)))
        .expect("cold compile");
    assert_eq!(cold_stats.hits, 0);
    assert_eq!(cold_stats.misses, 6);

    // Edit only f0's IR body: f1..f5 must hit cache, only f0 recompiles.
    let edited = build_units("v2_edited", "v1", "line_1");
    let mut compiled = Vec::new();
    let (inc_arts, inc_stats) = cache
        .compile_units_incremental(&edited, |u| {
            compiled.push(u.name.clone());
            Ok(mock_compile(u))
        })
        .expect("incremental compile");
    assert_eq!(inc_stats.hits, 5);
    assert_eq!(inc_stats.misses, 1);
    assert_eq!(inc_stats.recompiled_fns, vec!["f0"]);
    assert_eq!(inc_stats.cached_fns, vec!["f1", "f2", "f3", "f4", "f5"]);
    assert_eq!(compiled, vec!["f0"]);
    for untouched in ["f1", "f2", "f3", "f4", "f5"] {
        assert_eq!(
            cold_arts[untouched].object_bytes,
            inc_arts[untouched].object_bytes
        );
    }

    // Comment/line-number-only edit (`debug_digest` only): 6 hits, 0 misses (early cutoff).
    let shifted = build_units("v2_edited", "v1", "line_200_comment");
    let (_, shift_stats) = cache
        .compile_units_incremental(&shifted, |u| Ok(mock_compile(u)))
        .expect("shifted compile");
    assert_eq!(shift_stats.hits, 6);
    assert_eq!(shift_stats.misses, 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn callee_abi_change_and_disk_reload_invalidate_selectively() {
    let dir = make_temp_dir("abi_and_disk");
    let mut cache = FnArtifactCache::open(&dir, "x86_64-linux").expect("open cache");
    let base = build_units("v2_edited", "v1", "line_1");
    let (base_arts, _) = cache
        .compile_units_incremental(&base, |u| Ok(mock_compile(u)))
        .expect("seed cache");

    // Callee ABI change on f4 invalidates f4 AND its caller f5, while f0..f3 still hit.
    let abi_changed = build_units("v2_edited", "v2_abi", "line_200_comment");
    let (_, abi_stats) = cache
        .compile_units_incremental(&abi_changed, |u| Ok(mock_compile(u)))
        .expect("abi compile");
    assert_eq!(abi_stats.hits, 4);
    assert_eq!(abi_stats.misses, 2);
    assert_eq!(abi_stats.recompiled_fns, vec!["f4", "f5"]);

    // Fresh cache instance restores all 6 functions from disk with 0 recompiles.
    let mut reloaded = FnArtifactCache::open(&dir, "x86_64-linux").expect("reopen cache");
    let (disk_arts, disk_stats) = reloaded
        .compile_units_incremental(&abi_changed, |u| Ok(mock_compile(u)))
        .expect("disk hit");
    assert_eq!(disk_stats.hits, 6);
    assert_eq!(disk_stats.misses, 0);
    assert_eq!(disk_arts["f0"].pir_bytes, base_arts["f0"].pir_bytes);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn target_triple_change_isolates_cached_object_artifacts() {
    let dir = make_temp_dir("target_iso");
    let units = build_units("v1", "v1", "d1");

    let mut x86 = FnArtifactCache::open(&dir, "x86_64-linux").expect("open x86");
    let (a1, s1) = x86
        .compile_units_incremental(&units, |u| Ok(mock_compile(u)))
        .expect("x86");
    assert_eq!(s1.misses, 6);

    let mut arm = FnArtifactCache::open(&dir, "aarch64-linux").expect("open arm");
    let (a2, s2) = arm
        .compile_units_incremental(&units, |u| Ok(mock_compile(u)))
        .expect("arm");
    assert_eq!(s2.misses, 6);
    assert_ne!(a1["f0"].cache_key, a2["f0"].cache_key);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn codegen_key_matches_exact_sha256_vector_and_ignores_self_callee() {
    let facets = FnFacetDigest::from_symbol_facets("a", "b", "c", "d", "e", "debug_ignored");
    let callees = std::collections::BTreeMap::from([("g".to_owned(), "abi_g".to_owned())]);
    assert_eq!(
        facets.codegen_key(&callees, "x86_64-linux"),
        "62a9da82aae90c073880f79e2d078a63c5c54c1d3c0223054adcb67fc7224afb"
    );

    // Self-recursive callee must not alter the codegen key.
    let dir = make_temp_dir("self_callee");
    let mut cache = FnArtifactCache::open(&dir, "x86_64-linux").unwrap();
    let u_self = make_unit("rec", "v1", "v1", "d1", &["rec"]);
    let u_plain = make_unit("rec", "v1", "v1", "d1", &[]);
    let (a_self, _) = cache
        .compile_units_incremental(&[u_self], |u| Ok(mock_compile(u)))
        .unwrap();
    let (a_plain, stats_plain) = cache
        .compile_units_incremental(&[u_plain], |u| Ok(mock_compile(u)))
        .unwrap();
    assert_eq!(a_self["rec"].cache_key, a_plain["rec"].cache_key);
    assert_eq!(stats_plain.hits, 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn in_memory_cache_hits_even_after_disk_files_removed_and_errors_propagate() {
    let dir = make_temp_dir("mem_and_err");
    let mut cache = FnArtifactCache::open(&dir, "x86_64-linux").unwrap();
    let units = vec![make_unit("f0", "v1", "v1", "d1", &[])];
    let (arts, _) = cache
        .compile_units_incremental(&units, |u| Ok(mock_compile(u)))
        .unwrap();

    // Remove on-disk files; the same cache instance must still serve from memory.
    let key = &arts["f0"].cache_key;
    fs::remove_file(dir.join(format!("{key}.pir"))).unwrap();
    fs::remove_file(dir.join(format!("{key}.o"))).unwrap();
    let (mem_arts, mem_stats) = cache
        .compile_units_incremental(&units, |_| Err("must not recompile".to_owned()))
        .unwrap();
    assert_eq!(mem_stats.hits, 1);
    assert_eq!(mem_arts["f0"].pir_bytes, arts["f0"].pir_bytes);

    // Compile error must propagate rather than panic.
    let err_units = vec![make_unit("f_err", "v1", "v1", "d1", &[])];
    let err = cache
        .compile_units_incremental(&err_units, |_| Err("compile boom".to_owned()))
        .unwrap_err();
    assert_eq!(err, "compile boom");

    // Opening a cache rooted at an existing regular file must fail with Err.
    let blocker = dir.join("not_a_dir");
    fs::write(&blocker, b"file").unwrap();
    assert!(FnArtifactCache::open(&blocker, "x86_64-linux").is_err());

    let _ = fs::remove_dir_all(&dir);
}
