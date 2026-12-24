//! Portable scalar kernels for strided array loops.
use super::ArrayError as Error;

/// One operation per loop, resolved before visiting elements.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ElementOp {
    /// Select between matching numeric branches using a trailing boolean vector.
    Where,
    /// Join arrays along one existing axis. All other lengths must agree.
    Concatenate,
    /// Join two equal shapes on a new axis of length two.
    Stack,
    /// Add matching arrays or a scalar with trailing-axis broadcasting.
    Add,
    /// Subtract the second operand from the first without integer wrap.
    Subtract,
    /// Multiply element pairs after expanding singleton axes.
    Multiply,
    /// Divide into binary64. Reject zero divisors and inexact integer conversions.
    Divide,
    /// Raise each base to its exponent. Integer exponents must be nonnegative.
    Power,
    /// Take magnitudes without signed overflow.
    Abs,
    /// Take square roots. Negative inputs yield NaN.
    Sqrt,
    /// Take the sine of each value in radians.
    Sin,
    /// Take the cosine of each value in radians.
    Cos,
    /// Raise e to each value. Overflow yields positive infinity.
    Exp,
    /// Take natural logarithms. Zero yields negative infinity.
    Log,
    /// Clamp elements within inclusive bounds. Reject reversed bounds.
    Clip,
    /// Identify NaNs in logical order. Integer elements always return false.
    IsNan,
    /// Identify finite values in logical order. Integer elements always return true.
    IsFinite,
}

/// A numeric cast may round only if the caller explicitly requests it.
pub fn exact_float(x: i64) -> Result<f64, Error> {
    // Use i128 for the reverse cast. Binary64 rounds i64::MAX up to 2^63.
    #[allow(clippy::cast_precision_loss)]
    let y = x as f64;
    #[allow(clippy::cast_possible_truncation)]
    let exact = y as i128 == i128::from(x);
    if exact { Ok(y) } else { Err(Error::Range) }
}

impl ElementOp {
    /// Resolve a public array name once.
    pub fn from_method(name: &str) -> Option<Self> {
        const OPS: &[(&str, ElementOp)] = &[
            ("where", ElementOp::Where),
            ("concatenate", ElementOp::Concatenate),
            ("stack", ElementOp::Stack),
            ("add", ElementOp::Add),
            ("subtract", ElementOp::Subtract),
            ("multiply", ElementOp::Multiply),
            ("divide", ElementOp::Divide),
            ("power", ElementOp::Power),
            ("abs", ElementOp::Abs),
            ("sqrt", ElementOp::Sqrt),
            ("sin", ElementOp::Sin),
            ("cos", ElementOp::Cos),
            ("exp", ElementOp::Exp),
            ("log", ElementOp::Log),
            ("clip", ElementOp::Clip),
            ("isnan", ElementOp::IsNan),
            ("isfinite", ElementOp::IsFinite),
        ];
        OPS.iter()
            .find_map(|&(key, op)| (key == name).then_some(op))
    }

    /// Whether both operands can broadcast.
    pub const fn binary(self) -> bool {
        matches!(
            self,
            Self::Add | Self::Subtract | Self::Multiply | Self::Divide | Self::Power | Self::Where
        )
    }

    /// Compute an integer result before checking the destination width.
    pub fn integer(self, a: i64, b: i64) -> Result<i64, Error> {
        match self {
            Self::Add => a.checked_add(b),
            Self::Subtract => a.checked_sub(b),
            Self::Multiply => a.checked_mul(b),
            Self::Power => {
                crate::builtins::checked_pow_i64(a, u64::try_from(b).map_err(|_| Error::Exponent)?)
            }
            Self::Abs => a.checked_abs(),
            _ => return Err(Error::Element),
        }
        .ok_or(Error::Arithmetic)
    }

    /// Preserve declared binary32 operations. Inputs are already exactly representable.
    pub fn float(self, a: f64, b: f64, single: bool) -> Result<f64, Error> {
        if single {
            #[allow(clippy::cast_possible_truncation)]
            let (x, y) = (a as f32, b as f32);
            return Ok(f64::from(self.single(x, y)?));
        }
        self.double(a, b)
    }

    fn double(self, a: f64, b: f64) -> Result<f64, Error> {
        Ok(match self {
            Self::Add => a + b,
            Self::Subtract => a - b,
            Self::Multiply => a * b,
            Self::Divide if b == 0.0 => return Err(Error::Zero),
            Self::Divide => a / b,
            Self::Power => libm::pow(a, b),
            Self::Abs => a.abs(),
            Self::Sqrt => libm::sqrt(a),
            Self::Sin => libm::sin(a),
            Self::Cos => libm::cos(a),
            Self::Exp => libm::exp(a),
            Self::Log => libm::log(a),
            _ => return Err(Error::Element),
        })
    }

    fn single(self, a: f32, b: f32) -> Result<f32, Error> {
        Ok(match self {
            Self::Add => a + b,
            Self::Subtract => a - b,
            Self::Multiply => a * b,
            Self::Power => libm::powf(a, b),
            Self::Abs => a.abs(),
            Self::Sqrt => libm::sqrtf(a),
            Self::Sin => libm::sinf(a),
            Self::Cos => libm::cosf(a),
            Self::Exp => libm::expf(a),
            Self::Log => libm::logf(a),
            _ => return Err(Error::Element),
        })
    }
}
