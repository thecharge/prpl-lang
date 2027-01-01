//! Mutation-killing unit tests for `prpl_opt::stream_plan`.

use prpl_opt::stream_plan::{
    AccumOp, DestinationSpec, FilterPred, FusionFallbackReason, MapOp, StageEffect,
    StreamEvalError, StreamOutput, StreamStageSpec, execute_fused_loop_plan,
    execute_stream_plan_eager, fuse_stream_plan, lower_stream_plan,
};

#[test]
fn fusion_eligibility_empty_mid_reduce_and_scalar_dest_rules() {
    // Empty stages -> EmptyPipeline fallback
    let empty = lower_stream_plan(&[], DestinationSpec::ScalarRegister);
    let f_empty = fuse_stream_plan(&empty);
    assert!(!f_empty.fused);
    assert_eq!(
        f_empty.fallback_reason,
        Some(FusionFallbackReason::EmptyPipeline)
    );

    // Reduce not at last position -> NonTerminalReduce fallback
    let mid_reduce = lower_stream_plan(
        &[
            StreamStageSpec::Reduce {
                init: 0,
                op: AccumOp::CheckedSum,
                effect: StageEffect::CheckedArithmetic,
            },
            StreamStageSpec::Map {
                op: MapOp::AddConst(1),
                effect: StageEffect::CheckedArithmetic,
            },
        ],
        DestinationSpec::ScalarRegister,
    );
    let f_mid = fuse_stream_plan(&mid_reduce);
    assert!(!f_mid.fused);
    assert_eq!(
        f_mid.fallback_reason,
        Some(FusionFallbackReason::NonTerminalReduce)
    );

    // Buffer with in_place_compaction + Reduce -> UnsafeInPlaceAliasing
    let bad_inplace = lower_stream_plan(
        &[
            StreamStageSpec::Filter {
                pred: FilterPred::AtLeast(0),
                effect: StageEffect::Pure,
            },
            StreamStageSpec::Reduce {
                init: 0,
                op: AccumOp::CheckedSum,
                effect: StageEffect::CheckedArithmetic,
            },
        ],
        DestinationSpec::Buffer {
            capacity: 4,
            in_place_compaction: true,
        },
    );
    let f_dest = fuse_stream_plan(&bad_inplace);
    assert!(!f_dest.fused);
    assert_eq!(
        f_dest.fallback_reason,
        Some(FusionFallbackReason::UnsafeInPlaceAliasing)
    );

    // Unfused plan passed to execute_fused_loop_plan falls back to eager execution
    let unfused_buf = lower_stream_plan(
        &[StreamStageSpec::Map {
            op: MapOp::AddConst(5),
            effect: StageEffect::UnverifiedImpure,
        }],
        DestinationSpec::Buffer {
            capacity: 4,
            in_place_compaction: false,
        },
    );
    let fused_impure = fuse_stream_plan(&unfused_buf);
    assert!(!fused_impure.fused);
    let res = execute_fused_loop_plan(&fused_impure, &[1, 2]).expect("fallback eager");
    assert_eq!(res, StreamOutput::Sequence(vec![6, 7]));
}

