use super::*;
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "feat.prpl");
    assert!(parsed.diags.is_empty(), "{src}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "feat.prpl");
    lower_program(&parsed.program, &checked)
}

#[test]
fn unicode_case_and_suspending_io_detection() {
    for imp in ["std/text", "std/http", "std/grep", "std/regex"] {
        let m = lower(&format!("use `{imp}`\nlet x = 1\n"));
        assert!(!module_uses_unicode_case(&m), "{imp} without case call");
    }
    assert!(module_uses_unicode_case(&lower(
        "use `std/text`\nlet s = text.upper(`a`)\n"
    )));
    assert!(module_uses_unicode_case(&lower("let s = `a`.upper()\n")));
    assert!(module_uses_unicode_case(&lower(
        "fn f(): text { return `a`.lower() }\n"
    )));
    assert!(module_uses_unicode_case(&lower(
        "test `t` { let _ = `a`.upper() }\n"
    )));
    assert!(!module_uses_unicode_case(&lower(
        "fn f(x: int): int { return x + 1 }\n"
    )));

    assert!(module_has_suspending_io(&lower("sleep(1)\n")));
    assert!(module_has_suspending_io(&lower("fn f() { sleep(1) }\n")));
    assert!(module_has_suspending_io(&lower(
        "use `std/http`\nlet _ = http.get(`http://x`)\n"
    )));
    assert!(module_has_suspending_io(&lower(
        "use `std/db`\nlet _ = db.open(`:memory:`)\n"
    )));
    assert!(!module_has_suspending_io(&lower(
        "fn f(x: int): int { return x }\n"
    )));
}

#[test]
fn data_runtime_and_std_feature_flags_matrix() {
    assert!(!module_needs_data_runtime(&lower(
        "fn f(x: int): int { return x + 1 }\n"
    )));
    assert!(!module_needs_data_runtime(&lower(
        "for i in 0..2 {\nlet _ = i\n}\n"
    )));
    for src in [
        "fn f() {\ndefer print(1)\n}\n",
        "let x = 1 as float\n",
        "fn f(xs: int[]) {\nfor x in xs {\nlet _ = x\n}\n}\n",
    ] {
        assert!(module_needs_data_runtime(&lower(src)), "{src}");
    }

    let cases: &[(&str, u32)] = &[
        (
            "use `std/http`\n",
            StdRuntimeFeatures::HTTP
                | StdRuntimeFeatures::STAGE_RPC
                | StdRuntimeFeatures::REGEX_FS
                | StdRuntimeFeatures::DATA,
        ),
        (
            "use `std/grep`\n",
            StdRuntimeFeatures::GREP | StdRuntimeFeatures::REGEX_FS,
        ),
        ("use `std/fs`\n", StdRuntimeFeatures::REGEX_FS),
        ("use `std/log`\n", StdRuntimeFeatures::STAGE_RPC),
        ("use `std/frame`\n", StdRuntimeFeatures::FRAME),
        ("use `std/plot`\n", StdRuntimeFeatures::PLOT),
        ("use `std/integrate`\n", StdRuntimeFeatures::INTEGRATE),
        ("use `std/optimize`\n", StdRuntimeFeatures::OPTIMIZE),
        ("use `std/bpe`\n", StdRuntimeFeatures::BPE),
        ("use `std/db`\n", StdRuntimeFeatures::DB),
        ("use `std/iso`\n", StdRuntimeFeatures::REGISTRY),
        ("use `std/sort`\n", StdRuntimeFeatures::SORT_SEARCH),
        ("use `std/search`\n", StdRuntimeFeatures::SORT_SEARCH),
        ("use `std/graph`\n", StdRuntimeFeatures::GRAPH),
        ("use `std/math`\n", StdRuntimeFeatures::SCI),
        ("use `std/fft`\n", StdRuntimeFeatures::SCI),
        ("use `std/gpu`\n", StdRuntimeFeatures::GPU),
        (
            "use `std/time`\nlet _ = time.format(0, `%Y`)\n",
            StdRuntimeFeatures::ZONES,
        ),
    ];
    for (src, expected_bits) in cases {
        let feats = std_runtime_features(&lower(src));
        assert_eq!(feats.bits() & expected_bits, *expected_bits, "{src}");
    }
}

