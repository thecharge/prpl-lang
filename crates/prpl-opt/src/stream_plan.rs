//! Semantic `StreamPlan` & effect-aware pipeline fusion (`P4`, `C04..C10`).
//!
//! Lowers `map`/`filter`/`reduce`/`scan`/`take` pipelines to a semantic [`StreamPlan`]
//! preserving evaluation/effect order, checked integer overflow (`F002`), and stable
//! filter sequence semantics, fusing into single-pass destination-passing loops with
//! fail-closed fallback on unverified or impure effects.

use std::fmt;

/// Effect classification for a single stream stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageEffect {
    /// Total pure computation with no side effects or traps.
    Pure,
    /// Pure except for checked integer arithmetic traps (`F002`), whose order must be preserved.
    CheckedArithmetic,
    /// Observable I/O, mutation, or unverified external call (must fail closed to unfused).
    UnverifiedImpure,
}

/// Element-wise transform operator in a semantic stream stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapOp {
    /// Checked `x + c`.
    AddConst(i64),
    /// Checked `x * c`.
    MulConst(i64),
    /// Checked `(x % m) + add` (with `m > 0`).
    ModAdd {
        /// Positive modulus.
        modulus: i64,
        /// Additive offset.
        add: i64,
    },
}

/// Filter predicate in a semantic stream stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterPred {
    /// `x % m != 0` (with `m > 0`).
    ModNonZero(i64),
    /// `x >= threshold`.
    AtLeast(i64),
    /// `x < threshold`.
    LessThan(i64),
}

/// Reduction / prefix-scan combining operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccumOp {
    /// Checked integer sum (`acc + x`).
    CheckedSum,
    /// Running maximum (`acc.max(x)`).
    Max,
}

/// One semantic pipeline stage in evaluation order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamStageSpec {
    /// Element-wise transformation (`map`).
    Map {
        /// Transformation operator.
        op: MapOp,
        /// Declared/inferred stage effect.
        effect: StageEffect,
    },
    /// Stable order-preserving predicate (`filter`).
    Filter {
        /// Predicate.
        pred: FilterPred,
        /// Declared/inferred stage effect.
        effect: StageEffect,
    },
    /// Prefix limit (`take(limit)`).
    Take {
        /// Maximum elements emitted.
        limit: usize,
    },
    /// Inclusive prefix scan emitting running accumulator (`scan`).
    Scan {
        /// Initial accumulator.
        init: i64,
        /// Combining operator.
        op: AccumOp,
        /// Declared/inferred stage effect.
        effect: StageEffect,
    },
    /// Terminal fold into a single scalar (`reduce`).
    Reduce {
        /// Initial accumulator.
        init: i64,
        /// Combining operator.
        op: AccumOp,
        /// Declared/inferred stage effect.
        effect: StageEffect,
    },
}

impl StreamStageSpec {
    /// Return the effect class of this stage.
    #[must_use]
    pub const fn effect(&self) -> StageEffect {
        match self {
            Self::Map { effect, .. }
            | Self::Filter { effect, .. }
            | Self::Scan { effect, .. }
            | Self::Reduce { effect, .. } => *effect,
            Self::Take { .. } => StageEffect::Pure,
        }
    }
}

/// Destination-passing output strategy for a [`StreamPlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinationSpec {
    /// Write filtered/mapped/scanned elements directly into caller-provided output buffer.
    Buffer {
        /// Destination element capacity.
        capacity: usize,
        /// True when output aliases input for in-place compaction (`written <= read_idx`, `C10`).
        in_place_compaction: bool,
    },
    /// Accumulate directly into a scalar register (for terminal `Reduce`).
    ScalarRegister,
}

/// Semantic stream pipeline IR prior to fusion lowering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamPlan {
    /// Ordered pipeline stages.
    pub stages: Vec<StreamStageSpec>,
    /// Output destination strategy.
    pub destination: DestinationSpec,
    /// True when checked overflow order must be preserved verbatim (`C07`, `C08`).
    pub preserve_checked_overflow: bool,
}

/// Reason a [`StreamPlan`] failed closed and kept unfused evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FusionFallbackReason {
    /// One or more stages have unverified/impure effects.
    UnverifiedEffect,
    /// A `Reduce` stage is followed by another stage.
    NonTerminalReduce,
    /// In-place compaction requested with a stage that can violate `written <= read_idx` (`C10`).
    UnsafeInPlaceAliasing,
    /// Empty pipeline has nothing to fuse.
    EmptyPipeline,
}

/// Result of lowering a [`StreamPlan`] through effect-aware fusion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FusedLoopPlan {
    /// True when stages were fused into a single-pass destination-passing loop.
    pub fused: bool,
    /// Intermediate buffer allocations eliminated by fusion (`0` when unfused).
    pub intermediate_allocs_eliminated: usize,
    /// Fallback reason when `fused == false`.
    pub fallback_reason: Option<FusionFallbackReason>,
    /// Ordered stages executed inside the single-pass loop (or eagerly if unfused).
    pub stages: Vec<StreamStageSpec>,
    /// Output destination strategy.
    pub destination: DestinationSpec,
}

