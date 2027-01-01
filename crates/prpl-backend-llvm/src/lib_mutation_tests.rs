use super::*;
use prpl_pir::{CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirModule, PirStmt};
use prpl_types::Ty;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn unique_tag(prefix: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{n}", std::process::id())
}

fn empty_module() -> PirModule {
    PirModule {
        records: BTreeMap::new(),
        record_field_c_types: BTreeMap::new(),
        record_field_arrays: BTreeMap::new(),
        type_checks: BTreeMap::new(),
        enums: BTreeMap::new(),
        packed_records: BTreeSet::new(),
        record_aligns: BTreeMap::new(),
        imports: Vec::new(),
        externs: Vec::new(),
        functions: Vec::new(),
        main_stmts: Vec::new(),
        tests: Vec::new(),
        proves: Vec::new(),
        build_meta: PirBuildMeta::default(),
    }
}

fn make_fn(name: &str, params: Vec<(&str, Ty)>, ret: Ty, body: Vec<PirStmt>) -> PirFn {
    let n = params.len();
    PirFn {
        name: name.to_owned(),
        params: params.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        param_defaults: vec![None; n],
        param_setup_ends: vec![0; n],
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: prpl_pir::array::ArraySignature::default(),
        mut_params: vec![false; n],
        ret,
        wait_kind: prpl_types::WaitKind::Sync,
        is_generator: false,
        is_isolated: false,
        is_gpu: false,
        is_checkpoint: false,
        stage_name: None,
        span_name: None,
        decorators: Vec::new(),
        is_decorator: false,
        markers: CompilerMarkers::default(),
        body,
    }
}

fn simple_return_module() -> PirModule {
    let mut m = empty_module();
    m.functions.push(make_fn(
        "id",
        vec![("x", Ty::Int)],
        Ty::Int,
        vec![PirStmt::Return(Some(PirExpr::Var("x".to_owned(), Ty::Int)))],
    ));
    m
}

#[test]
fn emit_llvm_ir_propagates_verify_error_and_emits_tree_backend_comment() {
    let mut bad = simple_return_module();
    bad.functions[0].param_defaults.push(None);
    assert!(emit_llvm_ir(&bad, "x86_64-unknown-linux-gnu").is_err());

    let good = simple_return_module();
    let (ir, _ledger) = emit_llvm_ir_with_pco(&good, "x86_64-unknown-linux-gnu").expect("ir");
    assert!(ir.contains("; memory-backend = \"tree\"\n"));
}

#[test]
fn hardening_flags_by_host_and_isa() {
    let auto_cfg = LlvmOptConfig::default();
    let avx2_cfg = LlvmOptConfig {
        simd_isa: SimdIsa::Avx2,
        ..LlvmOptConfig::default()
    };

    let mut mac_flags = Vec::new();
    auto_cfg.add_hardening_flags(&mut mac_flags, "macos");
    assert!(mac_flags.is_empty());

    let mut linux_auto = Vec::new();
    auto_cfg.add_hardening_flags(&mut linux_auto, "linux");
    assert!(linux_auto.iter().any(|f| f == "-fstack-protector-strong"));
    assert!(linux_auto.iter().any(|f| f == "-fPIE"));
    assert!(linux_auto.iter().any(|f| f == "-pie"));

    let mut linux_avx2 = Vec::new();
    avx2_cfg.add_hardening_flags(&mut linux_avx2, "linux");
    assert!(linux_avx2.iter().any(|f| f == "-fstack-protector-strong"));
    assert!(!linux_avx2.iter().any(|f| f == "-fPIE"));
    assert!(!linux_avx2.iter().any(|f| f == "-pie"));

    if std::env::consts::OS == "linux" {
        let native = auto_cfg.native_flags();
        assert!(native.iter().any(|f| f == "-fstack-protector-strong"));
        assert!(native.iter().any(|f| f == "-fPIE"));
    }
}

