//! Integration tests for `prpl-backend-hdl` (`Task 9.8`):
//! - Pluggable `hw/boards/*.toml`, `ts2v` `*.board.json`, `hw/ips/*.toml`, `hw/pdks/*.toml`
//! - Deterministic IEEE 1800-2017 `SystemVerilog` + SVA + `SymbiYosys` `.sby` emission
//! - Negative controls: inferred latch (`HDL001`), Tarjan comb-loop (`HDL002`), CDC (`HDL003`).

use prpl_backend_hdl::{
    CdcSyncKind, ClockDomain, HdlAlwaysComb, HdlAlwaysFf, HdlCdcSynchronizer, HdlCombBranch,
    HdlModule, HdlPort, HdlSignal, HdlSvaProperty, PortDir, compile_hdl_module, load_hw_board_toml,
    load_hw_ip_toml, load_hw_pdk_toml, load_ts2v_board_json,
};
use std::collections::{BTreeMap, BTreeSet};

fn port(name: &str, dir: PortDir, width: u16, clock_domain: Option<ClockDomain>) -> HdlPort {
    HdlPort {
        name: name.into(),
        dir,
        width,
        signed: false,
        clock_domain,
    }
}

fn sig(name: &str, width: u16, clock_domain: Option<ClockDomain>, is_reg: bool) -> HdlSignal {
    HdlSignal {
        name: name.into(),
        width,
        signed: false,
        clock_domain,
        is_reg,
    }
}

fn base_counter_module() -> HdlModule {
    let clk_a = ClockDomain::new("clk_a");
    let clk_b = ClockDomain::new("clk_b");
    HdlModule {
        name: "safe_counter".into(),
        clocks: BTreeSet::from([clk_a.clone(), clk_b.clone()]),
        ports: vec![
            port("clk_a", PortDir::Input, 1, None),
            port("clk_b", PortDir::Input, 1, None),
            port("rst", PortDir::Input, 1, None),
            port("en", PortDir::Input, 1, Some(clk_a.clone())),
            port("count", PortDir::Output, 8, Some(clk_a.clone())),
            port("pulse_b", PortDir::Output, 1, Some(clk_b.clone())),
        ],
        signals: vec![
            sig("next_count", 8, None, false),
            sig("flag_a", 1, Some(clk_a.clone()), true),
            sig("flag_b_sync", 1, Some(clk_b.clone()), true),
        ],
        synchronizers: vec![HdlCdcSynchronizer {
            name: "sync_flag".into(),
            src_signal: "flag_a".into(),
            src_domain: clk_a.clone(),
            dst_signal: "flag_b_sync".into(),
            dst_domain: clk_b.clone(),
            kind: CdcSyncKind::Sync2Ff,
        }],
        comb_blocks: vec![HdlAlwaysComb {
            name: "next_state".into(),
            default_assigns: BTreeMap::from([(
                "next_count".into(),
                ("count".into(), vec!["count".into()]),
            )]),
            branches: vec![HdlCombBranch {
                cond: Some("en".into()),
                assigns: BTreeMap::from([(
                    "next_count".into(),
                    ("count + 8'd1".into(), vec!["count".into()]),
                )]),
            }],
        }],
        ff_blocks: vec![
            HdlAlwaysFf {
                name: "reg_a".into(),
                clock: clk_a.clone(),
                reset: Some("rst".into()),
                assigns: BTreeMap::from([
                    (
                        "count".into(),
                        ("next_count".into(), vec!["next_count".into()]),
                    ),
                    ("flag_a".into(), ("count[7]".into(), vec!["count".into()])),
                ]),
            },
            HdlAlwaysFf {
                name: "reg_b".into(),
                clock: clk_b,
                reset: Some("rst".into()),
                assigns: BTreeMap::from([(
                    "pulse_b".into(),
                    ("flag_b_sync".into(), vec!["flag_b_sync".into()]),
                )]),
            },
        ],
        sva_properties: vec![HdlSvaProperty {
            name: "p_count_bounded".into(),
            clock: clk_a,
            guard: None,
            expr: "count <= 8'hFF".into(),
            is_reset_check: false,
        }],
    }
}