/// Runtime fault returned by checked stream evaluation (`F002` overflow / capacity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamEvalError {
    /// Checked integer arithmetic overflow (`F002`).
    Overflow,
    /// Invalid non-positive modulus.
    InvalidModulus,
    /// Destination buffer capacity exceeded.
    DestinationOverflow {
        /// Destination capacity.
        capacity: usize,
    },
}

impl fmt::Display for StreamEvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for StreamEvalError {}

/// Output produced by executing a [`StreamPlan`] or [`FusedLoopPlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamOutput {
    /// Sequence of elements written into the destination buffer in stable order.
    Sequence(Vec<i64>),
    /// Terminal scalar reduction value.
    Scalar(i64),
}

/// Lower raw stages and destination contract into a semantic [`StreamPlan`].
#[must_use]
pub fn lower_stream_plan(stages: &[StreamStageSpec], destination: DestinationSpec) -> StreamPlan {
    StreamPlan {
        stages: stages.to_vec(),
        destination,
        preserve_checked_overflow: true,
    }
}

/// Fuse a [`StreamPlan`] into a single-pass destination-passing loop when all effects
/// and aliasing invariants are proved; otherwise fail closed to unfused fallback.
#[must_use]
pub fn fuse_stream_plan(plan: &StreamPlan) -> FusedLoopPlan {
    if plan.stages.is_empty() {
        return unfused(plan, FusionFallbackReason::EmptyPipeline);
    }
    if plan
        .stages
        .iter()
        .any(|s| s.effect() == StageEffect::UnverifiedImpure)
    {
        return unfused(plan, FusionFallbackReason::UnverifiedEffect);
    }
    for (idx, stage) in plan.stages.iter().enumerate() {
        if matches!(stage, StreamStageSpec::Reduce { .. }) && idx + 1 != plan.stages.len() {
            return unfused(plan, FusionFallbackReason::NonTerminalReduce);
        }
    }
    if let DestinationSpec::Buffer {
        in_place_compaction: true,
        ..
    } = plan.destination
        && plan
            .stages
            .iter()
            .any(|s| matches!(s, StreamStageSpec::Reduce { .. }))
    {
        return unfused(plan, FusionFallbackReason::UnsafeInPlaceAliasing);
    }

    let mut normalized = Vec::with_capacity(plan.stages.len());
    for stage in &plan.stages {
        match (normalized.last_mut(), stage) {
            (
                Some(StreamStageSpec::Take { limit: prev }),
                StreamStageSpec::Take { limit: next },
            ) => {
                *prev = (*prev).min(*next);
            }
            _ => normalized.push(stage.clone()),
        }
    }
    let eliminated = plan.stages.len().saturating_sub(1);
    FusedLoopPlan {
        fused: true,
        intermediate_allocs_eliminated: eliminated,
        fallback_reason: None,
        stages: normalized,
        destination: plan.destination,
    }
}

fn unfused(plan: &StreamPlan, reason: FusionFallbackReason) -> FusedLoopPlan {
    FusedLoopPlan {
        fused: false,
        intermediate_allocs_eliminated: 0,
        fallback_reason: Some(reason),
        stages: plan.stages.clone(),
        destination: plan.destination,
    }
}

/// Reference eager stage-by-stage evaluator (allocating intermediates per stage) for parity testing.
pub fn execute_stream_plan_eager(
    plan: &StreamPlan,
    input: &[i64],
) -> Result<StreamOutput, StreamEvalError> {
    let mut current: Vec<i64> = input.to_vec();
    for stage in &plan.stages {
        match apply_eager_stage(stage, current)? {
            StreamOutput::Sequence(next) => current = next,
            StreamOutput::Scalar(acc) => return Ok(StreamOutput::Scalar(acc)),
        }
    }
    if let DestinationSpec::Buffer { capacity, .. } = plan.destination
        && current.len() > capacity
    {
        return Err(StreamEvalError::DestinationOverflow { capacity });
    }
    Ok(StreamOutput::Sequence(current))
}

fn apply_eager_stage(
    stage: &StreamStageSpec,
    mut current: Vec<i64>,
) -> Result<StreamOutput, StreamEvalError> {
    match *stage {
        StreamStageSpec::Map { op, .. } => {
            let next: Result<Vec<i64>, _> = current.into_iter().map(|x| eval_map(op, x)).collect();
            Ok(StreamOutput::Sequence(next?))
        }
        StreamStageSpec::Filter { pred, .. } => {
            let mut next = Vec::with_capacity(current.len());
            for x in current {
                if eval_filter(pred, x)? {
                    next.push(x);
                }
            }
            Ok(StreamOutput::Sequence(next))
        }
        StreamStageSpec::Take { limit } => {
            current.truncate(limit);
            Ok(StreamOutput::Sequence(current))
        }
        StreamStageSpec::Scan { init, op, .. } => {
            let mut next = Vec::with_capacity(current.len());
            let mut acc = init;
            for x in current {
                acc = eval_accum(op, acc, x)?;
                next.push(acc);
            }
            Ok(StreamOutput::Sequence(next))
        }
        StreamStageSpec::Reduce { init, op, .. } => {
            let mut acc = init;
            for x in current {
                acc = eval_accum(op, acc, x)?;
            }
            Ok(StreamOutput::Scalar(acc))
        }
    }
}

