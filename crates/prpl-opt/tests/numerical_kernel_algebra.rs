//! Integration tests for Task 16.3: exact numerical kernel algebra (`P5`, `D01..D06`, `D10`, `F03`, `F04`).

use prpl_opt::kernel_algebra::{
    AlgebraError, AlgebraLaw, MAX_EXACT_I8_DOT_DIM, NumericDomain, PruneContract,
    certify_algebra_rewrite, certify_topk_prune, exact_dot_i8, exact_vnni_dot_i8,
};

#[test]
fn exact_i8_and_vnni_dot_certify_and_match_including_i8_min() {
    let cert_dot = certify_algebra_rewrite(
        NumericDomain::ExactI8Dot {
            dim: MAX_EXACT_I8_DOT_DIM,
        },
        AlgebraLaw::TreeReduce,
    )
    .expect("exact i8 dot within 4096 certifies");
    assert_eq!(cert_dot.accum_max, 4096 * 16_384);

    let cert_vnni = certify_algebra_rewrite(
        NumericDomain::ExactVnniU8I8 {
            dim: MAX_EXACT_I8_DOT_DIM,
        },
        AlgebraLaw::VnniBiasTransform,
    )
    .expect("exact VNNI within 4096 certifies");
    assert!(cert_vnni.accum_max < i128::from(i32::MAX));
    assert!(cert_vnni.accum_min > i128::from(i32::MIN));

    // Exhaustive corner cases including i8::MIN (-128) and i8::MAX (127) (F03).
    let a = [i8::MIN, i8::MIN, i8::MAX, -1, 0, 1, 42, -42];
    let b = [i8::MIN, i8::MAX, i8::MIN, i8::MIN, i8::MAX, -128, 127, -128];
    let d1 = exact_dot_i8(&a, &b).expect("scalar i8 dot");
    let d2 = exact_vnni_dot_i8(&a, &b).expect("vnni i8 dot");
    assert_eq!(d1, d2);

    // Dimension > 4096 fails closed.
    assert_eq!(
        certify_algebra_rewrite(
            NumericDomain::ExactI8Dot {
                dim: MAX_EXACT_I8_DOT_DIM + 1,
            },
            AlgebraLaw::SimdLaneGroup,
        ),
        Err(AlgebraError::DimensionExceedsExactBound {
            dim: MAX_EXACT_I8_DOT_DIM + 1,
            max_dim: MAX_EXACT_I8_DOT_DIM,
        })
    );
}

#[test]
fn ieee754_fp_reassociation_is_strictly_forbidden() {
    for domain in [
        NumericDomain::Ieee754F32Strict,
        NumericDomain::Ieee754F64Strict,
    ] {
        for law in [
            AlgebraLaw::Reassociate,
            AlgebraLaw::TreeReduce,
            AlgebraLaw::SimdLaneGroup,
        ] {
            assert_eq!(
                certify_algebra_rewrite(domain, law),
                Err(AlgebraError::FloatReassociationForbidden)
            );
        }
    }

    // Concrete F04 witness showing binary32 reassociation changes result:
    let a: f32 = 1.0e20;
    let b: f32 = -1.0e20;
    let c: f32 = 1.0;
    assert_ne!(((a + b) + c).to_bits(), (a + (b + c)).to_bits());
}

#[test]
fn associative_integer_range_bounds_and_topk_pruning_contracts() {
    let ok = certify_algebra_rewrite(
        NumericDomain::ExactIntAssocRange {
            min_val: -1_000_000,
            max_val: 1_000_000,
            len: 4096,
        },
        AlgebraLaw::TreeReduce,
    );
    assert!(ok.is_ok());

    // Overflowing range fails closed.
    let overflow = certify_algebra_rewrite(
        NumericDomain::ExactIntAssocRange {
            min_val: 0,
            max_val: i64::MAX / 2,
            len: 4,
        },
        AlgebraLaw::Reassociate,
    );
    assert_eq!(overflow, Err(AlgebraError::AssociativeRangeOverflow));

    // D06 / D10 pruning upper-bound contract:
    // Strictly below cutoff -> safe to prune.
    assert_eq!(
        certify_topk_prune(PruneContract {
            approx_score: 90,
            error_bound: 5,
            cutoff_score: 100,
            candidate_id: 1,
            cutoff_id: 2,
        }),
        Ok(true)
    );
    // Equal upper bound, worse tie-break ID -> safe to prune.
    assert_eq!(
        certify_topk_prune(PruneContract {
            approx_score: 95,
            error_bound: 5,
            cutoff_score: 100,
            candidate_id: 10,
            cutoff_id: 2,
        }),
        Ok(true)
    );
    // Equal upper bound, better tie-break ID -> MUST NOT prune.
    assert_eq!(
        certify_topk_prune(PruneContract {
            approx_score: 95,
            error_bound: 5,
            cutoff_score: 100,
            candidate_id: 1,
            cutoff_id: 2,
        }),
        Ok(false)
    );
    // Negative error bound -> invalid contract, fail closed.
    assert_eq!(
        certify_topk_prune(PruneContract {
            approx_score: 50,
            error_bound: -1,
            cutoff_score: 100,
            candidate_id: 10,
            cutoff_id: 2,
        }),
        Err(AlgebraError::PruneUnsafe)
    );
}
