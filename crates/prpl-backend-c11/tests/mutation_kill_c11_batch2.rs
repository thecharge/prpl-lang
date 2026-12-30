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
    assert_eq!(c_src.matches("    return _out;\n").count(), 4);
    assert_eq!(c_src.matches("    int64_t _out = 0;\n").count(), 1);
    assert!(c_src.contains(
        "            }\n        }\n    }\n    prpl_arena_rewind(_mark);\n    return _out;\n"
    ));
}

#[test]
fn rt_archive_digest_and_atomic_build_paths() {
    use prpl_backend_c11::rt_archive::{PRPL_RT_C_SRC, build_rt_archive_to, rt_archive_digest};
    use sha2::{Digest, Sha256};

    let mut hash = Sha256::new();
    hash.update(b"prpl-clif-rt-v1");
    hash.update([0]);
    hash.update(std::env::consts::OS.as_bytes());
    hash.update([0]);
    hash.update(std::env::consts::ARCH.as_bytes());
    hash.update([0]);
    hash.update(PRPL_RT_C_SRC.as_bytes());
    assert_eq!(rt_archive_digest(), format!("{:x}", hash.finalize()));

    let dir = tempfile::tempdir().expect("tempdir");
    let nested = dir.path().join("deep").join("sub").join("libprpl_rt.a");
    build_rt_archive_to(&nested).expect("build_rt_archive_to nested");
    assert!(nested.is_file());
    assert!(std::fs::metadata(&nested).expect("meta").len() > 0);

    let blocker = dir.path().join("not_a_dir");
    std::fs::write(&blocker, b"file").expect("write blocker");
    assert!(build_rt_archive_to(&blocker.join("libprpl_rt.a")).is_err());
}

