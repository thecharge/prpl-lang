//! Integration tests for `< 10 ms` incremental LSP advisories (`Task 4.10`).

use prpl_config::graph_advisory::LspAdvisoryConfig;
use prpl_lsp::LspServer;
use prpl_lsp::advisory::{
    AdvisoryEngine, ExternalModuleKind, LSP_SEVERITY_ERROR, LSP_SEVERITY_HINT,
    LSP_SEVERITY_INFORMATION, build_advisory_code_actions, build_advisory_code_actions_for_source,
    inspect_hardware_external_diagnostics,
};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::fs;
use std::time::Instant;

fn make_1000_line_prpl_file() -> String {
    let mut s = String::with_capacity(32_000);
    s.push_str("fn huge_fn(a: int, b: int, c: int, d: int, e: int, f: int, g: int) -> int {\n");
    for i in 0..70 {
        let _ = writeln!(s, "    let v{i} = a + {i}");
    }
    s.push_str("    return v0\n}\n");
    for h in 0..4 {
        let _ = writeln!(s, "fn tiny_{h}(x: int) -> int {{\n    return x + {h}\n}}");
    }
    // Pad to ~1,000 lines with valid helper functions
    for k in 0..180 {
        let _ = writeln!(
            s,
            "export fn worker_{k}(x: int) -> int {{\n    let a = x + 1\n    let b = a + 2\n    let c = b + 3\n    return c\n}}"
        );
    }
    s.push_str("fn main() {\n    let _ = huge_fn(1, 2, 3, 4, 5, 6, 7)\n}\n");
    assert!(s.lines().count() >= 1000, "fixture must be >= 1000 lines");
    s
}

#[test]
fn advisory_debug_only_early_cutoff_does_zero_work_on_comment_edits() {
    let mut engine = AdvisoryEngine::new(LspAdvisoryConfig {
        cooldown_ms: 0,
        ..LspAdvisoryConfig::default()
    });
    let uri = "file:///tmp/sample.prpl";
    let v1 =
        "fn unused_helper(x: int) -> int {\n    return x + 1\n}\nfn main() {\n    let y = 1\n}\n";
    let r1 = engine.evaluate(uri, v1, 1_000);
    assert!(!r1.early_cutoff);
    assert_eq!(engine.recomputation_count(), 1);
    assert!(r1.items.iter().any(|i| i.code == "ADV003"));

    // Comment-only edit must trigger 0-work Debug-only early cutoff!
    let v2 = "// Updated doc comment only\nfn unused_helper(x: int) -> int {\n    // inline note\n    return x + 1\n}\nfn main() {\n    let y = 1\n}\n";
    let r2 = engine.evaluate(uri, v2, 2_000);
    assert!(
        r2.early_cutoff,
        "comment-only edit must hit 0-work early cutoff"
    );
    assert_eq!(engine.early_cutoff_count(), 1);
    assert_eq!(engine.recomputation_count(), 1);
    assert_eq!(r2.items, r1.items);
}

#[test]
fn advisory_emits_adv001_to_adv004_with_cooldown_cap_and_quickfixes() {
    let cfg = LspAdvisoryConfig {
        enabled: true,
        cooldown_ms: 500,
        max_diagnostics_per_file: 4,
        ..LspAdvisoryConfig::default()
    };
    let mut engine = AdvisoryEngine::new(cfg);
    let uri = "file:///tmp/big.prpl";
    let src = make_1000_line_prpl_file();

    let r1 = engine.evaluate(uri, &src, 1_000);
    assert!(
        r1.items.len() <= 4,
        "must respect max_diagnostics_per_file cap"
    );
    for item in &r1.items {
        assert!(
            item.severity == LSP_SEVERITY_HINT || item.severity == LSP_SEVERITY_INFORMATION,
            "advisories must only emit HINT (4) or INFORMATION (3)"
        );
    }

    // Immediate structural edit within cooldown window must be suppressed
    let src_edited = format!("{src}\nfn extra_unused() -> int {{ return 0 }}\n");
    let r_cool = engine.evaluate(uri, &src_edited, 1_100);
    assert!(r_cool.cooldown_suppressed);

    // Quick-fixes for ADV001-ADV004
    let range = json!({
        "start": { "line": 0, "character": 0 },
        "end": { "line": 2000, "character": 0 }
    });
    let actions = build_advisory_code_actions(uri, &r1.items, &range);
    assert_eq!(actions.len(), r1.items.len());
    for act in &actions {
        assert_eq!(act["kind"], "quickfix");
        assert!(act["edit"]["changes"][uri].is_array());
    }
}

