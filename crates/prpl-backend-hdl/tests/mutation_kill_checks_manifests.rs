//! Mutation-killing integration tests for `lib.rs`, `manifests.rs`, and `checks.rs`.

use prpl_backend_hdl::{
    CdcSyncKind, ClockDomain, HdlAlwaysComb, HdlAlwaysFf, HdlCdcSynchronizer, HdlCombBranch,
    HdlModule, HdlPort, HdlSignal, HwBoardManifest, HwIpManifest, HwPdkManifest, PortDir,
    check_clock_domain_crossings, check_comb_loops_tarjan, check_latch_free, compile_hdl_module,
    load_hw_board_toml, load_hw_ip_toml, load_hw_pdk_toml, load_ts2v_board_json,
};
use std::collections::{BTreeMap, BTreeSet};

fn empty_module(name: &str) -> HdlModule {
    HdlModule {
        name: name.into(),
        clocks: BTreeSet::new(),
        ports: vec![],
        signals: vec![],
        synchronizers: vec![],
        comb_blocks: vec![],
        ff_blocks: vec![],
        sva_properties: vec![],
    }
}

fn port(name: &str, dir: PortDir, width: u16, clk: Option<ClockDomain>) -> HdlPort {
    HdlPort {
        name: name.into(),
        dir,
        width,
        signed: false,
        clock_domain: clk,
    }
}

fn sig(name: &str, width: u16, clk: Option<ClockDomain>, is_reg: bool) -> HdlSignal {
    HdlSignal {
        name: name.into(),
        width,
        signed: false,
        clock_domain: clk,
        is_reg,
    }
}

#[test]
fn sha256_hex_is_nonempty_64_char_lowercase_hex() {
    let mut m = empty_module("hash_mod");
    m.ports.push(port("a", PortDir::Input, 8, None));
    m.ports.push(port("y", PortDir::Output, 8, None));
    let bundle = compile_hdl_module(&m, None, 4).expect("valid module");
    assert_eq!(bundle.sv_sha256.len(), 64);
    assert!(
        bundle
            .sv_sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );

    let mut m2 = m;
    m2.name = "hash_mod_other".into();
    let bundle2 = compile_hdl_module(&m2, None, 4).expect("valid module 2");
    assert_ne!(bundle.sv_sha256, bundle2.sv_sha256);
}

#[test]
fn manifest_board_toml_validation_and_parse_errors() {
    assert!(load_hw_board_toml("not = valid = toml").is_err());

    let valid = HwBoardManifest {
        name: "ice40".into(),
        family: "ice40".into(),
        device: "hx8k".into(),
        package: "ct256".into(),
        clock_hz: 12_000_000,
        pins: BTreeMap::new(),
    };
    let parsed = load_hw_board_toml(&toml::to_string(&valid).expect("serialize")).expect("valid");
    assert_eq!(parsed, valid);

    let mut no_name = valid.clone();
    no_name.name.clear();
    let err = load_hw_board_toml(&toml::to_string(&no_name).expect("serialize")).unwrap_err();
    assert!(err.contains("name and device"));

    let mut no_dev = valid.clone();
    no_dev.device.clear();
    let err = load_hw_board_toml(&toml::to_string(&no_dev).expect("serialize")).unwrap_err();
    assert!(err.contains("name and device"));

    let mut zero_clk = valid;
    zero_clk.clock_hz = 0;
    let err = load_hw_board_toml(&toml::to_string(&zero_clk).expect("serialize")).unwrap_err();
    assert!(err.contains("ice40") && err.contains("clock_hz > 0"));
}

#[test]
fn manifest_ts2v_board_json_validation_defaults_and_parse_errors() {
    assert!(load_ts2v_board_json("{{").is_err());

    let minimal = serde_json::json!({
        "name": "tinyfpga",
        "device": "lp8k",
        "clockHz": 16_000_000u64
    });
    let board = load_ts2v_board_json(&minimal.to_string()).expect("valid json");
    assert_eq!(board.family, "generic");
    assert_eq!(board.clock_hz, 16_000_000);

    let bad_name = serde_json::json!({
        "name": "",
        "device": "lp8k",
        "clockHz": 16_000_000u64
    });
    assert!(load_ts2v_board_json(&bad_name.to_string()).is_err());

    let bad_dev = serde_json::json!({
        "name": "tinyfpga",
        "device": "",
        "clockHz": 16_000_000u64
    });
    assert!(load_ts2v_board_json(&bad_dev.to_string()).is_err());

    let zero_clk = serde_json::json!({
        "name": "tinyfpga",
        "device": "lp8k",
        "clockHz": 0u64
    });
    let err = load_ts2v_board_json(&zero_clk.to_string()).unwrap_err();
    assert!(err.contains("tinyfpga"));
}

