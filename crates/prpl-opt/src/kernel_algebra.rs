//! Exact numerical kernel algebra (`P5`, `D01..D06`, `D10`, `F03`, `F04`).
//!
//! Distinguishes exact integer / VNNI algebra (`i8` dot + bias correction, associative
//! range bounds) from non-associative IEEE-754 floating-point operations (forbidding
//! silent FP reassociation per `F04-fp-no-reassociate.smt2`) and enforces explicit
//! error-interval / pruning-upper-bound contracts (`D06`, `D10`).

use std::fmt;

/// Maximum exact `i8` dot dimension whose `i32` accumulation and VNNI bias correction
/// are formally proved overflow-free (`D02`, `D04`: `4096 * 16384 = 67,108,864 << i32::MAX`).
pub const MAX_EXACT_I8_DOT_DIM: usize = 4096;

/// Numerical domain for a candidate algebraic rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericDomain {
    /// Exact signed `i8 x i8 -> i32` dot product over `dim` elements (`D01`, `D02`).
    ExactI8Dot {
        /// Vector dimension.
        dim: usize,
    },
    /// Exact VNNI `(u8)(a + 128) x i8 -> i32` dot product with `-128 * sum(b)` correction (`D03`, `D04`, `F03`).
    ExactVnniU8I8 {
        /// Vector dimension.
        dim: usize,
    },
    /// Exact signed integer reduction over `len` values bounded in `[min_val, max_val]` (`D05`).
    ExactIntAssocRange {
        /// Proven inclusive element minimum.
        min_val: i64,
        /// Proven inclusive element maximum.
        max_val: i64,
        /// Number of elements reduced.
        len: usize,
    },
    /// Strict IEEE-754 binary32 floating point (non-associative, `F04`).
    Ieee754F32Strict,
    /// Strict IEEE-754 binary64 floating point (non-associative, `F04`).
    Ieee754F64Strict,
}

/// Algebraic transformation requested by an optimization pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlgebraLaw {
    /// Reassociate `(a + b) + c -> a + (b + c)`.
    Reassociate,
    /// Tree-based parallel or SIMD lane reduction (`D05`).
    TreeReduce,
    /// Regroup lanes into SIMD/GPU partial accumulators.
    SimdLaneGroup,
    /// Transform signed `i8` dot into VNNI `u8 x i8` + bias correction (`D03`, `F03`).
    VnniBiasTransform,
}

/// Machine-readable certificate proving an algebraic rewrite is exact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlgebraCertificate {
    /// Certified numeric domain.
    pub domain: NumericDomain,
    /// Certified algebraic law.
    pub law: AlgebraLaw,
    /// Proven inclusive accumulator lower bound (in widened `i128`).
    pub accum_min: i128,
    /// Proven inclusive accumulator upper bound (in widened `i128`).
    pub accum_max: i128,
}

/// Fail-closed rejection error for numerical kernel algebra checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlgebraError {
    /// Silent IEEE-754 floating-point reassociation is forbidden (`F04-fp-no-reassociate.smt2`).
    FloatReassociationForbidden,
    /// Dimension exceeds proven exact `i32` accumulation bound (`D02`, `D04`).
    DimensionExceedsExactBound {
        /// Requested dimension.
        dim: usize,
        /// Maximum proved dimension.
        max_dim: usize,
    },
    /// Integer range can overflow `i64` under reassociation (`D05`).
    AssociativeRangeOverflow,
    /// Law does not apply to the given numeric domain.
    IncompatibleDomainLaw,
    /// Vector lengths disagree.
    LengthMismatch {
        /// Left vector length.
        lhs: usize,
        /// Right vector length.
        rhs: usize,
    },
    /// Pruning contract rejected because upper bound does not strictly beat cutoff (`D06`, `D10`).
    PruneUnsafe,
}

impl fmt::Display for AlgebraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for AlgebraError {}

/// Certify whether `law` is exact and sound on `domain` (fail-closed).
pub fn certify_algebra_rewrite(
    domain: NumericDomain,
    law: AlgebraLaw,
) -> Result<AlgebraCertificate, AlgebraError> {
    match domain {
        NumericDomain::Ieee754F32Strict | NumericDomain::Ieee754F64Strict => {
            Err(AlgebraError::FloatReassociationForbidden)
        }
        NumericDomain::ExactI8Dot { dim } => certify_i8_dot(domain, dim, law),
        NumericDomain::ExactVnniU8I8 { dim } => certify_vnni(domain, dim, law),
        NumericDomain::ExactIntAssocRange {
            min_val,
            max_val,
            len,
        } => certify_int_assoc(domain, min_val, max_val, len, law),
    }
}

fn certify_i8_dot(
    domain: NumericDomain,
    dim: usize,
    law: AlgebraLaw,
) -> Result<AlgebraCertificate, AlgebraError> {
    if dim > MAX_EXACT_I8_DOT_DIM {
        return Err(AlgebraError::DimensionExceedsExactBound {
            dim,
            max_dim: MAX_EXACT_I8_DOT_DIM,
        });
    }
    let bound = (dim as i128) * 16_384;
    Ok(AlgebraCertificate {
        domain,
        law,
        accum_min: -bound,
        accum_max: bound,
    })
}