#[test]
fn advisory_p99_under_10ms_on_1000_line_file() {
    let mut engine = AdvisoryEngine::new(LspAdvisoryConfig {
        cooldown_ms: 0,
        max_diagnostics_per_file: 16,
        ..LspAdvisoryConfig::default()
    });
    let src = make_1000_line_prpl_file();
    let uri = "file:///tmp/perf_1000.prpl";
    // Initial document open seeds the incremental facet cache.
    let _ = engine.evaluate(uri, &src, 0);

    let mut samples_us = Vec::with_capacity(50);
    for iter in 1..=50u64 {
        let variant = format!("{src}\n// edit {iter}\n");
        let t0 = Instant::now();
        let _ = engine.evaluate(uri, &variant, iter * 100);
        samples_us.push(t0.elapsed().as_micros());
    }
    samples_us.sort_unstable();
    let p99_us = samples_us[(samples_us.len() * 99) / 100];
    assert!(
        p99_us < 10_000,
        "incremental advisory p99 must be < 10 ms (10,000 us), got {p99_us} us"
    );
}

#[test]
fn advisory_wired_into_lsp_server_code_actions() {
    let mut srv = LspServer::default();
    let _ = srv.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {}
    }));
    let uri = "file:///tmp/lsp_adv.prpl";
    let src =
        "fn dead_helper(x: int) -> int {\n    return x + 1\n}\nfn main() {\n    let a = 1\n}\n";
    let open_msgs = srv.handle_message(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": { "uri": uri, "languageId": "prpl", "version": 1, "text": src }
        }
    }));
    let diags = open_msgs[0]["params"]["diagnostics"].as_array().unwrap();
    assert!(
        diags
            .iter()
            .any(|d| d["code"] == "ADV003" && d["severity"] == LSP_SEVERITY_HINT),
        "expected ADV003 HINT diagnostic in publishDiagnostics: {diags:?}"
    );

    let act_msgs = srv.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "textDocument/codeAction",
        "params": {
            "textDocument": { "uri": uri },
            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 5, "character": 0 } }
        }
    }));
    let acts = act_msgs[0]["result"].as_array().unwrap();
    let adv3 = acts
        .iter()
        .find(|a| a["title"].as_str().unwrap_or("").contains("ADV003"))
        .expect("expected ADV003 CodeAction quick-fix");
    let updated = apply_lsp_edit(src, &adv3["edit"]["changes"][uri][0]);
    assert!(
        updated.contains("fn _dead_helper(x: int) -> int {"),
        "expected ADV003 quick-fix to prefix identifier in place, got:\n{updated}"
    );
    assert!(
        !updated.contains("// TODO(ADV"),
        "quick-fix must not insert TODO stubs:\n{updated}"
    );
}

fn line_col_to_byte(src: &str, target_line: usize, target_col: usize) -> usize {
    let mut offset = 0usize;
    for (idx, line) in src.split_inclusive('\n').enumerate() {
        if idx == target_line {
            return offset + target_col.min(line.len());
        }
        offset += line.len();
    }
    src.len()
}