#[test]
fn reproducible_path_flags_canonical_and_non_canonical() {
    let dir = prpl_test_support::TempWorkspace::new("llvm_mut");
    let canon = dir.path().canonicalize().expect("canon");
    let canon_flags = reproducible_path_flags(&canon);
    assert_eq!(canon_flags.len(), 3);
    assert_eq!(
        canon_flags[0],
        format!("-ffile-prefix-map={}=/prpl-build", canon.display())
    );
    assert_eq!(
        canon_flags[1],
        format!("-fdebug-prefix-map={}=/prpl-build", canon.display())
    );
    assert_eq!(canon_flags[2], "-fdebug-compilation-dir=/prpl-build");

    let sub = canon.join("sub");
    fs::create_dir_all(&sub).expect("mkdir sub");
    let non_canon = sub.join("..").join("sub");
    let non_canon_flags = reproducible_path_flags(&non_canon);
    assert_eq!(non_canon_flags.len(), 5);
    assert!(
        non_canon_flags
            .iter()
            .any(|f| f == &format!("-ffile-prefix-map={}=/prpl-build", sub.display()))
    );
    assert!(
        non_canon_flags
            .iter()
            .any(|f| f == &format!("-fdebug-prefix-map={}=/prpl-build", sub.display()))
    );
}

#[test]
fn direct_ll_flags_nested_dir_and_error_paths() {
    if toolchain::command("zig").is_err() {
        return;
    }
    let dir = prpl_test_support::TempWorkspace::new("llvm_mut");
    let rt_archive = prpl_backend_c11::rt_archive::ensure_rt_archive().expect("rt archive");
    let good = simple_return_module();

    let mut invalid_pir = simple_return_module();
    invalid_pir.functions[0].param_defaults.push(None);
    assert!(
        compile_direct_ll_to_binary(
            &invalid_pir,
            &rt_archive,
            &dir.path().join("bad_pir"),
            &LlvmOptConfig::default(),
        )
        .is_err()
    );

    let mut unsupported_ir = empty_module();
    unsupported_ir
        .functions
        .push(make_fn("bad_ret", vec![], Ty::Text, vec![]));
    assert!(
        compile_direct_ll_to_binary(
            &unsupported_ir,
            &rt_archive,
            &dir.path().join("bad_ir"),
            &LlvmOptConfig::default(),
        )
        .is_err()
    );

    let blocking_file = dir.path().join("not_a_dir");
    fs::write(&blocking_file, b"x").expect("write blocker");
    assert!(
        compile_direct_ll_to_binary(
            &good,
            &rt_archive,
            &blocking_file.join("out_bin"),
            &LlvmOptConfig::default(),
        )
        .is_err()
    );

    let bad_archive = dir.path().join("corrupt.a");
    fs::write(&bad_archive, b"not-an-archive").expect("write corrupt archive");
    assert!(
        compile_direct_ll_to_binary(
            &good,
            &bad_archive,
            &dir.path().join("bad_link"),
            &LlvmOptConfig::default(),
        )
        .is_err()
    );

    let nested_o3 = dir.path().join("sub_o3/nested/app_o3");
    let rep_o3 =
        compile_direct_ll_to_binary(&good, &rt_archive, &nested_o3, &LlvmOptConfig::default())
            .expect("o3 direct ll");
    assert!(rep_o3.flags.iter().any(|f| f == "-O3"));
    assert!(rep_o3.flags.iter().any(|f| f == "-fvectorize"));
    assert!(rep_o3.flags.iter().any(|f| f == "-fslp-vectorize"));

    let nested_o2 = dir.path().join("sub_o2/app_o2");
    let o2_cfg = LlvmOptConfig {
        opt_level_3: false,
        simd_vectorize: false,
        ..LlvmOptConfig::default()
    };
    let rep_o2 =
        compile_direct_ll_to_binary(&good, &rt_archive, &nested_o2, &o2_cfg).expect("o2 direct ll");
    assert!(rep_o2.flags.iter().any(|f| f == "-O2"));
    assert!(!rep_o2.flags.iter().any(|f| f == "-O3"));
    assert!(!rep_o2.flags.iter().any(|f| f == "-fvectorize"));
    assert!(!rep_o2.flags.iter().any(|f| f == "-fslp-vectorize"));
}

