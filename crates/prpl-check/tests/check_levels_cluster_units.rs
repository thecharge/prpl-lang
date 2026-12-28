//! Unit and integration tests for Tasks 4.1 & 4.4a:
//! `cluster.toml` validation (`E045`), progressive Level 1/2/3 gating (`E030`),
//! physical unit algebra (`E012`), and static array shapes & broadcasting.

use prpl_check::{
    ArrayShape, ClusterConfig, ShapeDim, UnitDim, check_level_gates, parse_budget_bytes,
    parse_cluster_toml, validate_cluster_config,
};
use prpl_syntax::parse;

#[test]
fn cluster_toml_validates_valid_settings_and_budgets() {
    let valid = r#"
[memory]
backend = "slab"
spill = "none"
budget = "512MB"
pointer_bits = 64

[memory.packages]
vault = "tree"

[scheduler]
mode = "pinned"
cores = 4

[otel]
mode = "stream"
endpoint = "http://127.0.0.1:4317"

[stages.ingest]
nodes = ["node1:9000", "node2:9000"]
transport = "quic"
"#;
    let cfg = parse_cluster_toml(valid, "cluster.toml").expect("valid cluster.toml");
    assert!(validate_cluster_config(&cfg, "cluster.toml").is_empty());
    assert_eq!(parse_budget_bytes("64B"), Some(64));
    assert_eq!(parse_budget_bytes("2KB"), Some(2048));
    assert_eq!(parse_budget_bytes("512MB"), Some(512 * 1024 * 1024));
    assert_eq!(parse_budget_bytes("1GB"), Some(1024 * 1024 * 1024));
    assert_eq!(parse_budget_bytes("0MB"), None);
    assert_eq!(parse_budget_bytes("512TB"), None);
}

#[test]
fn cluster_toml_validates_defaults_and_rejects_invalid_settings() {
    // Defaults pass cleanly.
    let def = ClusterConfig::default();
    assert_eq!(def.memory.backend, "auto");
    assert_eq!(def.memory.spill, "disk");
    assert_eq!(def.memory.pointer_bits, 32);
    assert_eq!(def.scheduler.mode, "work_stealing");
    assert_eq!(def.otel.mode, "off");
    assert!(validate_cluster_config(&def, "cluster.toml").is_empty());

    // Invalid TOML syntax -> E045.
    assert_eq!(
        parse_cluster_toml("= bad", "cluster.toml")
            .unwrap_err()
            .code,
        "E045"
    );

    // Invalid settings across every section -> E045.
    let invalid = r#"
[memory]
backend = "gc"
spill = "swap"
budget = "0MB"
pointer_bits = 16

[memory.packages]
foo = "magic"

[scheduler]
mode = "random"
cores = 0

[otel]
mode = "udp"

[stages.empty]
nodes = []
transport = "pigeon"
"#;
    let bad_cfg = parse_cluster_toml(invalid, "cluster.toml").unwrap();
    let diags = validate_cluster_config(&bad_cfg, "cluster.toml");
    assert_eq!(diags.iter().filter(|d| d.code == "E045").count(), 10);
}

#[test]
fn level_gates_enforce_progressive_levels_1_2_and_3() {
    let l1_clean = parse("let x = 1\nprint(`{x}`)\n", "l1.prpl").program;
    assert!(check_level_gates(&l1_clean, 1, "l1.prpl").is_empty());

    let l2_prog = parse(
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/prpl/crates/prpl-check/check_levels_cluster_units_level_gates_enforce_progressive_levels_1_2_and_3.prpl")),
        "l2.prpl",
    )
    .program;
    let l1_errs = check_level_gates(&l2_prog, 1, "l2.prpl");
    assert!(l1_errs.iter().filter(|d| d.code == "E030").count() >= 7);
    assert!(check_level_gates(&l2_prog, 2, "l2.prpl").is_empty());

    let l3_prog = parse(
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/prpl/crates/prpl-check/check_levels_cluster_units_level_gates_enforce_progressive_levels_1_2_and_3_2.prpl")),
        "l3.prpl",
    )
    .program;
    let l2_errs = check_level_gates(&l3_prog, 2, "l3.prpl");
    assert_eq!(l2_errs.iter().filter(|d| d.code == "E030").count(), 4);
    assert!(check_level_gates(&l3_prog, 3, "l3.prpl").is_empty());
}

#[test]
fn physical_unit_algebra_canonicalizes_and_cancels() {
    let m = UnitDim::parse("m").unwrap();
    let s = UnitDim::parse("s").unwrap();
    let mps = m.div(&s);
    assert_eq!(mps.format_canonical(), "m/s");
    let mps2 = mps.div(&s);
    assert_eq!(mps2.format_canonical(), "m/s^2");
    assert_eq!(UnitDim::parse("m/s^2").unwrap(), mps2);

    // Cancellation produces dimensionless 1.
    let one = m.div(&m);
    assert!(one.is_dimensionless());
    assert_eq!(one.format_canonical(), "1");
    assert_eq!(UnitDim::parse("1").unwrap(), one);
    assert_eq!(m.mul(&s).format_canonical(), "m*s");
    assert_eq!(m.pow(2).format_canonical(), "m^2");
    assert!(m.pow(0).is_dimensionless());
    assert!(UnitDim::parse("m^bad").is_err());
    assert!(UnitDim::parse("123").is_err());
}

#[test]
fn static_array_broadcasting_and_matmul_shapes() {
    // Array shapes & NumPy right-aligned broadcasting.
    let a = ArrayShape {
        dims: vec![ShapeDim::Fixed(3), ShapeDim::Fixed(1)],
    };
    let b = ArrayShape {
        dims: vec![ShapeDim::Fixed(4)],
    };
    let bc = a.broadcast(&b).unwrap();
    assert_eq!(bc.dims, vec![ShapeDim::Fixed(3), ShapeDim::Fixed(4)]);
    let bad = ArrayShape {
        dims: vec![ShapeDim::Fixed(2), ShapeDim::Fixed(5)],
    };
    assert!(a.broadcast(&bad).is_err());

    // 2D matmul shape check [M, K] x [K, N] -> [M, N].
    let m1 = ArrayShape {
        dims: vec![ShapeDim::Named("M".to_owned()), ShapeDim::Fixed(8)],
    };
    let m2 = ArrayShape {
        dims: vec![ShapeDim::Fixed(8), ShapeDim::Fixed(4)],
    };
    let prod = m1.matmul(&m2).unwrap();
    assert_eq!(
        prod.dims,
        vec![ShapeDim::Named("M".to_owned()), ShapeDim::Fixed(4)]
    );
    assert!(m1.matmul(&b).is_err());
    assert!(m2.matmul(&m1).is_err());
}