fn apply_lsp_edit(src: &str, edit: &Value) -> String {
    let start_line = usize::try_from(edit["range"]["start"]["line"].as_u64().unwrap()).unwrap();
    let start_col = usize::try_from(edit["range"]["start"]["character"].as_u64().unwrap()).unwrap();
    let end_line = usize::try_from(edit["range"]["end"]["line"].as_u64().unwrap()).unwrap();
    let end_col = usize::try_from(edit["range"]["end"]["character"].as_u64().unwrap()).unwrap();
    let start = line_col_to_byte(src, start_line, start_col);
    let end = line_col_to_byte(src, end_line, end_col);
    let new_text = edit["newText"].as_str().unwrap();
    format!("{}{new_text}{}", &src[..start], &src[end..])
}

#[test]
fn advisory_quickfixes_produce_real_prpl_edits_for_adv001_to_adv004() {
    let cfg = LspAdvisoryConfig {
        enabled: true,
        cooldown_ms: 0,
        max_diagnostics_per_file: 16,
        ..LspAdvisoryConfig::default()
    };
    let mut engine = AdvisoryEngine::new(cfg);
    let uri = "file:///tmp/real_quickfixes.prpl";
    let mut src = String::new();
    src.push_str("fn huge_fn(a: int, b: int, c: int, d: int, e: int, f: int, g: int): int {\n");
    for i in 0..70 {
        let _ = writeln!(src, "    let v{i} = a + {i}");
    }
    src.push_str("    return v0\n}\n");
    for h in 0..4 {
        let _ = writeln!(src, "fn tiny_{h}(x: int): int {{\n    return x + {h}\n}}");
    }
    src.push_str("fn main() {\n    let _ = huge_fn(1, 2, 3, 4, 5, 6, 7)\n}\n");

    let res = engine.evaluate(uri, &src, 1_000);
    let range = json!({
        "start": { "line": 0, "character": 0 },
        "end": { "line": 200, "character": 0 }
    });
    let actions = build_advisory_code_actions_for_source(uri, Some(&src), &res.items, &range);

    for code in ["ADV001", "ADV002", "ADV003", "ADV004"] {
        let act = actions
            .iter()
            .find(|a| a["title"].as_str().unwrap_or("").contains(code))
            .unwrap_or_else(|| panic!("missing quick-fix for {code}: {actions:?}"));
        let edit = &act["edit"]["changes"][uri][0];
        let new_text = edit["newText"].as_str().unwrap();
        assert!(
            !new_text.contains("// TODO(ADV"),
            "{code} quick-fix must not contain TODO stub: {new_text:?}"
        );
        let transformed = apply_lsp_edit(&src, edit);
        let parsed = prpl_syntax::parse(&transformed, "<quickfix>");
        assert!(
            parsed.diags.is_empty(),
            "{code} quick-fix must produce valid PRPL syntax, got diags: {:?}\nedit: {new_text}",
            parsed.diags
        );
        match code {
            "ADV001" => assert!(transformed.contains("fn huge_fn_helper(")),
            "ADV002" => assert!(transformed.contains("fn tiny_0_consolidated(x: int)")),
            "ADV003" => assert!(transformed.contains("fn _tiny_0(x: int): int {")),
            "ADV004" => assert!(transformed.contains("type HugeFnInput = {")),
            _ => unreachable!(),
        }
    }
}

