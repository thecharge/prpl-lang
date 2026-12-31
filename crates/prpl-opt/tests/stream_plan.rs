//! Integration tests for Task 16.2: semantic `StreamPlan` & effect-aware pipeline fusion (`P4`).

use prpl_opt::stream_plan::{
    AccumOp, DestinationSpec, FilterPred, FusionFallbackReason, MapOp, StageEffect,
    StreamEvalError, StreamOutput, StreamStageSpec, execute_fused_loop_plan,
    execute_stream_plan_eager, fuse_stream_plan, lower_stream_plan,
};

#[test]
fn pure_filter_map_reduce_fuses_with_zero_intermediates_and_exact_parity() {
    let stages = vec![
        StreamStageSpec::Filter {
            pred: FilterPred::ModNonZero(4),
            effect: StageEffect::Pure,
        },
        StreamStageSpec::Map {
            op: MapOp::ModAdd {
                modulus: 1024,
                add: 1,
            },
            effect: StageEffect::CheckedArithmetic,
        },
        StreamStageSpec::Reduce {
            init: 0,
            op: AccumOp::CheckedSum,
            effect: StageEffect::CheckedArithmetic,
        },
    ];
    let plan = lower_stream_plan(&stages, DestinationSpec::ScalarRegister);
    let fused = fuse_stream_plan(&plan);
    assert!(fused.fused);
    assert_eq!(fused.intermediate_allocs_eliminated, 2);
    assert_eq!(fused.fallback_reason, None);

    let input: Vec<i64> = (0..1024).map(|i| i + 17).collect();
    let eager_out = execute_stream_plan_eager(&plan, &input).expect("eager");
    let fused_out = execute_fused_loop_plan(&fused, &input).expect("fused");
    assert_eq!(eager_out, fused_out);
}

#[test]
fn stable_filter_map_scan_take_preserves_order_and_destination_capacity() {
    let stages = vec![
        StreamStageSpec::Filter {
            pred: FilterPred::AtLeast(0),
            effect: StageEffect::Pure,
        },
        StreamStageSpec::Map {
            op: MapOp::MulConst(3),
            effect: StageEffect::CheckedArithmetic,
        },
        StreamStageSpec::Scan {
            init: 0,
            op: AccumOp::CheckedSum,
            effect: StageEffect::CheckedArithmetic,
        },
        StreamStageSpec::Take { limit: 10 },
        StreamStageSpec::Take { limit: 4 },
    ];
    let plan = lower_stream_plan(
        &stages,
        DestinationSpec::Buffer {
            capacity: 4,
            in_place_compaction: true,
        },
    );
    let fused = fuse_stream_plan(&plan);
    assert!(fused.fused);
    // Adjacent takes collapsed to Take(4).
    assert_eq!(fused.stages.len(), 4);

    let input = [-5, 1, -2, 2, 3, 4, 5, 6];
    let eager_out = execute_stream_plan_eager(&plan, &input).expect("eager");
    let fused_out = execute_fused_loop_plan(&fused, &input).expect("fused");
    assert_eq!(eager_out, StreamOutput::Sequence(vec![3, 9, 18, 30]));
    assert_eq!(fused_out, eager_out);

    // Destination capacity overflow fails closed.
    let small_plan = lower_stream_plan(
        &stages,
        DestinationSpec::Buffer {
            capacity: 2,
            in_place_compaction: false,
        },
    );
    let small_fused = fuse_stream_plan(&small_plan);
    assert_eq!(
        execute_fused_loop_plan(&small_fused, &input),
        Err(StreamEvalError::DestinationOverflow { capacity: 2 })
    );
}

#[test]
fn checked_overflow_fault_is_preserved_identically_in_fused_loop() {
    let stages = vec![
        StreamStageSpec::Map {
            op: MapOp::AddConst(1),
            effect: StageEffect::CheckedArithmetic,
        },
        StreamStageSpec::Map {
            op: MapOp::AddConst(-1),
            effect: StageEffect::CheckedArithmetic,
        },
    ];
    let plan = lower_stream_plan(
        &stages,
        DestinationSpec::Buffer {
            capacity: 8,
            in_place_compaction: false,
        },
    );
    let fused = fuse_stream_plan(&plan);
    assert!(fused.fused);

    let input = [1, 2, i64::MAX, 4];
    assert_eq!(
        execute_stream_plan_eager(&plan, &input),
        Err(StreamEvalError::Overflow)
    );
    assert_eq!(
        execute_fused_loop_plan(&fused, &input),
        Err(StreamEvalError::Overflow)
    );
}

#[test]
fn unverified_impure_effect_fails_closed_to_unfused_fallback() {
    let stages = vec![
        StreamStageSpec::Map {
            op: MapOp::AddConst(1),
            effect: StageEffect::UnverifiedImpure,
        },
        StreamStageSpec::Filter {
            pred: FilterPred::AtLeast(0),
            effect: StageEffect::Pure,
        },
    ];
    let plan = lower_stream_plan(
        &stages,
        DestinationSpec::Buffer {
            capacity: 16,
            in_place_compaction: false,
        },
    );
    let fused = fuse_stream_plan(&plan);
    assert!(!fused.fused);
    assert_eq!(fused.intermediate_allocs_eliminated, 0);
    assert_eq!(
        fused.fallback_reason,
        Some(FusionFallbackReason::UnverifiedEffect)
    );
    // Fallback still evaluates accurately.
    let out = execute_fused_loop_plan(&fused, &[-2, -1, 0, 5]).expect("fallback eval");
    assert_eq!(out, StreamOutput::Sequence(vec![0, 1, 6]));
}