#[test]
fn manifest_ip_and_pdk_toml_validation_and_parse_errors() {
    assert!(load_hw_ip_toml("bad = = toml").is_err());
    assert!(load_hw_pdk_toml("bad = = toml").is_err());

    let ip = HwIpManifest {
        name: "spi".into(),
        version: "1.0.0".into(),
        top_module: "spi_top".into(),
        clock_domains: vec![],
        sources: vec![],
    };
    assert!(load_hw_ip_toml(&toml::to_string(&ip).expect("ser")).is_ok());

    let mut ip_no_name = ip.clone();
    ip_no_name.name.clear();
    assert!(load_hw_ip_toml(&toml::to_string(&ip_no_name).expect("ser")).is_err());

    let mut ip_no_top = ip;
    ip_no_top.top_module.clear();
    assert!(load_hw_ip_toml(&toml::to_string(&ip_no_top).expect("ser")).is_err());

    let pdk = HwPdkManifest {
        name: "sky130".into(),
        std_cell_lib: "sky130_fd_sc_hd".into(),
        vdd_mv: 1800,
        corners: BTreeMap::new(),
    };
    assert!(load_hw_pdk_toml(&toml::to_string(&pdk).expect("ser")).is_ok());

    let mut pdk_no_name = pdk.clone();
    pdk_no_name.name.clear();
    assert!(load_hw_pdk_toml(&toml::to_string(&pdk_no_name).expect("ser")).is_err());

    let mut pdk_no_lib = pdk.clone();
    pdk_no_lib.std_cell_lib.clear();
    assert!(load_hw_pdk_toml(&toml::to_string(&pdk_no_lib).expect("ser")).is_err());

    let mut pdk_zero_vdd = pdk;
    pdk_zero_vdd.vdd_mv = 0;
    assert!(load_hw_pdk_toml(&toml::to_string(&pdk_zero_vdd).expect("ser")).is_err());
}

#[test]
fn latch_free_accepts_complete_if_else_without_defaults_and_rejects_partial() {
    let mut m = empty_module("mux");
    m.comb_blocks.push(HdlAlwaysComb {
        name: "complete_mux".into(),
        default_assigns: BTreeMap::new(),
        branches: vec![
            HdlCombBranch {
                cond: Some("sel".into()),
                assigns: BTreeMap::from([("y".into(), ("a".into(), vec!["a".into()]))]),
            },
            HdlCombBranch {
                cond: None,
                assigns: BTreeMap::from([("y".into(), ("b".into(), vec!["b".into()]))]),
            },
        ],
    });
    assert!(check_latch_free(&m).is_empty());

    // Add a second signal assigned only in the `if` branch -> latch on `z`.
    m.comb_blocks[0].branches[0]
        .assigns
        .insert("z".into(), ("a".into(), vec!["a".into()]));
    let diags = check_latch_free(&m);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "HDL001");
    assert!(diags[0].message.contains("`z`"));
}

