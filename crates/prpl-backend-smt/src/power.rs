//! Exact integer powers for SMT-LIB bit-vectors and checked signed overflow.

use crate::smtlib::bv64_lit;

/// Render the low 64 result bits using exponentiation by squaring.
pub(crate) fn power_term(base: &str, exp: &str, known: Option<i64>, signed: bool) -> String {
    // At exponent 64, only bases -1, 0 and 1 still fit a signed result.
    let width = if signed { 6 } else { 64 };
    let bits = known.map_or(width, |n| {
        (u64::BITS - n.cast_unsigned().leading_zeros()).min(width)
    });
    let mut body = String::from("@acc");
    for bit in (0..bits).rev() {
        let product = "(bvmul @acc @base)";
        let acc = match known {
            Some(n) if n.cast_unsigned() & (1_u64 << bit) == 0 => "@acc".to_owned(),
            Some(_) => product.to_owned(),
            None => format!("(ite (= ((_ extract {bit} {bit}) @exp) #b1) {product} @acc)"),
        };
        body = format!("(let ((@acc {acc}) (@base (bvmul @base @base))) {body})");
    }
    if signed && known.is_none_or(|n| n >= 64) {
        let one = bv64_lit(1);
        let zero = bv64_lit(0);
        let large = format!(
            "(ite (= @base {zero}) {zero} (ite (= ((_ extract 0 0) @exp) #b1) @base {one}))"
        );
        body = format!("(ite (bvuge @exp {}) {large} {body})", bv64_lit(64));
    }
    format!(
        "(let ((@base {base}) (@exp {exp}) (@acc {})) {body})",
        bv64_lit(1)
    )
}

/// Find the greatest magnitude whose power fits on the chosen side of zero.
fn magnitude_limit(exp: u32, negative: bool) -> i64 {
    // Each successful prefix is the greatest one that still fits. Powers are
    // monotone in magnitude on each side of zero. Never probe the sign bit.
    let mut limit = 0_i64;
    for bit in (0..i64::BITS - 1).rev() {
        let candidate = limit + (1_i64 << bit);
        let base = if negative { -candidate } else { candidate };
        if base.checked_pow(exp).is_some() {
            limit = candidate;
        }
    }
    limit
}

fn valid_base(base: &str, exp: u32) -> String {
    let low = bv64_lit(-magnitude_limit(exp, true));
    let high = bv64_lit(magnitude_limit(exp, false));
    format!("(and (bvsge {base} {low}) (bvsle {base} {high}))")
}

/// Negative exponents fault. For each positive exponent, the valid bases form one interval.
pub(crate) fn signed_power_valid(base: &str, exp: &str, known: Option<i64>) -> String {
    match known {
        Some(n) if n < 0 => "false".to_owned(),
        Some(0 | 1) => "true".to_owned(),
        Some(n) => valid_base(
            base,
            u32::try_from(n.min(64)).expect("nonnegative bounded exponent"),
        ),
        None => {
            let mut cases = vec![format!("(bvule {exp} {})", bv64_lit(1))];
            for n in 2..64 {
                cases.push(format!(
                    "(and (= {exp} {}) {})",
                    bv64_lit(i64::from(n)),
                    valid_base(base, n)
                ));
            }
            cases.push(format!(
                "(and (bvsge {exp} {}) {})",
                bv64_lit(64),
                valid_base(base, 64)
            ));
            format!("(or {})", cases.join(" "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{magnitude_limit, power_term};

    #[test]
    fn both_bounds_are_tight_for_every_checked_exponent() {
        for exp in 2..=64 {
            for sign in [-1, 1] {
                let bound = magnitude_limit(exp, sign < 0) * sign;
                assert!(bound.checked_pow(exp).is_some(), "{bound} ^ {exp}");
                assert!((bound + sign).checked_pow(exp).is_none(), "{bound} ^ {exp}");
            }
        }
    }

    #[test]
    fn known_powers_emit_only_significant_bits() {
        for (exp, width, products) in [(0, 0, 0), (1, 1, 1), (4, 3, 1), (17, 5, 2), (63, 6, 6)] {
            let term = power_term("x", "n", Some(exp), true);
            assert_eq!(term.matches("(bvmul @base @base)").count(), width);
            assert_eq!(term.matches("(bvmul @acc @base)").count(), products);
            assert!(!term.contains("bvuge"));
        }
        assert!(power_term("x", "n", Some(64), true).contains("bvuge"));
        assert!(!power_term("x", "n", Some(64), false).contains("bvuge"));
    }
}