#[test]
fn compile_native_units_dispatch_nested_dirs_and_errors() {
    if toolchain::command("zig").is_err() {
        return;
    }
    let dir = prpl_test_support::TempWorkspace::new("llvm_mut");
    let c_src = emit_c11(&simple_return_module(), None).expect("emit c11");
    let single_units = prpl_backend_c11::NativeUnits {
        entry: c_src.clone(),
        runtime: Vec::new(),
        functions: Vec::new(),
    };
    let opts = LlvmOptConfig {
        opt_level_3: false,
        lto: true,
        simd_vectorize: false,
        ..LlvmOptConfig::default()
    };
    let single_bin = dir.path().join("single_tu");
    let rep_single = compile_native_units(&single_units, &single_bin, &opts).expect("single tu");
    assert!(rep_single.flags.iter().any(|f| f == "-flto"));
    assert!(!rep_single.flags.iter().any(|f| f == "-flto=thin"));

    let multi_units = prpl_backend_c11::NativeUnits {
        entry: c_src,
        runtime: Vec::new(),
        functions: vec![("empty_fn".to_owned(), String::new())],
    };
    let nested_multi = dir.path().join("nested_units/dir/multi_tu");
    let rep_multi = compile_native_units(&multi_units, &nested_multi, &opts).expect("multi tu");
    assert!(rep_multi.flags.iter().any(|f| f == "-flto=thin"));

    let pgo_opts = LlvmOptConfig {
        opt_level_3: false,
        lto: false,
        simd_vectorize: false,
        pgo_generate: Some(dir.path().join("pgo.profraw").display().to_string()),
        ..LlvmOptConfig::default()
    };
    let pgo_bin = dir.path().join("pgo_units_bin");
    let rep_pgo = compile_native_units(&multi_units, &pgo_bin, &pgo_opts).expect("pgo multi tu");
    let pgo_cflags: Vec<String> = rep_pgo
        .flags
        .iter()
        .filter(|f| !f.starts_with("-Wl,") && f.as_str() != "-static")
        .cloned()
        .collect();
    let zig_prog = toolchain::command("zig")
        .expect("zig")
        .get_program()
        .to_owned();
    let pgo_obj_key = prpl_backend_c11::cas_cache::object::object_key(
        &multi_units.entry,
        "",
        &pgo_cflags,
        std::env::consts::ARCH,
        Path::new(&zig_prog),
    )
    .expect("pgo obj key");
    assert!(!prpl_backend_c11::cas_cache::object::restore_object(
        &pgo_obj_key,
        &dir.path().join("pgo_probe.o")
    ));

    let blocker = dir.path().join("file_blocker");
    fs::write(&blocker, b"x").expect("write blocker");
    assert!(compile_native_units(&multi_units, &blocker.join("bin"), &opts).is_err());
}

fn expected_link_key(flags: &[String], keys: &[&str]) -> String {
    let mut h = Sha256::new();
    h.update(b"prpl-llvm-units-link-v1");
    for flag in flags {
        h.update(flag.as_bytes());
        h.update([0]);
    }
    for key in keys {
        h.update(key.as_bytes());
    }
    format!("{:x}", h.finalize())
}

#[test]
fn compile_tu_objects_cache_store_and_bypass() {
    let Ok(zig_cmd) = toolchain::command("zig") else {
        return;
    };
    let zig_prog = zig_cmd.get_program().to_owned();
    let dir = prpl_test_support::TempWorkspace::new("llvm_mut");
    let c_src = emit_c11(&simple_return_module(), None).expect("emit c11");
    let cflags = vec!["-std=c11".to_owned(), "-O2".to_owned()];
    let tag = unique_tag("obj-cache");
    let obj_key = prpl_backend_c11::cas_cache::object::object_key(
        &c_src,
        "",
        &cflags,
        &tag,
        Path::new(&zig_prog),
    )
    .expect("object key");

    let bypass_dir = dir.path().join("work_bypass");
    fs::create_dir_all(&bypass_dir).expect("mkdir");
    let uncached = compile_tu_objects(
        &zig_prog,
        &bypass_dir,
        &cflags,
        &tag,
        false,
        &[("entry", c_src.as_str())],
    )
    .expect("compile bypass");
    assert!(uncached[0].1.is_file());
    assert!(!prpl_backend_c11::cas_cache::object::restore_object(
        &obj_key,
        &dir.path().join("probe_bypass.o")
    ));

    let stored_dir = dir.path().join("work_stored");
    fs::create_dir_all(&stored_dir).expect("mkdir");
    compile_tu_objects(
        &zig_prog,
        &stored_dir,
        &cflags,
        &tag,
        true,
        &[("entry", c_src.as_str())],
    )
    .expect("compile stored");
    assert!(prpl_backend_c11::cas_cache::object::restore_object(
        &obj_key,
        &dir.path().join("probe_stored.o")
    ));
}