#[test]
fn std_feature_edge_cases_data_and_yaml() {
    let pure_fn = std_runtime_features(&lower("fn f(x: int): int { return x + 1 }\n"));
    assert_eq!(pure_fn.bits(), 0);
    assert!(
        std_runtime_features(&lower("test `t` { assert(true) }\n"))
            .has(StdRuntimeFeatures::STAGE_RPC)
    );
    assert!(std_runtime_features(&lower("type R = { x: int }\n")).has(StdRuntimeFeatures::DATA));
    assert!(!std_runtime_features(&lower("let x = 1\n")).has(StdRuntimeFeatures::DATA));
    assert!(
        !std_runtime_features(&lower("use `std/bits`\nuse `std/text`\nlet x = 1\n"))
            .has(StdRuntimeFeatures::DATA)
    );
    assert!(
        std_runtime_features(&lower("use `std/bits`\nlet x = 1\n")).has(StdRuntimeFeatures::BITS)
    );
    assert!(
        !std_runtime_features(&lower("use `std/data`\nlet _ = data.parse(`1`, `json`)\n"))
            .has(StdRuntimeFeatures::YAML)
    );
    assert!(
        std_runtime_features(&lower(
            "use `std/data`\nlet _ = data.parse(`a: 1`, `yaml`)\n"
        ))
        .has(StdRuntimeFeatures::YAML)
    );
}

#[test]
fn std_feature_edge_cases_zones_and_mem() {
    assert!(
        std_runtime_features(&lower("use `std/regex`\n"))
            .has(StdRuntimeFeatures::GREP | StdRuntimeFeatures::REGEX_FS)
    );
    assert!(std_runtime_features(&lower("use `std/crypto`\n")).has(StdRuntimeFeatures::REGEX_FS));
    assert!(
        !std_runtime_features(&lower("use `std/time`\nlet _ = time.now()\n"))
            .has(StdRuntimeFeatures::ZONES)
    );
    assert!(
        !std_runtime_features(&lower("use `std/frame`\nlet x = 1\n"))
            .has(StdRuntimeFeatures::ZONES)
    );
    let mem_limit_only = std_runtime_features(&lower(
        "use `std/mem`\nlet _ = mem.limit(1<MB>) { return 1 }\n",
    ));
    assert!(mem_limit_only.has(StdRuntimeFeatures::DATA));
    assert!(!mem_limit_only.has(StdRuntimeFeatures::SYSTEM));
    assert!(!mem_limit_only.has(StdRuntimeFeatures::REACTOR));
    assert!(
        std_runtime_features(&lower("use `std/mem`\nlet _ = mem.used()\n"))
            .has(StdRuntimeFeatures::SYSTEM)
    );
}

#[test]
fn suspending_io_and_time_zone_methods() {
    assert!(!module_has_suspending_io(&lower(
        "use `std/http`\nlet _ = http.parse(`GET / HTTP/1.1`)\n"
    )));
    assert!(module_has_suspending_io(&lower(
        "use `std/http`\nlet _ = http.post(`http://x`, ``)\n"
    )));
    for method in ["put", "delete", "patch", "head", "request"] {
        let src = format!("use `std/http`\nlet _ = http.{method}(`http://x`)\n");
        assert!(module_has_suspending_io(&lower(&src)), "{method}");
    }
    for method in ["zoned", "resolve", "add_calendar_days", "parse"] {
        let src = format!("use `std/time`\nlet _ = time.{method}(0)\n");
        assert!(
            std_runtime_features(&lower(&src)).has(StdRuntimeFeatures::ZONES),
            "{method}"
        );
    }
    assert!(
        std_runtime_features(&lower("use `std/frame`\nlet _ = x.resample(1)\n"))
            .has(StdRuntimeFeatures::ZONES)
    );
}