#[test]
fn emits_deterministic_systemverilog_sva_and_sby() {
    let board = load_ts2v_board_json(
        r#"{"name":"ice40_hx8k","family":"ice40","device":"hx8k","package":"ct256","clockHz":12000000,"pins":{"clk_a":"J3"}}"#,
    )
    .expect("ts2v board json");
    let module = base_counter_module();
    let b1 = compile_hdl_module(&module, Some(&board), 20).expect("valid module must compile");
    let b2 = compile_hdl_module(&module, Some(&board), 20).expect("deterministic re-emit");
    assert_eq!(b1.sv_sha256, b2.sv_sha256);
    assert_eq!(b1.sv_source, b2.sv_source);
    assert!(b1.sv_source.contains("module safe_counter ("));
    assert!(b1.sv_source.contains("always_comb begin"));
    assert!(b1.sv_source.contains("always_ff @(posedge clk_a) begin"));
    assert!(b1.sv_source.contains("sync_flag_meta <= flag_a;"));
    assert!(b1.sv_source.contains("`ifdef FORMAL"));
    assert!(b1.sv_source.contains("always @(posedge clk_a) begin"));
    assert!(b1.sv_source.contains("if (!rst) begin : p_count_bounded"));
    assert!(b1.sv_source.contains("assert(count <= 8'hFF);"));
    assert!(!b1.sv_source.contains("assert property"));
    assert!(b1.sby_script.contains("read -formal -sv safe_counter.sv"));
    assert!(b1.sby_script.contains("smtbmc z3"));
}

#[test]
fn negative_control_inferred_latch_rejected_hdl001() {
    let mut module = base_counter_module();
    module.comb_blocks[0].default_assigns.clear();
    let err = compile_hdl_module(&module, None, 10).expect_err("inferred latch must fail closed");
    assert!(err.iter().any(|d| d.code == "HDL001"), "diags: {err:?}");
}

#[test]
fn negative_control_tarjan_combinational_loop_rejected_hdl002() {
    let mut module = base_counter_module();
    module.comb_blocks.push(HdlAlwaysComb {
        name: "cyclic_comb".into(),
        default_assigns: BTreeMap::from([
            ("w_a".into(), ("w_b".into(), vec!["w_b".into()])),
            ("w_b".into(), ("w_c".into(), vec!["w_c".into()])),
            ("w_c".into(), ("w_a".into(), vec!["w_a".into()])),
        ]),
        branches: vec![],
    });
    let err = compile_hdl_module(&module, None, 10).expect_err("comb loop must fail closed");
    assert!(err.iter().any(|d| d.code == "HDL002"), "diags: {err:?}");

    let mut self_loop = base_counter_module();
    self_loop.comb_blocks.push(HdlAlwaysComb {
        name: "self_loop".into(),
        default_assigns: BTreeMap::from([("x".into(), ("~x".into(), vec!["x".into()]))]),
        branches: vec![],
    });
    let err2 = compile_hdl_module(&self_loop, None, 10).expect_err("self-loop must fail closed");
    assert!(err2.iter().any(|d| d.code == "HDL002"), "diags: {err2:?}");
}

#[test]
fn negative_control_unsynchronized_cdc_crossing_rejected_hdl003() {
    let mut module = base_counter_module();
    // Directly read `flag_a` (Clock<clk_a>) inside `reg_b` (Clock<clk_b>) without Sync2Ff.
    module.ff_blocks[1]
        .assigns
        .insert("pulse_b".into(), ("flag_a".into(), vec!["flag_a".into()]));
    let err = compile_hdl_module(&module, None, 10).expect_err("CDC violation must fail closed");
    assert!(err.iter().any(|d| d.code == "HDL003"), "diags: {err:?}");
}

