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
        clock_domain,
    }
}

fn sig(name: &str, width: u16, clock_domain: Option<ClockDomain>, is_reg: bool) -> HdlSignal {
    HdlSignal {
        name: name.into(),
        width,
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
            expr: "count <= 8'hFF".into(),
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
    assert!(b1.sv_source.contains("p_count_bounded: assert property"));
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
    assert!(bundle.sv_source.contains("p_non_negative: assert property"));
    assert!(
        bundle
            .sv_source
            .contains("p_fsm_step_reset_state: assert property")
    );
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