/// Execute a fused single-pass destination-passing loop with zero intermediate allocations.
///
/// Preserves exact evaluation order, checked overflow faults (`C07`/`C08`), stable filter
/// sequence order (`C09`), and in-place compaction frontier (`written <= read_idx`, `C10`).
pub fn execute_fused_loop_plan(
    plan: &FusedLoopPlan,
    input: &[i64],
) -> Result<StreamOutput, StreamEvalError> {
    if !plan.fused {
        let fallback = StreamPlan {
            stages: plan.stages.clone(),
            destination: plan.destination,
            preserve_checked_overflow: true,
        };
        return execute_stream_plan_eager(&fallback, input);
    }

    let mut scan_states: Vec<i64> = plan
        .stages
        .iter()
        .map(|s| match s {
            StreamStageSpec::Scan { init, .. } | StreamStageSpec::Reduce { init, .. } => *init,
            _ => 0,
        })
        .collect();
    let mut take_counts = vec![0usize; plan.stages.len()];
    let has_reduce = matches!(plan.stages.last(), Some(StreamStageSpec::Reduce { .. }));
    let mut out = if has_reduce {
        Vec::new()
    } else {
        Vec::with_capacity(input.len())
    };
    let cap = match plan.destination {
        DestinationSpec::Buffer { capacity, .. } => Some(capacity),
        DestinationSpec::ScalarRegister => None,
    };

    for (read_idx, &item) in input.iter().enumerate() {
        match step_fused_item(item, &plan.stages, &mut scan_states, &mut take_counts)? {
            StepResult::Emit(val) => {
                if !has_reduce {
                    if cap.is_some_and(|c| out.len() >= c) {
                        return Err(StreamEvalError::DestinationOverflow {
                            capacity: cap.unwrap_or(0),
                        });
                    }
                    // C10 in-place compaction frontier invariant: written <= read_idx.
                    debug_assert!(out.len() <= read_idx);
                    out.push(val);
                }
            }
            StepResult::Skip => {}
            StepResult::Stop => break,
        }
    }

    if has_reduce {
        Ok(StreamOutput::Scalar(*scan_states.last().unwrap_or(&0)))
    } else {
        Ok(StreamOutput::Sequence(out))
    }
}

enum StepResult {
    Emit(i64),
    Skip,
    Stop,
}

fn step_fused_item(
    mut val: i64,
    stages: &[StreamStageSpec],
    scan_states: &mut [i64],
    take_counts: &mut [usize],
) -> Result<StepResult, StreamEvalError> {
    for (idx, stage) in stages.iter().enumerate() {
        match *stage {
            StreamStageSpec::Map { op, .. } => val = eval_map(op, val)?,
            StreamStageSpec::Filter { pred, .. } => {
                if !eval_filter(pred, val)? {
                    return Ok(StepResult::Skip);
                }
            }
            StreamStageSpec::Take { limit } => {
                if take_counts[idx] >= limit {
                    return Ok(StepResult::Stop);
                }
                take_counts[idx] += 1;
            }
            StreamStageSpec::Scan { op, .. } => {
                let next = eval_accum(op, scan_states[idx], val)?;
                scan_states[idx] = next;
                val = next;
            }
            StreamStageSpec::Reduce { op, .. } => {
                scan_states[idx] = eval_accum(op, scan_states[idx], val)?;
                return Ok(StepResult::Emit(scan_states[idx]));
            }
        }
    }
    Ok(StepResult::Emit(val))
}

fn eval_map(op: MapOp, x: i64) -> Result<i64, StreamEvalError> {
    match op {
        MapOp::AddConst(c) => x.checked_add(c).ok_or(StreamEvalError::Overflow),
        MapOp::MulConst(c) => x.checked_mul(c).ok_or(StreamEvalError::Overflow),
        MapOp::ModAdd { modulus, add } => {
            if modulus <= 0 {
                return Err(StreamEvalError::InvalidModulus);
            }
            let rem = x.checked_rem(modulus).ok_or(StreamEvalError::Overflow)?;
            rem.checked_add(add).ok_or(StreamEvalError::Overflow)
        }
    }
}

fn eval_filter(pred: FilterPred, x: i64) -> Result<bool, StreamEvalError> {
    match pred {
        FilterPred::ModNonZero(m) => {
            if m <= 0 {
                return Err(StreamEvalError::InvalidModulus);
            }
            let rem = x.checked_rem(m).ok_or(StreamEvalError::Overflow)?;
            Ok(rem != 0)
        }
        FilterPred::AtLeast(t) => Ok(x >= t),
        FilterPred::LessThan(t) => Ok(x < t),
    }
}

fn eval_accum(op: AccumOp, acc: i64, x: i64) -> Result<i64, StreamEvalError> {
    match op {
        AccumOp::CheckedSum => acc.checked_add(x).ok_or(StreamEvalError::Overflow),
        AccumOp::Max => Ok(acc.max(x)),
    }
}