#[test]
fn loads_hw_board_ip_and_pdk_toml_manifests() {
    let board = load_hw_board_toml(
        "name = \"ulx3s\"\nfamily = \"ecp5\"\ndevice = \"85f\"\npackage = \"CABGA381\"\nclock_hz = 25000000\n[pins]\nclk = \"G2\"\n",
    )
    .expect("hw board toml");
    assert_eq!(board.family, "ecp5");
    assert_eq!(board.pins.get("clk").map(String::as_str), Some("G2"));

    let ip = load_hw_ip_toml(
        "name = \"uart_core\"\nversion = \"1.0.0\"\ntop_module = \"uart_tx\"\nclock_domains = [\"clk_sys\"]\nsources = [\"rtl/uart_tx.sv\"]\n",
    )
    .expect("hw ip toml");
    assert_eq!(ip.top_module, "uart_tx");

    let pdk = load_hw_pdk_toml(
        "name = \"sky130A\"\nstd_cell_lib = \"sky130_fd_sc_hd\"\nvdd_mv = 1800\n[corners]\ntt = \"tt_025C_1v80\"\n",
    )
    .expect("hw pdk toml");
    assert_eq!(pdk.vdd_mv, 1800);
}

#[test]
fn natural_decorator_free_prpl_lowers_to_fsm_lanes_and_sva() {
    let prpl_src = r"
enum TrafficState { Red, Green, Yellow }

fn add_comb(a: u8, b: u8): u8 {
    for i in 0..4 {
        let _lane = i
    }
    return a + b
}

fn fsm_step(clk: Clock<sys>, state: TrafficState, go: bool): TrafficState {
    if go {
        return Green
    } else {
        return Red
    }
}

prove `non_negative` {
    assert(add_comb_out >= 0)
}
";
    let bundle = prpl_backend_hdl::emit_from_prpl_source("traffic_top", prpl_src, None, 16)
        .expect("natural PRPL must lower and pass all HDL checks");
    assert!(bundle.sv_source.contains("module traffic_top ("));
    assert!(bundle.sv_source.contains("always_comb begin"));
    assert!(bundle.sv_source.contains("always_ff @(posedge sys) begin"));
    assert!(bundle.sv_source.contains("lane_i_0 = 8'd0;"));
    assert!(bundle.sv_source.contains("lane_i_3 = 8'd3;"));
    assert!(
        bundle
            .sv_source
            .contains("if (!rst) begin : p_non_negative")
    );
    assert!(bundle.sv_source.contains("assert((add_comb_out >= 0));"));
    assert!(
        bundle
            .sv_source
            .contains("if (f_past_valid_sys && $past(rst)) begin : p_fsm_step_reset_state")
    );
    assert!(!bundle.sv_source.contains("assert property"));
    assert!(bundle.sby_script.contains("prep -top traffic_top"));
}

#[test]
fn infers_bit_widths_fsm_memory_and_rejects_hosted_stdlib() {
    // Hosted-only std/* imports must fail closed with HDL005; synthesizable std/bits passes.
    let synth_ok = prpl_backend_hdl::emit_from_prpl_source(
        "bits_ok",
        "use `std/bits`\nfn mask(x: u8): u8 { return x }\n",
        None,
        8,
    );
    assert!(synth_ok.is_ok(), "std/bits must be synthesizable");
    let hosted_err = prpl_backend_hdl::emit_from_prpl_source(
        "bad_fs",
        "use `std/fs`\nfn mask(x: u8): u8 { return x }\n",
        None,
        8,
    )
    .expect_err("hosted std/fs must fail closed in HDL");
    assert!(hosted_err.iter().any(|d| d.code == "HDL005"));

    // Verify automatic bit-width, FSM encoding, and memory resource inference.
    assert_eq!(prpl_backend_hdl::infer_range_bit_width(0, 100), 7);
    assert_eq!(prpl_backend_hdl::infer_range_bit_width(-8, 7), 4);
    assert_eq!(
        prpl_backend_hdl::infer_fsm_encoding(3),
        prpl_backend_hdl::FsmEncoding::OneHot
    );
    assert_eq!(
        prpl_backend_hdl::infer_fsm_encoding(12),
        prpl_backend_hdl::FsmEncoding::Binary
    );
    assert_eq!(
        prpl_backend_hdl::infer_memory_resource(16, 8),
        prpl_backend_hdl::MemoryResource::FlipFlop
    );
    assert_eq!(
        prpl_backend_hdl::infer_memory_resource(128, 16),
        prpl_backend_hdl::MemoryResource::LutRam
    );
    assert_eq!(
        prpl_backend_hdl::infer_memory_resource(1024, 32),
        prpl_backend_hdl::MemoryResource::BlockRam
    );
}