#[test]
fn eager_and_fused_overflow_zero_modulus_exact_capacity_and_mod_nonzero() {
    // Exact capacity boundary: 2 elements in capacity 2 MUST succeed (kills `>=` vs `>`).
    let take_plan = lower_stream_plan(
        &[StreamStageSpec::Map {
            op: MapOp::ModAdd { modulus: 4, add: 3 },
            effect: StageEffect::CheckedArithmetic,
        }],
        DestinationSpec::Buffer {
            capacity: 2,
            in_place_compaction: false,
        },
    );
    let take_fused = fuse_stream_plan(&take_plan);
    assert!(take_fused.fused);
    assert_eq!(
        execute_stream_plan_eager(&take_plan, &[5, 6]),
        Ok(StreamOutput::Sequence(vec![4, 5]))
    );
    assert_eq!(
        execute_fused_loop_plan(&take_fused, &[5, 6]),
        Ok(StreamOutput::Sequence(vec![4, 5]))
    );
    // 3 elements in capacity 2 overflows in eager AND fused
    assert_eq!(
        execute_stream_plan_eager(&take_plan, &[5, 6, 7]),
        Err(StreamEvalError::DestinationOverflow { capacity: 2 })
    );
    assert_eq!(
        execute_fused_loop_plan(&take_fused, &[5, 6, 7]),
        Err(StreamEvalError::DestinationOverflow { capacity: 2 })
    );

    // ModAdd with modulus == 0 -> DivisionByZero (kills `<= 0` -> `< 0` and `false`)
    let mod0 = lower_stream_plan(
        &[StreamStageSpec::Map {
            op: MapOp::ModAdd { modulus: 0, add: 1 },
            effect: StageEffect::CheckedArithmetic,
        }],
        DestinationSpec::Buffer {
            capacity: 4,
            in_place_compaction: false,
        },
    );
    assert_eq!(
        execute_stream_plan_eager(&mod0, &[1]),
        Err(StreamEvalError::InvalidModulus)
    );
    assert_eq!(
        execute_fused_loop_plan(&fuse_stream_plan(&mod0), &[1]),
        Err(StreamEvalError::InvalidModulus)
    );

    // FilterPred::ModNonZero(0) -> DivisionByZero (kills `<= 0` -> `< 0` and `false`)
    let filt0 = lower_stream_plan(
        &[StreamStageSpec::Filter {
            pred: FilterPred::ModNonZero(0),
            effect: StageEffect::Pure,
        }],
        DestinationSpec::Buffer {
            capacity: 4,
            in_place_compaction: false,
        },
    );
    assert_eq!(
        execute_stream_plan_eager(&filt0, &[1]),
        Err(StreamEvalError::InvalidModulus)
    );
    assert_eq!(
        execute_fused_loop_plan(&fuse_stream_plan(&filt0), &[1]),
        Err(StreamEvalError::InvalidModulus)
    );

    // FilterPred::ModNonZero(2) filters evens out, keeps odds
    let filt2 = lower_stream_plan(
        &[StreamStageSpec::Filter {
            pred: FilterPred::ModNonZero(2),
            effect: StageEffect::Pure,
        }],
        DestinationSpec::Buffer {
            capacity: 4,
            in_place_compaction: false,
        },
    );
    assert_eq!(
        execute_fused_loop_plan(&fuse_stream_plan(&filt2), &[2, 3, 4, 5]),
        Ok(StreamOutput::Sequence(vec![3, 5]))
    );
}

#[test]
fn scan_and_reduce_overflow_and_scalar_output_parity() {
    let scan_ovf = lower_stream_plan(
        &[StreamStageSpec::Scan {
            init: i64::MAX,
            op: AccumOp::CheckedSum,
            effect: StageEffect::CheckedArithmetic,
        }],
        DestinationSpec::Buffer {
            capacity: 4,
            in_place_compaction: false,
        },
    );
    assert_eq!(
        execute_stream_plan_eager(&scan_ovf, &[1]),
        Err(StreamEvalError::Overflow)
    );
    assert_eq!(
        execute_fused_loop_plan(&fuse_stream_plan(&scan_ovf), &[1]),
        Err(StreamEvalError::Overflow)
    );

    let red_ovf = lower_stream_plan(
        &[StreamStageSpec::Reduce {
            init: i64::MAX,
            op: AccumOp::CheckedSum,
            effect: StageEffect::CheckedArithmetic,
        }],
        DestinationSpec::ScalarRegister,
    );
    assert_eq!(
        execute_stream_plan_eager(&red_ovf, &[1]),
        Err(StreamEvalError::Overflow)
    );
    assert_eq!(
        execute_fused_loop_plan(&fuse_stream_plan(&red_ovf), &[1]),
        Err(StreamEvalError::Overflow)
    );

    // Reduce with valid sum returns Scalar (kills has_reduce true/false mutants)
    let red_ok = lower_stream_plan(
        &[StreamStageSpec::Reduce {
            init: 10,
            op: AccumOp::CheckedSum,
            effect: StageEffect::CheckedArithmetic,
        }],
        DestinationSpec::ScalarRegister,
    );
    assert_eq!(
        execute_fused_loop_plan(&fuse_stream_plan(&red_ok), &[1, 2, 3]),
        Ok(StreamOutput::Scalar(16))
    );
}