fn certify_vnni(
    domain: NumericDomain,
    dim: usize,
    law: AlgebraLaw,
) -> Result<AlgebraCertificate, AlgebraError> {
    if dim > MAX_EXACT_I8_DOT_DIM {
        return Err(AlgebraError::DimensionExceedsExactBound {
            dim,
            max_dim: MAX_EXACT_I8_DOT_DIM,
        });
    }
    // Max unsigned*signed intermediate: 255 * 128 * dim <= 133,693,440 << i32::MAX (D04).
    let max_pos = (dim as i128) * 255 * 127;
    let max_neg = -(dim as i128) * 255 * 128;
    Ok(AlgebraCertificate {
        domain,
        law,
        accum_min: max_neg,
        accum_max: max_pos,
    })
}

fn certify_int_assoc(
    domain: NumericDomain,
    min_val: i64,
    max_val: i64,
    len: usize,
    law: AlgebraLaw,
) -> Result<AlgebraCertificate, AlgebraError> {
    if law == AlgebraLaw::VnniBiasTransform {
        return Err(AlgebraError::IncompatibleDomainLaw);
    }
    if min_val > max_val {
        return Err(AlgebraError::AssociativeRangeOverflow);
    }
    let lo = i128::from(min_val) * (len as i128);
    let hi = i128::from(max_val) * (len as i128);
    if lo < i128::from(i64::MIN) || hi > i128::from(i64::MAX) {
        return Err(AlgebraError::AssociativeRangeOverflow);
    }
    Ok(AlgebraCertificate {
        domain,
        law,
        accum_min: lo,
        accum_max: hi,
    })
}

/// Exact scalar signed `i8` dot product into `i32` (`D01`, `D02`).
pub fn exact_dot_i8(a: &[i8], b: &[i8]) -> Result<i32, AlgebraError> {
    if a.len() != b.len() {
        return Err(AlgebraError::LengthMismatch {
            lhs: a.len(),
            rhs: b.len(),
        });
    }
    if a.len() > MAX_EXACT_I8_DOT_DIM {
        return Err(AlgebraError::DimensionExceedsExactBound {
            dim: a.len(),
            max_dim: MAX_EXACT_I8_DOT_DIM,
        });
    }
    let mut acc: i32 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        acc += i32::from(x) * i32::from(y);
    }
    Ok(acc)
}

/// Exact VNNI bias-corrected `u8 x i8 -> i32` dot product (`D03`, `D04`, `F03`).
///
/// Maps each signed `a[i]` via `u = a[i].wrapping_add(-128) as u8` (equivalent to `a[i] + 128`
/// in `[0, 255]`, including `i8::MIN = -128 -> 0`) and subtracts `128 * sum(b)`.
pub fn exact_vnni_dot_i8(a: &[i8], b: &[i8]) -> Result<i32, AlgebraError> {
    if a.len() != b.len() {
        return Err(AlgebraError::LengthMismatch {
            lhs: a.len(),
            rhs: b.len(),
        });
    }
    if a.len() > MAX_EXACT_I8_DOT_DIM {
        return Err(AlgebraError::DimensionExceedsExactBound {
            dim: a.len(),
            max_dim: MAX_EXACT_I8_DOT_DIM,
        });
    }
    let mut vnni_acc: i32 = 0;
    let mut b_sum: i32 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let u = x.to_ne_bytes()[0] ^ 0x80;
        let yi = i32::from(y);
        vnni_acc += i32::from(u) * yi;
        b_sum += yi;
    }
    Ok(vnni_acc - 128 * b_sum)
}

/// Certified top-k pruning upper-bound contract (`D06`, `D10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PruneContract {
    /// Quantized or approximate lower/center score (scaled fixed-point integer).
    pub approx_score: i64,
    /// Certified non-negative upper error bound `eps >= 0` such that `true_score <= approx_score + eps`.
    pub error_bound: i64,
    /// Current k-th best exact threshold score.
    pub cutoff_score: i64,
    /// Candidate deterministic tie-break ID (smaller ID wins ties).
    pub candidate_id: u64,
    /// Cutoff deterministic tie-break ID.
    pub cutoff_id: u64,
}

/// Verify whether a candidate may be soundly pruned without losing exact top-k (`D06`, `D10`).
///
/// Pruning is certified ONLY when `error_bound >= 0` and either:
/// - `approx_score + error_bound < cutoff_score`, OR
/// - `approx_score + error_bound == cutoff_score` and `candidate_id > cutoff_id` (loses stable tie-break).
pub fn certify_topk_prune(contract: PruneContract) -> Result<bool, AlgebraError> {
    if contract.error_bound < 0 {
        return Err(AlgebraError::PruneUnsafe);
    }
    let upper_bound = contract
        .approx_score
        .checked_add(contract.error_bound)
        .ok_or(AlgebraError::PruneUnsafe)?;
    if upper_bound < contract.cutoff_score {
        return Ok(true);
    }
    if upper_bound == contract.cutoff_score && contract.candidate_id > contract.cutoff_id {
        return Ok(true);
    }
    Ok(false)
}