#[test]
fn strict_allowlist_hdl005_rejects_http_fetch_and_aliased_hosted_calls() {
    let http_src = r"
use `std/http`
fn poll_api(x: u8): u8 {
    let _resp = http.fetch(`https://example.com`)
    return x
}
";
    let err = prpl_backend_hdl::emit_from_prpl_source("bad_http", http_src, None, 8)
        .expect_err("std/http + http.fetch must fail closed with HDL005");
    assert!(
        err.iter().any(|d| d.code == "HDL005"
            && d.message.contains("std/http")
            && d.message.contains("std/bits")),
        "expected HDL005 naming std/http and allowed synthesizable modules, got: {err:?}"
    );

    let aliased_src = r"
use `std/http` as web
fn poll_alias(x: u8): u8 {
    let _resp = web.fetch(`https://example.com`)
    return x
}
";
    let err_alias = prpl_backend_hdl::emit_from_prpl_source("bad_alias", aliased_src, None, 8)
        .expect_err("aliased web.fetch must fail closed with HDL005");
    assert!(
        err_alias.iter().any(|d| d.code == "HDL005"
            && d.message.contains("hosted/network call")
            && d.message.contains("fetch")),
        "expected HDL005 detecting aliased web.fetch call, got: {err_alias:?}"
    );

    let non_allowlisted = "use `std/json`\nfn f(x: u8): u8 { return x }\n";
    let err_json = prpl_backend_hdl::emit_from_prpl_source("bad_json", non_allowlisted, None, 8)
        .expect_err("any std/* outside SYNTHESIZABLE allowlist must fail closed with HDL005");
    assert!(
        err_json
            .iter()
            .any(|d| d.code == "HDL005" && d.message.contains("std/json")),
        "diags: {err_json:?}"
    );
}

#[test]
fn c_extern_fn_rejected_hdl006_while_hw_ip_toml_succeeds_with_cdc() {
    let c_ffi_src = r"
extern fn c_helper(x: int): int
fn top(a: u8): u8 { return a }
";
    let err = prpl_backend_hdl::emit_from_prpl_source("bad_ffi", c_ffi_src, None, 8)
        .expect_err("C extern fn must fail closed in FPGA/ASIC backend");
    let expected_msg = "external C FFI 'extern fn c_helper' cannot synthesize to FPGA/ASIC hardware; declare external SystemVerilog modules in hw/ips/*.toml instead";
    assert!(
        err.iter()
            .any(|d| d.code == "HDL006" && d.message == expected_msg),
        "expected exact HDL006 diagnostic, got: {err:?}"
    );

    // Positive control: external SystemVerilog IP declared via hw/ips/*.toml with CDC domains.
    let ip = load_hw_ip_toml(
        "name = \"spi_bridge\"\nversion = \"1.2.0\"\ntop_module = \"spi_cdc_top\"\nclock_domains = [\"clk_a\", \"clk_b\"]\nsources = [\"rtl/spi_cdc_top.sv\"]\n",
    )
    .expect("valid hw/ips/*.toml manifest");
    assert_eq!(ip.top_module, "spi_cdc_top");
    assert_eq!(ip.clock_domains, vec!["clk_a", "clk_b"]);

    let module = base_counter_module();
    let bundle = compile_hdl_module(&module, None, 12)
        .expect("HDL module paired with external SV IP CDC domains must compile cleanly");
    for dom in &ip.clock_domains {
        assert!(
            bundle.clock_domains.contains(dom),
            "expected CDC domain `{dom}` tracked in bundle: {:?}",
            bundle.clock_domains
        );
    }
}

