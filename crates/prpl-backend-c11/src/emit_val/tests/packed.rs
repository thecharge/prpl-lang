//! Check fallback after aliasing and altered loop dependencies.
use super::{emit_sync_val_module, lower};

#[test]
fn guarded_packed_reduction_preserves_checked_fallback() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/packed_guarded_packed_reduction_preserves_checked_fallb.prpl"
    ));
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    let (_, fallback) = code
        .split_once("if (!pv_try_packed_sum(&prpl_v_total, prpl_v_a, prpl_v_b,")
        .expect("guard the packed reduction");
    // Load the left operand first. A fault there must precede any fault in b.
    let (prefix, update) = fallback
        .split_once(" = pv_index(prpl_v_a, prpl_v_i, 4);")
        .expect("checked left index");
    let slot = prefix.split_whitespace().next_back().unwrap();
    assert!(update.trim_start().starts_with(&format!(
        "prpl_v_total = pv_add(prpl_v_total, pv_mul({slot}, pv_index(prpl_v_b, prpl_v_i, 4), 4), 4);"
    )));
    // Even a later PIR rewrite must not fuse a load through the accumulator.
    for operand in ["a", "b"] {
        let mut aliased = lower(source);
        let prpl_pir::PirStmt::ForRange { body, .. } = &mut aliased.functions[0].body[1] else {
            panic!("expected range")
        };
        let prpl_pir::PirStmt::Assign { name, .. } = &mut body[0] else {
            panic!("expected accumulator")
        };
        *name = operand.to_owned();
        let code = emit_sync_val_module(&aliased, None).unwrap();
        assert!(!code.contains("if (!pv_try_packed_sum("));
    }
    for variant in [
        source.replace("0..", "1.."),
        source.replace("b[i]", "b[0]"),
        source.replace(
            "total += a[i] * b[i]",
            "total += a[i] * b[i]\n        total += a[i] * b[i]",
        ),
    ] {
        let code = emit_sync_val_module(&lower(&variant), None).unwrap();
        assert!(!code.contains("if (!pv_try_packed_sum("));
    }
}
