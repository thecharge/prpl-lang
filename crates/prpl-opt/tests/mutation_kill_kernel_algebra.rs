//! Mutation-killing unit tests for `prpl_opt::kernel_algebra`.

use prpl_opt::kernel_algebra::{
    AlgebraError, AlgebraLaw, MAX_EXACT_I8_DOT_DIM, NumericDomain, PruneContract,
    certify_algebra_rewrite, certify_topk_prune, exact_dot_i8, exact_vnni_dot_i8,
};

#[test]
fn exact_vnni_bounds_and_dim_overflow_and_exact_accum_values() {
    let cert = certify_algebra_rewrite(
        NumericDomain::ExactVnniU8I8 { dim: 10 },
        AlgebraLaw::VnniBiasTransform,
    )
    .expect("vnni 10");
    assert_eq!(cert.accum_max, 10_i128 * 255 * 127);
    assert_eq!(cert.accum_min, -10_i128 * 255 * 128);

    assert_eq!(
        certify_algebra_rewrite(
            NumericDomain::ExactVnniU8I8 {
                dim: MAX_EXACT_I8_DOT_DIM + 1,
            },
            AlgebraLaw::VnniBiasTransform,
        ),
        Err(AlgebraError::DimensionExceedsExactBound {
            dim: MAX_EXACT_I8_DOT_DIM + 1,
            max_dim: MAX_EXACT_I8_DOT_DIM,
        })
    );
}

#[test]
fn exact_int_assoc_range_boundaries_and_law_rejection() {
    // VnniBiasTransform rejected on ExactIntAssocRange
    assert_eq!(
        certify_algebra_rewrite(
            NumericDomain::ExactIntAssocRange {
                min_val: 0,
                max_val: 10,
                len: 4,
            },
            AlgebraLaw::VnniBiasTransform,
        ),
        Err(AlgebraError::IncompatibleDomainLaw)
    );

    // min_val == max_val is valid (kills `>` -> `>=`), min_val > max_val is invalid
    assert!(
        certify_algebra_rewrite(
            NumericDomain::ExactIntAssocRange {
                min_val: 5,
                max_val: 5,
                len: 4,
            },
            AlgebraLaw::Reassociate,
        )
        .is_ok()
    );
    assert_eq!(
        certify_algebra_rewrite(
            NumericDomain::ExactIntAssocRange {
                min_val: 6,
                max_val: 5,
                len: 4,
            },
            AlgebraLaw::Reassociate,
        ),
        Err(AlgebraError::AssociativeRangeOverflow)
    );

    // Exact i64::MIN and i64::MAX boundaries are allowed (kills `<` -> `<=` and `>` -> `>=`)
    let at_bounds = certify_algebra_rewrite(
        NumericDomain::ExactIntAssocRange {
            min_val: i64::MIN,
            max_val: i64::MAX,
            len: 1,
        },
        AlgebraLaw::TreeReduce,
    )
    .expect("len=1 fits in i64");
    assert_eq!(at_bounds.accum_min, i128::from(i64::MIN));
    assert_eq!(at_bounds.accum_max, i128::from(i64::MAX));

    // Negative overflow: i64::MIN * 2 < i64::MIN
    assert_eq!(
        certify_algebra_rewrite(
            NumericDomain::ExactIntAssocRange {
                min_val: i64::MIN / 2 - 1,
                max_val: 0,
                len: 2,
            },
            AlgebraLaw::Reassociate,
        ),
        Err(AlgebraError::AssociativeRangeOverflow)
    );
}

#[test]
fn exact_dot_and_vnni_dot_length_mismatch_and_dim_boundaries() {
    assert_eq!(
        exact_dot_i8(&[1, 2], &[1]),
        Err(AlgebraError::LengthMismatch { lhs: 2, rhs: 1 })
    );
    assert_eq!(
        exact_vnni_dot_i8(&[1, 2], &[1]),
        Err(AlgebraError::LengthMismatch { lhs: 2, rhs: 1 })
    );

    // Exact MAX_EXACT_I8_DOT_DIM succeeds (kills `>` -> `>=`)
    let max_a = vec![1i8; MAX_EXACT_I8_DOT_DIM];
    let max_b = vec![2i8; MAX_EXACT_I8_DOT_DIM];
    let expected = 2 * i32::try_from(MAX_EXACT_I8_DOT_DIM).expect("dim fits i32");
    assert_eq!(exact_dot_i8(&max_a, &max_b), Ok(expected));
    assert_eq!(exact_vnni_dot_i8(&max_a, &max_b), Ok(expected));

    // MAX_EXACT_I8_DOT_DIM + 1 fails closed
    let over_a = vec![1i8; MAX_EXACT_I8_DOT_DIM + 1];
    let over_b = vec![1i8; MAX_EXACT_I8_DOT_DIM + 1];
    assert_eq!(
        exact_dot_i8(&over_a, &over_b),
        Err(AlgebraError::DimensionExceedsExactBound {
            dim: MAX_EXACT_I8_DOT_DIM + 1,
            max_dim: MAX_EXACT_I8_DOT_DIM,
        })
    );
    assert_eq!(
        exact_vnni_dot_i8(&over_a, &over_b),
        Err(AlgebraError::DimensionExceedsExactBound {
            dim: MAX_EXACT_I8_DOT_DIM + 1,
            max_dim: MAX_EXACT_I8_DOT_DIM,
        })
    );
}

#[test]
fn topk_prune_zero_error_overflow_and_tie_break_boundaries() {
    // error_bound == 0 is allowed (kills `< 0` -> `<= 0`)
    assert_eq!(
        certify_topk_prune(PruneContract {
            approx_score: 50,
            error_bound: 0,
            cutoff_score: 100,
            candidate_id: 1,
            cutoff_id: 2,
        }),
        Ok(true)
    );
    // Negative error_bound rejected
    assert_eq!(
        certify_topk_prune(PruneContract {
            approx_score: 50,
            error_bound: -1,
            cutoff_score: 100,
            candidate_id: 1,
            cutoff_id: 2,
        }),
        Err(AlgebraError::PruneUnsafe)
    );
    // Overflow on approx_score + error_bound returns Err(PruneUnsafe) (kills `.unwrap()`)
    assert_eq!(
        certify_topk_prune(PruneContract {
            approx_score: i64::MAX,
            error_bound: 1,
            cutoff_score: 100,
            candidate_id: 1,
            cutoff_id: 2,
        }),
        Err(AlgebraError::PruneUnsafe)
    );
    // Tie with candidate_id == cutoff_id MUST NOT prune (kills `>` -> `>=` and `true`)
    assert_eq!(
        certify_topk_prune(PruneContract {
            approx_score: 95,
            error_bound: 5,
            cutoff_score: 100,
            candidate_id: 2,
            cutoff_id: 2,
        }),
        Ok(false)
    );
}