#[test]
fn controller_prpl_emits_real_sva_nested_branches_and_unrolled_loops() {
    let controller_src = include_str!("../../../examples/fpga_hdl/controller.prpl");
    let bundle =
        prpl_backend_hdl::emit_from_prpl_source("controller_top", controller_src, None, 20)
            .expect("examples/fpga_hdl/controller.prpl must lower cleanly");

    // 1. Yosys-0.33-compatible immediate clocked assertions bound strictly to emitted RTL nets.
    for forbidden in [
        "assert property",
        "|->",
        "|=>",
        "next_count(",
        "lane_mix(",
        "(c >= 0)",
        "(lim >= 1)",
    ] {
        assert!(
            !bundle.sv_source.contains(forbidden),
            "forbidden construct `{forbidden}` in emitted SV:\n{}",
            bundle.sv_source
        );
    }
    for required in [
        "if (f_past_valid_clk && $past(rst)) begin : p_controller_step_reset_state",
        "if (!rst) begin : p_counter_never_exceeds_limit_0",
        "assert(((next_count_out >= count) && (next_count_out <= limit)));",
        "if (!rst) begin : p_counter_never_exceeds_limit_1",
        "assert((next_count_out == count));",
        "if (!rst) begin : p_lane_mix_adds_constant_offset",
        "assert((lane_mix_out == (seed + 18)));",
        "count > limit",
        "((controller_step_state == 3) && clear)",
    ] {
        assert!(
            bundle.sv_source.contains(required),
            "missing required construct `{required}` in emitted SV:\n{}",
            bundle.sv_source
        );
    }
}

#[test]
fn adversarial_vacuous_prove_and_real_loop_body_lowering() {
    // 1. A `prove` block with zero assertions must fail closed (never emit vacuous 1'b1).
    let vacuous_src = r"
fn id(x: u8): u8 { return x }
prove `empty_prove` {
    let y = 1
}
";
    let err = prpl_backend_hdl::emit_from_prpl_source("vacuous_top", vacuous_src, None, 8)
        .expect_err("prove block with zero assertions must fail closed");
    assert!(
        err.iter().any(|d| d.code == "HDL007"),
        "expected HDL007 for vacuous prove block, got: {err:?}"
    );

    // 2. Bounded `for` loop lowers actual body expressions (not dummy `lane = 8'd<k>`).
    let loop_src = r"
fn scaled_lanes(seed: u8): u8 {
    for i in 0..3 {
        let tap = seed + i * 2
    }
    return seed
}
";
    let bundle = prpl_backend_hdl::emit_from_prpl_source("loop_top", loop_src, None, 8)
        .expect("real bounded loop body must lower");
    assert!(
        bundle.sv_source.contains("tap_i_0 = (seed + (8'd0 * 2));"),
        "expected real lowered loop iteration 0:\n{}",
        bundle.sv_source
    );
    assert!(
        bundle.sv_source.contains("tap_i_2 = (seed + (8'd2 * 2));"),
        "expected real lowered loop iteration 2:\n{}",
        bundle.sv_source
    );

    // 3. Unsupported statement in bounded `for` loop fails closed with HDL004.
    let bad_loop_src = r"
fn bad_loop(x: u8): u8 {
    for i in 0..2 {
        return x
    }
    return x
}
";
    let err_loop = prpl_backend_hdl::emit_from_prpl_source("bad_loop_top", bad_loop_src, None, 8)
        .expect_err("unsupported statement inside bounded for loop must fail closed");
    assert!(
        err_loop.iter().any(|d| d.code == "HDL004"),
        "expected HDL004 for unsupported loop body, got: {err_loop:?}"
    );
}