#[test]
fn tarjan_detects_branch_cycle_sorts_scc_and_accepts_diamond_dag() {
    // 1. Cycle hidden in branch assigns (reverse alphabetical order z -> y -> x -> z).
    let mut cyc = empty_module("branch_cyc");
    cyc.comb_blocks.push(HdlAlwaysComb {
        name: "br_loop".into(),
        default_assigns: BTreeMap::new(),
        branches: vec![HdlCombBranch {
            cond: None,
            assigns: BTreeMap::from([
                ("z".into(), ("y".into(), vec!["y".into()])),
                ("y".into(), ("x".into(), vec!["x".into()])),
                ("x".into(), ("z".into(), vec!["z".into()])),
            ]),
        }],
    });
    let diags = check_comb_loops_tarjan(&cyc);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "HDL002");
    assert_eq!(
        diags[0].message,
        "combinational loop detected via Tarjan SCC: x -> y -> z"
    );

    // 2. Diamond DAG with cross-edge: a -> b, a -> c, c -> b (must NOT report a cycle).
    let mut dag = empty_module("diamond_dag");
    dag.comb_blocks.push(HdlAlwaysComb {
        name: "dag".into(),
        default_assigns: BTreeMap::from([
            ("a".into(), ("b + c".into(), vec!["b".into(), "c".into()])),
            ("b".into(), ("in0".into(), vec!["in0".into()])),
            ("c".into(), ("b + 1".into(), vec!["b".into()])),
        ]),
        branches: vec![],
    });
    assert!(check_comb_loops_tarjan(&dag).is_empty());
}

#[test]
fn cdc_checks_port_domains_sync_dst_domain_identical_domains_and_lhs_domain() {
    let clk_a = ClockDomain::new("clk_a");
    let clk_b = ClockDomain::new("clk_b");

    // 1. Reading a port in clk_a from an always_ff in clk_b -> HDL003.
    let mut m_port = empty_module("cdc_port");
    m_port
        .ports
        .push(port("in_a", PortDir::Input, 1, Some(clk_a.clone())));
    m_port
        .ports
        .push(port("out_b", PortDir::Output, 1, Some(clk_b.clone())));
    m_port.ff_blocks.push(HdlAlwaysFf {
        name: "ff_b".into(),
        clock: clk_b.clone(),
        reset: None,
        assigns: BTreeMap::from([("out_b".into(), ("in_a".into(), vec!["in_a".into()]))]),
    });
    let diags = check_clock_domain_crossings(&m_port);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "HDL003");
    assert!(diags[0].message.contains("`in_a`"));

    // 2. Synchronizer with identical src and dst domain -> HDL003.
    let mut m_same = empty_module("cdc_same");
    m_same.synchronizers.push(HdlCdcSynchronizer {
        name: "bad_sync".into(),
        src_signal: "s0".into(),
        src_domain: clk_a.clone(),
        dst_signal: "s1".into(),
        dst_domain: clk_a.clone(),
        kind: CdcSyncKind::Sync2Ff,
    });
    let diags = check_clock_domain_crossings(&m_same);
    assert_eq!(diags.len(), 1);
    assert!(diags[0].message.contains("identical src and dst domain"));

    // 3. Synchronizer dst_signal (clock_domain: None in signals) read in wrong domain clk_a.
    let mut m_dst = empty_module("cdc_dst");
    m_dst.signals.push(sig("sync_out", 1, None, true));
    m_dst.synchronizers.push(HdlCdcSynchronizer {
        name: "sync_ab".into(),
        src_signal: "raw_a".into(),
        src_domain: clk_a.clone(),
        dst_signal: "sync_out".into(),
        dst_domain: clk_b.clone(),
        kind: CdcSyncKind::Sync2Ff,
    });
    m_dst.ff_blocks.push(HdlAlwaysFf {
        name: "ff_a".into(),
        clock: clk_a.clone(),
        reset: None,
        assigns: BTreeMap::from([("reg_a".into(), ("sync_out".into(), vec!["sync_out".into()]))]),
    });
    let diags = check_clock_domain_crossings(&m_dst);
    assert_eq!(diags.len(), 1);
    assert!(diags[0].message.contains("`sync_out`"));

    // 4. Driving an lhs register belonging to clk_a inside always_ff on clk_b -> HDL003.
    let mut m_lhs = empty_module("cdc_lhs");
    m_lhs
        .signals
        .push(sig("reg_a", 8, Some(clk_a.clone()), true));
    m_lhs.ff_blocks.push(HdlAlwaysFf {
        name: "ff_b".into(),
        clock: clk_b,
        reset: None,
        assigns: BTreeMap::from([("reg_a".into(), ("8'd1".into(), vec![]))]),
    });
    let diags = check_clock_domain_crossings(&m_lhs);
    assert_eq!(diags.len(), 1);
    assert!(diags[0].message.contains("belongs to Clock<clk_a>"));
}
