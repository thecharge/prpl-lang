//! Fast pure-Rust codegen and runtime-archive mutation killers (zero `zig cc` invocations).

use prpl_backend_c11::rt_archive::{ensure_rt_archive, link_cranelift_object, rt_cache_dir};
use prpl_backend_c11::{emit_c11, emit_native_units};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::fmt::Write as _;

fn emit_src(code: &str, name: &str) -> String {
    let parsed = parse(code, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "{name}: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    emit_c11(&pir, None).expect("emit_c11")
}

#[test]
fn emit_units_shards_std_bridged_calls_and_inlines_below_threshold() {
    let emit_units = |code: &str| {
        let parsed = parse(code, "sharded_std.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = check_program(&parsed.program, "sharded_std.prpl");
        assert!(checked.diags.is_empty(), "{:?}", checked.diags);
        let pir = lower_program(&parsed.program, &checked);
        emit_native_units(&pir).unwrap()
    };

    let mut small_src = String::from("use `std/json`\n");
    for i in 0..4 {
        let _ = writeln!(
            small_src,
            "fn sm_{i}(x: text): text {{ return json.format(x) }}"
        );
    }
    small_src.push_str("print(sm_0(`a`))\n");
    let small = emit_units(&small_src);
    assert!(!small.functions.iter().any(|(n, _)| n.starts_with("shard_")));
    assert!(small.entry.contains("sm_0"));

    let mut large_src = String::from("use `std/json`\n");
    for i in 0..24 {
        let _ = writeln!(
            large_src,
            "fn lg_{i}(x: text): text {{ return json.format(x) }}"
        );
    }
    large_src.push_str("print(lg_0(`a`))\n");
    let large = emit_units(&large_src);
    let shards: Vec<&(String, String)> = large
        .functions
        .iter()
        .filter(|(n, _)| n.starts_with("shard_"))
        .collect();
    assert!(
        shards.len() >= 2,
        "expected >=2 shards, got {}",
        shards.len()
    );
    assert!(large.entry.contains("prpl_std_json__format"));
    for (name, body) in &shards {
        assert!(body.contains("#define PRPL_SHARD_UNIT 1"), "{name}");
        assert!(
            body.contains("extern prpl_val_t prpl_std_json__format("),
            "{name}"
        );
    }
}

#[test]
fn rt_archive_cache_and_link_error_paths() {
    let cache = rt_cache_dir();
    assert!(cache.ends_with("rt") || cache.ends_with("prpl-cas-rt"));

    let ensured = ensure_rt_archive().expect("ensure_rt_archive");
    assert!(ensured.is_file());
    let ensured2 = ensure_rt_archive().expect("ensure_rt_archive cached");
    assert_eq!(ensured, ensured2);

    let dir = tempfile::tempdir().expect("tempdir");
    let missing_obj = dir.path().join("missing.o");
    let err = link_cranelift_object(&missing_obj, &ensured, &dir.path().join("out").join("bin"))
        .unwrap_err();
    assert!(!err.is_empty());

    let c_stub = dir.path().join("stub.c");
    let obj_stub = dir.path().join("stub.o");
    std::fs::write(&c_stub, "int main(void) { return 0; }\n").expect("write stub.c");
    let cc_ok = std::process::Command::new("cc")
        .args(["-std=c11", "-c"])
        .arg(&c_stub)
        .arg("-o")
        .arg(&obj_stub)
        .status()
        .is_ok_and(|s| s.success());
    if cc_ok {
        let out_bin = dir.path().join("linked").join("prog");
        let report = link_cranelift_object(&obj_stub, &ensured, &out_bin).expect("link stub");
        assert!(!report.linker.is_empty());
        assert!(report.binary_bytes > 0);
        assert_eq!(report.rt_archive, ensured);
        assert!(out_bin.is_file());
    }
}

#[test]
fn pco_bounds_elision_hoists_only_for_immutable_zero_based_exclusive_ranges() {
    let hoisted = emit_src(
        "fn sum_pco(xs: int[]): int {\nlet mut s = 0\nfor i in 0..len(xs) {\ns += xs[i]\n}\nreturn s\n}\n",
        "pco_hoist.prpl",
    );
    assert!(hoisted.contains("restrict"), "expected restrict hoist");

    let inclusive = emit_src(
        "fn sum_inc(xs: int[]): int {\nlet mut s = 0\nfor i in 0..=len(xs) {\ns += i\n}\nreturn s\n}\n",
        "pco_inc.prpl",
    );
    assert!(
        !inclusive.contains("restrict"),
        "inclusive range must not hoist"
    );

    let nonzero = emit_src(
        "fn sum_nz(xs: int[]): int {\nlet mut s = 0\nfor i in 1..len(xs) {\ns += xs[i]\n}\nreturn s\n}\n",
        "pco_nz.prpl",
    );
    assert!(
        !nonzero.contains("restrict"),
        "non-zero start must not hoist"
    );

    let writes_idx = emit_src(
        "fn mut_idx(mut xs: int[]): int {\nfor i in 0..len(xs) {\nxs[i] = i\n}\nreturn len(xs)\n}\n",
        "pco_mut.prpl",
    );
    assert!(
        !writes_idx.contains("restrict"),
        "indexed write must not hoist"
    );
}

#[test]
fn native_method_specializations_emit_expected_c_helpers() {
    let cases = [
        ("use `std/math`\nprint(math.sin(1.0))\n", "sin("),
        (
            "use `std/stats`\nprint(stats.normal_cdf(0.0))\n",
            "pv_std_inference(\"normal_cdf\"",
        ),
        (
            "use `std/board`\nlet mut b: Board<int> = board.open()\nprint(board.get(b, `k`) or 0)\n",
            "pv_indexed_get(",
        ),
    ];
    for (src, expected) in cases {
        let c = emit_src(src, "native_special.prpl");
        assert!(c.contains(expected), "missing {expected} for {src}");
    }
}

#[test]
fn boxed_minsize_async_macro_and_data_codec_layout() {
    let no_loop = emit_src(
        "fn flat(x: text): text {\nreturn x + `!`\n}\nprint(flat(`a`))\n",
        "minsize_flat.prpl",
    );
    assert!(
        no_loop.contains("PRPL_MINSIZE "),
        "loop-free boxed fn should get PRPL_MINSIZE"
    );
    assert!(!no_loop.contains("#define PRPL_MODULE_HAS_ASYNC 1"));

    let with_loop = emit_src(
        "fn loopy(x: text): text {\nlet mut s = x\nfor i in 0..2 {\ns = s + `!`\n}\nreturn s\n}\nprint(loopy(`a`))\n",
        "minsize_loop.prpl",
    );
    assert!(
        !with_loop.contains("PRPL_MINSIZE static prpl_val_t prpl_fn_loopy"),
        "loopy boxed fn must not get PRPL_MINSIZE"
    );

    let async_c = emit_src("sleep(1)\n", "async_macro.prpl");
    assert!(async_c.contains("#define PRPL_MODULE_HAS_ASYNC 1"));

    let data_src = "use `std/data`\nprint(data.format(42, `json`) or `err`)\n";
    let parsed = parse(data_src, "data_codec.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "data_codec.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let single = emit_c11(&pir, None).expect("single emit_c11");
    let units = emit_native_units(&pir).expect("separate emit_native_units");
    assert!(
        single.contains("pv_std_data"),
        "single unit needs data codecs"
    );
    assert!(
        units.entry.contains("pv_std_data"),
        "separate entry needs data codec decl"
    );
}

#[test]
fn emit_test_runner_main_args_and_lambda_prefixes() {
    let src = "let base = 10\nfn mk(): int {\nlet f = (x: int) => x + base\nreturn f(1)\n}\nlet top = (y: int) => y + 1\ntest `t` {\nassert(mk() == 11)\n}\n";
    let parsed = parse(src, "test_mode.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "test_mode.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let test_c = emit_c11(&pir, Some(0)).expect("emit test 0");
    assert!(test_c.contains("#define PRPL_TEST_RUNNER 1"));
    assert!(test_c.contains("prpl_lam_0"));
    assert!(emit_c11(&pir, Some(99)).is_err());

    let main_c = emit_src(
        "fn main(args: text[]): int {\nreturn len(args)\n}\n",
        "cli_main.prpl",
    );
    assert!(main_c.contains("prpl_fn_main(NULL, 1, _margv)"));
    assert!(main_c.contains("_cli_args"));
}

#[test]
fn shared_abi_emits_arena_scoped_wrappers_for_all_return_types() {
    let src = "\
fn ret_int(a: int): int { return a + 1 }
fn ret_float(a: float): float { return a + 1.5 }
fn ret_bool(a: bool): bool { return !a }
fn ret_text(a: text): text { return a }
fn ret_list(n: int): int[] { return [n, n + 1] }
fn ret_void(a: int) { print(a) }
";
    let parsed = parse(src, "shared_abi_types.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "shared_abi_types.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    let (c_src, hdr) =
        prpl_backend_c11::shared_abi::emit_shared_c_and_header(&pir, &[], "PRPL_TEST_SHARED_H")
            .expect("emit_shared_c_and_header");

    for snippet in [
        "prpl_arena_mark_t _mark = prpl_arena_save();",
        "prpl_arena_rewind(_mark);",
        "int64_t _out = _ret.tag == PV_INT ? _ret.as.i : 0;",
        "double _out = _ret.tag == PV_FLOAT ? _ret.as.f : 0.0;",
        "bool _out = pv_truthy(_ret);",
        "const char *_s = pv_to_str(_ret);",
        "size_t _n = strlen(_s);",
        "char *_copy = (char *)malloc(_n + 1u);",
        "if (_copy) memcpy(_copy, _s, _n + 1u);",
        "return _copy;",
        "if (_ret.tag == PV_LIST && _ret.as.list) {",
        "int64_t _n = _ret.as.list->len;",
        "if (_n > 0 && (uint64_t)_n <= PTRDIFF_MAX / sizeof(int32_t)) {",
        "int32_t *_buf = (int32_t *)malloc((size_t)_n * sizeof(int32_t));",
        "if (_buf) {",
        "bool _ok = true;",
        "INT32_MIN || _v.as.i > INT32_MAX",
        "if (_ok) { if (out_ids) *out_ids = _buf; _out = _n; } else { free(_buf); }",
        "(void)_ret;",
        "return _out;",
    ] {
        assert!(
            c_src.contains(snippet),
            "missing C wrapper snippet: {snippet}"
        );
    }
    for decl in [
        "int64_t ret_int(int64_t a);",
        "double ret_float(double a);",
        "bool ret_bool(bool a);",
        "char * ret_text(const char * a);",
        "int64_t ret_list(int64_t n, int32_t **out_ids);",
        "void ret_void(int64_t a);",
    ] {
        assert!(hdr.contains(decl), "missing header decl: {decl}");
    }
    assert_eq!(
        c_src
            .matches("prpl_arena_mark_t _mark = prpl_arena_save();")
            .count(),
        6
    );
    assert_eq!(c_src.matches("prpl_arena_rewind(_mark);").count(), 6);
}