fn cdc_bridge_module() -> HdlModule {
    let clk_a = ClockDomain::new("clk_a");
    let clk_b = ClockDomain::new("clk_b");
    HdlModule {
        name: "cdc_bridge".into(),
        clocks: BTreeSet::from([clk_a.clone(), clk_b.clone()]),
        ports: vec![
            port("clk_a", PortDir::Input, 1, None),
            port("clk_b", PortDir::Input, 1, None),
            port("ctrl_a", PortDir::Input, 8, Some(clk_a.clone())),
            port("ctrl_b", PortDir::Output, 8, Some(clk_b.clone())),
            port("data_a", PortDir::Input, 16, Some(clk_a.clone())),
            port("data_b", PortDir::Output, 16, Some(clk_b.clone())),
        ],
        signals: vec![
            sig("ctrl_b_sync", 8, Some(clk_b.clone()), true),
            sig("data_b_fifo", 16, Some(clk_b.clone()), true),
        ],
        synchronizers: vec![
            HdlCdcSynchronizer {
                name: "sync_ctrl".into(),
                src_signal: "ctrl_a".into(),
                src_domain: clk_a.clone(),
                dst_signal: "ctrl_b_sync".into(),
                dst_domain: clk_b.clone(),
                kind: CdcSyncKind::Sync2Ff,
            },
            HdlCdcSynchronizer {
                name: "fifo_data".into(),
                src_signal: "data_a".into(),
                src_domain: clk_a,
                dst_signal: "data_b_fifo".into(),
                dst_domain: clk_b.clone(),
                kind: CdcSyncKind::AsyncFifo,
            },
        ],
        comb_blocks: vec![],
        ff_blocks: vec![HdlAlwaysFf {
            name: "out_b".into(),
            clock: clk_b,
            reset: None,
            assigns: BTreeMap::from([
                (
                    "ctrl_b".into(),
                    ("ctrl_b_sync".into(), vec!["ctrl_b_sync".into()]),
                ),
                (
                    "data_b".into(),
                    ("data_b_fifo".into(), vec!["data_b_fifo".into()]),
                ),
            ]),
        }],
        sva_properties: vec![],
    }
}

#[test]
fn cdc_sync2ff_preserves_multibit_width_and_async_fifo_emits_gray_coded_crossing() {
    let module = cdc_bridge_module();
    let bundle = compile_hdl_module(&module, None, 12).expect("CDC bridge must compile");
    // 1. Multi-bit Sync2Ff preserves the 8-bit width instead of truncating to 1 bit.
    assert!(
        bundle.sv_source.contains("logic [7:0] sync_ctrl_meta;"),
        "expected 8-bit Sync2Ff metastability register:\n{}",
        bundle.sv_source
    );
    assert!(
        !bundle.sv_source.contains("logic sync_ctrl_meta;"),
        "multi-bit Sync2Ff must never truncate to 1 bit"
    );

    // 2. AsyncFifo emits a dual-clock gray-coded pointer + 2-FF synchronized FIFO crossing.
    assert!(
        bundle
            .sv_source
            .contains("logic [15:0] fifo_data_mem [0:3];"),
        "expected 16-bit dual-port FIFO storage:\n{}",
        bundle.sv_source
    );
    for needle in [
        "fifo_data_wr_ptr_bin",
        "fifo_data_wr_ptr_gray",
        "fifo_data_rd_ptr_bin",
        "fifo_data_rd_ptr_gray",
        "fifo_data_rd_ptr_gray_sync1 <= fifo_data_rd_ptr_gray;",
        "fifo_data_rd_ptr_gray_sync2 <= fifo_data_rd_ptr_gray_sync1;",
        "fifo_data_wr_ptr_gray_sync1 <= fifo_data_wr_ptr_gray;",
        "fifo_data_wr_ptr_gray_sync2 <= fifo_data_wr_ptr_gray_sync1;",
        "always_ff @(posedge clk_a) begin",
        "always_ff @(posedge clk_b) begin",
    ] {
        assert!(
            bundle.sv_source.contains(needle),
            "missing AsyncFifo construct `{needle}` in:\n{}",
            bundle.sv_source
        );
    }
    assert!(
        !bundle.sv_source.contains("data_b_fifo <= data_a;"),
        "AsyncFifo must never emit a raw single-flop dst <= src crossing"
    );
}