#[test]
fn lsp_hardware_external_distinction_fpga_http_c_ffi_and_sv_ip() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(dir.path().join("hw").join("boards")).expect("hw/boards");
    fs::create_dir_all(dir.path().join("hw").join("ips")).expect("hw/ips");
    fs::write(
        dir.path().join("hw").join("boards").join("ice40.toml"),
        "name = \"ice40_hx8k\"\nfamily = \"ice40\"\ndevice = \"hx8k\"\npackage = \"ct256\"\nclock_hz = 12000000\n",
    )
    .expect("board toml");
    fs::write(
        dir.path().join("hw").join("ips").join("uart_core.toml"),
        "name = \"uart_core\"\nversion = \"1.0.0\"\ntop_module = \"uart_tx\"\nclock_domains = [\"clk_sys\", \"clk_io\"]\nsources = [\"rtl/uart_tx.sv\"]\n",
    )
    .expect("ip toml");

    // 1. FPGA + http.fetch -> HDL005 pointing at exact lines.
    let src_http = "use `std/http`\nfn run(x: u8): u8 {\n    let _r = http.fetch(`https://example.com`)\n    return x\n}\n";
    let res_http = inspect_hardware_external_diagnostics(dir.path(), src_http);
    assert!(
        res_http
            .diagnostics
            .iter()
            .any(|d| d.code == "HDL005" && d.severity == LSP_SEVERITY_ERROR && d.line == 0),
        "expected HDL005 on line 0 for use std/http: {:?}",
        res_http.diagnostics
    );
    assert!(
        res_http
            .diagnostics
            .iter()
            .any(|d| d.code == "HDL005" && d.line == 2 && d.symbol == "http.fetch"),
        "expected HDL005 on line 2 for http.fetch: {:?}",
        res_http.diagnostics
    );

    // 2. FPGA + C extern fn -> HDL006 + CExternFfi classification.
    let src_ffi = "fn ok(a: u8): u8 { return a }\nextern fn c_helper(x: int): int\n";
    let res_ffi = inspect_hardware_external_diagnostics(dir.path(), src_ffi);
    assert!(
        res_ffi
            .external_modules
            .contains(&ExternalModuleKind::CExternFfi)
    );
    assert!(
        res_ffi
            .diagnostics
            .iter()
            .any(|d| d.code == "HDL006" && d.line == 1 && d.symbol == "c_helper"),
        "expected HDL006 on line 1 for extern fn c_helper: {:?}",
        res_ffi.diagnostics
    );

    // 3. FPGA + hw/ips/*.toml SystemVerilog IP -> recognized as SystemVerilogIp with 0 errors.
    let src_clean = "use `std/bits`\nfn top(a: u8): u8 { return a }\n";
    let res_clean = inspect_hardware_external_diagnostics(dir.path(), src_clean);
    assert!(
        res_clean.diagnostics.is_empty(),
        "clean synthesizable FPGA source with hw/ips/*.toml must emit 0 errors: {:?}",
        res_clean.diagnostics
    );
    assert!(
        res_clean
            .external_modules
            .contains(&ExternalModuleKind::SystemVerilogIp {
                top_module: "uart_tx".to_owned(),
                clock_domains: vec!["clk_sys".to_owned(), "clk_io".to_owned()],
            })
    );
}

#[test]
fn lsp_mcu_target_flags_extern_without_stack_bytes_and_hosted_imports() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(dir.path().join("boards")).expect("boards");
    fs::write(
        dir.path().join("boards").join("stm32f4.toml"),
        "name = \"stm32f407\"\narch = \"thumbv7em\"\n",
    )
    .expect("mcu board toml");

    let src_bad = "use `std/http`\nextern fn hal_spi(x: u32): u32\n";
    let res_bad = inspect_hardware_external_diagnostics(dir.path(), src_bad);
    assert!(
        res_bad
            .external_modules
            .contains(&ExternalModuleKind::CExternFfi)
    );
    assert!(
        res_bad
            .diagnostics
            .iter()
            .any(|d| d.code == "MCU002" && d.line == 0 && d.symbol == "std/http"),
        "expected MCU002 on line 0 for std/http: {:?}",
        res_bad.diagnostics
    );
    assert!(
        res_bad
            .diagnostics
            .iter()
            .any(|d| d.code == "MCU001" && d.line == 1 && d.symbol == "hal_spi"),
        "expected MCU001 on line 1 for extern fn lacking @stack_bytes: {:?}",
        res_bad.diagnostics
    );

    let src_ok = "@stack_bytes(256)\nextern fn hal_spi(x: u32): u32\n";
    let res_ok = inspect_hardware_external_diagnostics(dir.path(), src_ok);
    assert!(
        res_ok.diagnostics.is_empty(),
        "MCU extern fn with @stack_bytes(256) must emit 0 errors: {:?}",
        res_ok.diagnostics
    );
}