fn compile_sample_obj(zig_prog: &std::ffi::OsStr, dir: &Path) -> std::path::PathBuf {
    let c_src = emit_c11(&simple_return_module(), None).expect("emit c11");
    let cflags = vec!["-std=c11".to_owned(), "-O2".to_owned()];
    let obj_dir = dir.join("obj_work");
    fs::create_dir_all(&obj_dir).expect("mkdir");
    let compiled = compile_tu_objects(
        zig_prog,
        &obj_dir,
        &cflags,
        &unique_tag("link-src"),
        false,
        &[("entry", c_src.as_str())],
    )
    .expect("compile obj");
    compiled[0].1.clone()
}

#[test]
fn link_tu_objects_cache_keys_store_and_restore() {
    let Ok(zig_cmd) = toolchain::command("zig") else {
        return;
    };
    let zig_prog = zig_cmd.get_program().to_owned();
    let dir = prpl_test_support::TempWorkspace::new("llvm_mut");
    let valid_obj = compile_sample_obj(&zig_prog, dir.path());
    let missing_obj = dir.path().join("does_not_exist.o");
    let link_flags = vec!["-std=c11".to_owned(), "-O2".to_owned()];
    let key_cached = unique_tag("link-cached");
    let key_bypass = unique_tag("link-bypass");

    link_tu_objects(
        &zig_prog,
        &[(key_bypass.clone(), valid_obj.clone())],
        &link_flags,
        &dir.path().join("linked_bypass"),
        false,
    )
    .expect("link bypass");
    let bypass_lk = expected_link_key(&link_flags, &[&key_bypass]);
    assert!(!prpl_backend_c11::cas_cache::try_restore_cached_binary(
        &bypass_lk,
        &dir.path().join("probe_bypass")
    ));

    link_tu_objects(
        &zig_prog,
        &[(key_cached.clone(), valid_obj)],
        &link_flags,
        &dir.path().join("linked_cached"),
        true,
    )
    .expect("link cached");
    let cached_lk = expected_link_key(&link_flags, &[&key_cached]);
    assert!(prpl_backend_c11::cas_cache::try_restore_cached_binary(
        &cached_lk,
        &dir.path().join("probe_cached")
    ));

    let pair = [(key_cached, missing_obj)];
    let diff = vec!["-std=c11".to_owned(), "-O3".to_owned()];
    let joined = vec!["-std=c11-O2".to_owned()];
    assert!(link_tu_objects(&zig_prog, &pair, &link_flags, &dir.path().join("hit"), true).is_ok());
    assert!(
        link_tu_objects(
            &zig_prog,
            &pair,
            &link_flags,
            &dir.path().join("miss"),
            false
        )
        .is_err()
    );
    assert!(link_tu_objects(&zig_prog, &pair, &diff, &dir.path().join("diff"), true).is_err());
    assert!(link_tu_objects(&zig_prog, &pair, &joined, &dir.path().join("joined"), true).is_err());
}

#[test]
fn compile_native_source_restores_cached_binary_when_present() {
    let Ok(zig_cmd) = toolchain::command("zig") else {
        return;
    };
    let dir = prpl_test_support::TempWorkspace::new("llvm_mut");
    let opts = LlvmOptConfig {
        opt_level_3: false,
        lto: false,
        simd_vectorize: false,
        ..LlvmOptConfig::default()
    };
    let flags = opts.native_flags();
    let probe_src = unique_tag("cache-hit-probe");
    let key =
        prpl_backend_c11::cas_cache::llvm_key(&probe_src, &flags, Path::new(zig_cmd.get_program()))
            .expect("llvm cache key");
    let sentinel = dir.path().join("sentinel.bin");
    let payload = b"cached-sentinel-bytes";
    fs::write(&sentinel, payload).expect("write sentinel");
    prpl_backend_c11::cas_cache::store_cached_binary(&key, &sentinel);

    let out_bin = dir.path().join("restored.bin");
    let rep = compile_native_source(&probe_src, &out_bin, &opts).expect("cache hit");
    assert_eq!(rep.binary_bytes, payload.len());
    assert_eq!(rep.sha256, hex_sha256(payload));
}