#[test]
fn sby_emitter_sanitizes_and_rejects_injected_identifiers() {
    let mut bad_mod = base_counter_module();
    bad_mod.name = "safe_counter\n!rm -rf /; [files]".into();

    // Fail-closed validation rejects newlines, whitespace, and shell/config metacharacters.
    let err_mod = prpl_backend_hdl::emit_sv::try_emit_symbiyosys_sby(&bad_mod, "safe.sv", 10)
        .expect_err("injected module.name must be rejected");
    assert_eq!(err_mod.code, "HDL008");

    let good_mod = base_counter_module();
    for bad_file in [
        "top.sv\n[script]\n!id",
        "top.sv\r\nprep -top evil",
        "top;rm -rf /.sv",
        "../escape.sv",
        "has space.sv",
        "-leading_dash.sv",
    ] {
        let err_file = prpl_backend_hdl::emit_sv::try_emit_symbiyosys_sby(&good_mod, bad_file, 10)
            .expect_err("malicious sv_filename must be rejected");
        assert_eq!(err_file.code, "HDL008");
    }

    // Sanitizing emitter strips all forbidden characters so no directive injection is possible.
    let sanitized =
        prpl_backend_hdl::emit_symbiyosys_sby(&bad_mod, "../top.sv\n!evil; rm -rf /", 10);
    assert!(!sanitized.contains("!rm"));
    assert!(!sanitized.contains("!evil"));
    assert!(!sanitized.contains(';'));
    assert!(!sanitized.contains(".."));
    assert_eq!(
        sanitized.lines().filter(|l| *l == "[files]").count(),
        1,
        "sanitized .sby must contain exactly one [files] section:\n{sanitized}"
    );
}

fn eval_signed_next_count(count: i64, enable: bool, limit: i64) -> i64 {
    if limit <= 0 || count < 0 {
        0
    } else if !enable && count > limit {
        limit
    } else if !enable {
        count
    } else if count >= limit {
        limit
    } else {
        count.wrapping_add(1)
    }
}

#[test]
fn x01_signed_int_ports_and_negative_counter_semantics() {
    let controller_src = include_str!("../../../examples/fpga_hdl/controller.prpl");
    let module = prpl_backend_hdl::lower_prpl_source("controller", controller_src)
        .expect("controller.prpl must lower");
    let bundle = compile_hdl_module(&module, None, 20).expect("controller must compile");

    for needle in [
        "input logic signed [63:0] count,",
        "input logic enable,",
        "input logic signed [63:0] limit,",
        "output logic signed [63:0] next_count_out,",
        "output logic [3:0] controller_step_next,",
        "input logic signed [63:0] seed,",
        "output logic signed [63:0] lane_mix_out",
    ] {
        assert!(
            bundle.sv_source.contains(needle),
            "expected `{needle}` in emitted controller.sv:\n{}",
            bundle.sv_source
        );
    }

    for name in ["count", "limit", "next_count_out", "seed", "lane_mix_out"] {
        let p = module
            .ports
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("missing port {name}"));
        assert!(p.signed, "port `{name}` must be marked signed in HdlModule");
    }

    // Negative-input guard parity with PRPL VM & C11: both (-1, true, 5) and (3, true, -1) -> 0.
    let next_comb = module
        .comb_blocks
        .iter()
        .find(|c| c.name == "next_count")
        .expect("next_count always_comb");
    assert_eq!(
        next_comb.branches[0].cond.as_deref(),
        Some("((limit <= 0) || (count < 0))")
    );
    assert_eq!(
        next_comb.branches[0]
            .assigns
            .get("next_count_out")
            .map(|(rhs, _)| rhs.as_str()),
        Some("0")
    );
    assert_eq!(eval_signed_next_count(-1, true, 5), 0);
    assert_eq!(eval_signed_next_count(3, true, -1), 0);
    assert_eq!(eval_signed_next_count(3, true, 5), 4);
    assert_eq!(eval_signed_next_count(5, true, 5), 5);
    assert_eq!(eval_signed_next_count(3, false, 5), 3);
    assert_eq!(eval_signed_next_count(7, false, 5), 5);
}