fn emit_units_src(code: &str, name: &str) -> prpl_backend_c11::NativeUnits {
    let parsed = parse(code, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "{name}: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    emit_native_units(&pir).expect("emit_native_units")
}

#[test]
fn data_codec_inline_vs_separate_units() {
    let data_src = "use `std/data`\nprint(data.format(42, `json`) or `err`)\n";
    let single = emit_src(data_src, "data_inline.prpl");
    assert!(single.contains("/* libyaml 0.2.5"));
    assert!(single.contains("pv_std_data"));

    let units = emit_units_src(data_src, "data_sep.prpl");
    assert!(units.entry.contains("#define YAML_DECLARE_STATIC 1\n"));
    assert!(units.entry.contains("typedef struct yaml_parser_s"));
    assert!(units.entry.contains("pv_std_data"));
    assert!(
        !units.entry.contains("/* libyaml 0.2.5"),
        "separate entry must not inline libyaml implementation"
    );
    let (_, libyaml_src) = units
        .runtime
        .iter()
        .find(|(n, _)| n == "libyaml")
        .expect("libyaml runtime unit");
    assert!(libyaml_src.contains("#include <stdio.h>"));
    assert!(libyaml_src.contains("/* libyaml 0.2.5"));
}

#[test]
fn unicode_case_inline_vs_separate_units() {
    let upper_src = "print(`abc`.upper())\n";
    let upper_single = emit_src(upper_src, "upper_inline.prpl");
    assert!(!upper_single.contains("pv_change_case(prpl_val_t t, bool u) { (void)u; return t; }"));
    assert!(upper_single.contains(prpl_backend_c11::c_runtime::PRPL_VAL_RUNTIME_UNICODE_CASE));

    let upper_units = emit_units_src(upper_src, "upper_sep.prpl");
    assert!(
        upper_units
            .entry
            .contains(prpl_backend_c11::c_runtime::PRPL_VAL_RUNTIME_UNICODE_CASE_DECL)
    );
    assert!(
        !upper_units
            .entry
            .contains(prpl_backend_c11::c_runtime::PRPL_VAL_RUNTIME_UNICODE_CASE)
    );
    assert!(upper_units.runtime.iter().any(|(n, _)| n == "unicode_case"));

    let plain_units = emit_units_src(
        "fn id_txt(x: text): text { return x + `!` }\nprint(id_txt(`abc`))\n",
        "plain_sep.prpl",
    );
    assert!(!plain_units.runtime.iter().any(|(n, _)| n == "unicode_case"));
    assert!(
        plain_units
            .entry
            .contains("pv_change_case(prpl_val_t t, bool u) { (void)u; return t; }")
    );
}

#[test]
fn sharded_units_exact_threshold_and_bridges() {
    let mut below = String::from("let shared = 1\n");
    for i in 0..11 {
        let _ = writeln!(
            below,
            "fn b_{i}(x: text): text {{ return x + `!` + text(shared) }}"
        );
    }
    below.push_str("print(b_0(`a`))\n");
    let u_below = emit_units_src(&below, "below_12.prpl");
    assert!(
        !u_below
            .functions
            .iter()
            .any(|(n, _)| n.starts_with("shard_"))
    );
    assert!(u_below.entry.contains("static prpl_val_t prpl_v_shared;"));

    let mut exact = String::from(
        "use `std/json`\nlet shared = 1\nfn ov(x: int): int { return x + shared }\nfn ov(x: text): text { return x + `!` }\n",
    );
    for i in 0..10 {
        let _ = writeln!(
            exact,
            "fn s_{i}(x: text): text {{ return json.format(x) + text(shared) }}"
        );
    }
    exact.push_str("print(s_0(`a`), ov(1), ov(`b`))\n");
    let u_exact = emit_units_src(&exact, "exact_12.prpl");
    let shards: Vec<&(String, String)> = u_exact
        .functions
        .iter()
        .filter(|(n, _)| n.starts_with("shard_"))
        .collect();
    assert_eq!(shards.len(), 2, "12 fns must produce exactly 2 shards");
    for marker in [
        "\nprpl_val_t prpl_v_shared;\n",
        "\nprpl_val_t prpl_fn_ov(prpl_vrec_t *_env",
        "prpl_rt_",
        "prpl_std_json__format(",
    ] {
        assert!(u_exact.entry.contains(marker), "entry missing {marker}");
    }
    assert!(!u_exact.entry.contains("static prpl_val_t prpl_v_shared;"));
    for (name, body) in &shards {
        for marker in [
            "#include <stdio.h>",
            "PRPL_PACK_ENUM_DEFINED",
            "PRPL_SHARD_API_H",
            "extern prpl_val_t prpl_v_shared;",
            "extern prpl_val_t prpl_fn_ov(",
            "prpl_rt_",
            "#define ",
        ] {
            assert!(body.contains(marker), "{name} missing {marker}");
        }
    }
}

#[test]
fn sharded_units_non_shardable_drain_and_lambdas() {
    let mut drained =
        String::from("fn gen0(): yield int { yield 1 }\nfn gen1(): yield int { yield 2 }\n");
    for i in 0..10 {
        let _ = writeln!(drained, "fn d_{i}(x: text): text {{ return x + `!` }}");
    }
    drained.push_str("print(d_0(`a`))\n");
    let u_drained = emit_units_src(&drained, "drained_10.prpl");
    assert!(
        !u_drained
            .functions
            .iter()
            .any(|(n, _)| n.starts_with("shard_")),
        "10 shardable fns (< 12) must drain back into entry"
    );
    assert!(u_drained.entry.contains("prpl_fn_d_0"));

    let mut with_lam = String::new();
    for i in 0..12 {
        let _ = writeln!(
            with_lam,
            "fn l_{i}(x: text): text {{\nlet f = (s: text) => s + `!`\nreturn f(x)\n}}"
        );
    }
    with_lam.push_str("print(l_0(`a`))\n");
    let u_lam = emit_units_src(&with_lam, "sharded_lam.prpl");
    let lam_shards: Vec<&(String, String)> = u_lam
        .functions
        .iter()
        .filter(|(n, _)| n.starts_with("shard_"))
        .collect();
    assert_eq!(lam_shards.len(), 2);
    assert!(lam_shards.iter().any(|(_, b)| b.contains("prpl_lam_")));
}

#[test]
fn feature_detection_zones_data_and_suspending_io() {
    let time_fmt = emit_src(
        "use `std/time`\nprint(time.zoned(0, `UTC`))\n",
        "feat_time.prpl",
    );
    assert!(time_fmt.contains("#define PRPL_ZONE_DATA 1"));
    let json_fmt = emit_src("use `std/json`\nprint(json.format(1))\n", "feat_json.prpl");
    assert!(!json_fmt.contains("#define PRPL_ZONE_DATA 1"));

    let fn_as = emit_src(
        "fn conv(x: int): text { return (x as text) or `` }\n",
        "feat_as.prpl",
    );
    assert!(fn_as.contains("pv_csv_"));
    let fn_pure = emit_src("fn add1(x: int): int { return x + 1 }\n", "feat_pure.prpl");
    assert!(!fn_pure.contains("pv_csv_"));

    let fn_sleep = emit_src("fn wait() { sleep(1) }\n", "feat_sleep.prpl");
    assert!(fn_sleep.contains("#define PRPL_MODULE_HAS_ASYNC 1"));

    let http_get = emit_src(
        "use `std/http`\nlet _ = http.get(`http://localhost`)\n",
        "feat_http.prpl",
    );
    assert!(http_get.contains("#define PRPL_MODULE_HAS_ASYNC 1"));

    let db_open = emit_src(
        "use `std/db`\nlet _ = db.query(`:memory:`, `SELECT 1`)\n",
        "feat_db.prpl",
    );
    assert!(db_open.contains("#define PRPL_MODULE_HAS_ASYNC 1"));

    let non_http_get = emit_src(
        "use `std/board`\nlet mut b: Board<int> = board.open()\nprint(board.get(b, `k`) or 0)\n",
        "feat_board_get.prpl",
    );
    assert!(!non_http_get.contains("#define PRPL_MODULE_HAS_ASYNC 1"));
}

#[test]
fn word_mask_checks_all_orientations_and_negative_controls() {
    let shl_right = emit_src(
        "let a: u256 = 8\nlet s: u256 = 3\nlet o: u256 = 1\nprint((a & (o << s)) != 0)\n",
        "w_shl_r.prpl",
    );
    assert!(shl_right.contains("pv_bool(pv_word_and_shl_nonzero("));

    let shl_left = emit_src(
        "let a: u256 = 8\nlet s: u256 = 3\nlet o: u256 = 1\nprint(((o << s) & a) == 0)\n",
        "w_shl_l.prpl",
    );
    assert!(shl_left.contains("pv_bool(!pv_word_and_shl_nonzero("));

    let zero_left = emit_src(
        "let a: u256 = 7\nlet b: u256 = 3\nprint(0 != (a & b))\n",
        "w_z_l.prpl",
    );
    assert!(zero_left.contains("pv_bool(pv_word_and_nonzero("));

    let nonzero_rhs = emit_src(
        "let a: u256 = 7\nlet b: u256 = 3\nprint((a & b) != 1)\n",
        "w_nz_r.prpl",
    );
    assert!(!nonzero_rhs.contains("pv_bool(pv_word_and_nonzero("));

    let test_bit = emit_src(
        "let a: u256 = 8\nlet s: u256 = 3\nprint(((a >> s) & 1) != 0)\n",
        "w_tbit.prpl",
    );
    assert!(test_bit.contains("pv_bool(pv_word_test_bit("));

    let not_one_bit = emit_src(
        "let a: u256 = 8\nlet s: u256 = 3\nprint(((a >> s) & 2) != 0)\n",
        "w_not1.prpl",
    );
    assert!(!not_one_bit.contains("pv_bool(pv_word_test_bit("));
    assert!(not_one_bit.contains("pv_bool(pv_word_and_nonzero("));
}

#[test]
fn record_guard_and_yield_loop_rewind_distinguish_scratch() {
    let guard_c = emit_src(
        "type Item = { req: int, opt?: text }\nfn check_item(v: any): bool { return v is Item }\nprint(check_item(1))\n",
        "rec_guard.prpl",
    );
    assert!(guard_c.contains("pv_rec_get_field("));
    assert!(guard_c.contains("\"req\").tag == PV_INT"));
    assert!(!guard_c.contains("\"req\").tag == PV_NULL"));
    assert!(guard_c.contains("\"opt\").tag == PV_NULL ||"));

    let pure_yield = emit_src(
        "let xs = for i in 0..4 { yield i * 2 }\nprint(len(xs))\n",
        "yield_pure.prpl",
    );
    assert!(!pure_yield.contains("_lmark_"));

    let scratch_call_yield = emit_src(
        "fn fmt_i(n: int): int {\nlet s = text(n) + `!`\nreturn len(s)\n}\nlet xs = for i in 0..4 { yield fmt_i(i) }\nprint(len(xs))\n",
        "yield_call.prpl",
    );
    assert!(scratch_call_yield.contains("_lmark_") || scratch_call_yield.contains("_lscope_"));

    let nested_yield = emit_src(
        "let xs = for i in 0..3 {\nlet mut s = 0\nfor j in 0..2 { s += j }\nyield s + i\n}\nprint(len(xs))\n",
        "yield_nested.prpl",
    );
    assert!(nested_yield.contains("_lmark_") || nested_yield.contains("_lscope_"));
}

#[test]
fn sharded_cap_workers_use_unique_function_prefixed_names() {
    let mut src = String::new();
    for i in 0..10 {
        let _ = writeln!(src, "fn pad_{i}(x: int): int {{ return x + {i} }}");
    }
    src.push_str(
        "fn worker_a(xs: int[]): int[] {\n    let ys = for i in 0..len(xs) cap 2 { yield xs[i] + 1 }\n    return ys\n}\n\
fn worker_b(xs: int[]): int[] {\n    let ys = for i in 0..len(xs) cap 2 { yield xs[i] + 2 }\n    return ys\n}\n\
print(pad_0(len(worker_a([1, 2])) + len(worker_b([3, 4]))))\n",
    );
    let parsed = parse(&src, "cap_multi_fn.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "cap_multi_fn.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    let units = emit_native_units(&pir).expect("emit_native_units");
    let mut combined = units.entry.clone();
    for (_, body) in &units.functions {
        combined.push_str(body);
    }
    assert!(
        combined.contains("_capw_worker_a_") && combined.contains("_capw_worker_b_"),
        "expected distinct function-prefixed cap workers in sharded output"
    );
    let single = emit_c11(&pir, None).expect("emit_c11");
    assert!(single.contains("_capw"));
}
