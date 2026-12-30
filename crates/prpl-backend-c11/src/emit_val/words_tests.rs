use super::*;
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;

fn emit(src: &str) -> String {
    let parsed = parse(src, "words.prpl");
    assert!(parsed.diags.is_empty(), "{src}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "words.prpl");
    assert!(checked.diags.is_empty(), "{src}: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    crate::emit_c11(&pir, None).expect("emit_c11")
}

#[test]
fn word_mask_checks_emit_zero_alloc_helpers_for_all_orientations() {
    let cases = [
        (
            "let a: u256 = 7\nlet b: u256 = 3\nprint((a & b) != 0, 0 == (a & b))\n",
            "pv_word_and_nonzero(",
        ),
        (
            "let a: u256 = 8\nlet s: u256 = 3\nlet o: u256 = 1\nprint(((a >> s) & o) != 0)\n",
            "pv_word_test_bit(",
        ),
        (
            "let a: u256 = 8\nlet s: u256 = 3\nlet o: u256 = 1\nprint((a & (o << s)) != 0)\n",
            "pv_word_and_shl_nonzero(",
        ),
        (
            "let a: u256 = 8\nlet s: u256 = 3\nlet o: u256 = 1\nprint(((o << s) & a) == 0)\n",
            "!pv_word_and_shl_nonzero(",
        ),
    ];
    for (src, expected) in cases {
        let c = emit(src);
        assert!(c.contains(expected), "missing {expected} for {src}");
    }
    assert!(is_zero_const(&PirExpr::Int(0)));
    assert!(!is_zero_const(&PirExpr::Int(1)));
    assert!(is_one_const(&PirExpr::Int(1)));
    assert!(!is_one_const(&PirExpr::Int(0)));
    assert_eq!(
        ValEmitter::sized_cast("v", "u64", false).as_deref(),
        Some("pv_as_word(v, 64, false, false)")
    );
    assert!(ValEmitter::sized_cast("v", "not_a_word", false).is_none());
}

#[test]
fn word_runtime_helpers_avoid_forced_always_inline_bloat() {
    let c = emit("let a: u512 = 1\nlet b: u512 = 2\nprint((a << 64) + b)\n");
    for forbidden in [
        "PRPL_INLINE prpl_val_t pv_word_value(",
        "PRPL_INLINE prpl_val_t pv_word_bits(",
        "PRPL_INLINE bool pv_word_and_nonzero(",
        "PRPL_INLINE bool pv_word_test_bit(",
        "PRPL_INLINE bool pv_word_and_shl_nonzero(",
    ] {
        assert!(
            !c.contains(forbidden),
            "forced always_inline on wide-int helper causes C11 compile blowup: {forbidden}"
        );
    }
    assert!(c.contains("static prpl_val_t pv_word_value("));
    assert!(c.contains("static prpl_val_t pv_word_bits("));
}