#[test]
fn x01_signed_arithmetic_shift_and_wide_literals() {
    let shift_src = r"
fn sar_i32(x: i32, sh: i32): i32 {
    return x >> sh
}
fn big_signed(x: int): int {
    return x + 5000000000
}
";
    let shift_bundle = prpl_backend_hdl::emit_from_prpl_source("shift_top", shift_src, None, 8)
        .expect("signed shift/literal module must compile");
    assert!(
        shift_bundle
            .sv_source
            .contains("input logic signed [31:0] x,"),
        "expected signed 32-bit port:\n{}",
        shift_bundle.sv_source
    );
    assert!(
        shift_bundle.sv_source.contains("(x >>> sh)"),
        "signed right shift must emit arithmetic `>>>`:\n{}",
        shift_bundle.sv_source
    );
    assert!(
        shift_bundle.sv_source.contains("64'sd5000000000"),
        "64-bit literal > i32::MAX must emit explicit 64'sd literal:\n{}",
        shift_bundle.sv_source
    );
}

#[test]
fn x02_formal_assertions_bound_to_emitted_nets_and_negative_controls() {
    // 1. Unbound PRPL identifier in prove block fails closed with HDL007.
    let unbound_src = r"
fn id(x: int): int { return x }
prove `bad_unbound` {
    let ghost: int = any()
    assert(ghost >= 0)
}
";
    let err_unbound = prpl_backend_hdl::emit_from_prpl_source("bad_unbound", unbound_src, None, 8)
        .expect_err("unbound prove identifier must fail closed");
    assert!(
        err_unbound
            .iter()
            .any(|d| d.code == "HDL007" && d.message.contains("ghost")),
        "expected HDL007 naming unbound `ghost`, got: {err_unbound:?}"
    );

    // 2. Unlowered PRPL helper function call in prove block fails closed with HDL007.
    let bad_call_src = r"
fn id(x: int): int { return x }
prove `bad_call` {
    let x: int = any()
    assert(missing_helper(x) == x)
}
";
    let err_call = prpl_backend_hdl::emit_from_prpl_source("bad_call", bad_call_src, None, 8)
        .expect_err("unlowered helper call in prove must fail closed");
    assert!(
        err_call
            .iter()
            .any(|d| d.code == "HDL007" && d.message.contains("missing_helper")),
        "expected HDL007 naming `missing_helper`, got: {err_call:?}"
    );

    // 3. Negative control: a deliberately false assertion lowers to a real non-vacuous
    //    Yosys-compatible immediate assertion bound to emitted RTL ports (never tautological).
    let false_prove_src = r"
fn next_count(count: int, enable: bool, limit: int): int {
    if limit <= 0 || count < 0 {
        return 0
    }
    if count >= limit {
        return limit
    }
    return count + 1
}
prove `deliberately_false_negative_control` {
    let c: int = any()
    let lim: int = any()
    if c >= 0 && lim >= 1 && c <= lim {
        let nxt = next_count(c, true, lim)
        assert(nxt == -1, `impossible negative output`)
    }
}
";
    let neg_bundle = prpl_backend_hdl::emit_from_prpl_source("neg_ctrl", false_prove_src, None, 8)
        .expect("false assertion still lowers to verifiable SV for solver falsification");
    assert!(neg_bundle.sv_source.contains("input logic clk"));
    assert!(neg_bundle.sv_source.contains("always @(posedge clk) begin"));
    assert!(
        neg_bundle
            .sv_source
            .contains("begin : p_deliberately_false_negative_control")
    );
    assert!(
        neg_bundle
            .sv_source
            .contains("assert((next_count_out == -(1)));"),
        "expected non-vacuous failing assertion bound to `next_count_out`:\n{}",
        neg_bundle.sv_source
    );
    // Witness (count=0, enable=true, limit=5) satisfies the guard and falsifies `next_count_out == -1`.
    assert_ne!(eval_signed_next_count(0, true, 5), -1);
}
