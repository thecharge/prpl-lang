//! Axis reduction policy shared by compiler and interpreter.
use super::{ArrayError as Error, DType, Layout};

/// Checked reductions on one axis at a time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reduction {
    /// Sum an axis using checked integers or the fixed floating reduction tree.
    Sum,
    /// Compute the binary64 arithmetic mean along one axis.
    Mean,
    /// Compute variance with divisor length minus correction.
    Var,
    /// Compute standard deviation with divisor length minus correction.
    Std,
    /// Select the smallest value along one nonempty axis.
    Min,
    /// Select the largest value along one nonempty axis.
    Max,
    /// Return the first minimum position along an axis.
    Argmin,
    /// Return the first maximum position along an axis.
    Argmax,
    /// Accumulate successive totals along one axis and keep the original shape.
    Cumsum,
}

impl Reduction {
    /// Resolve a public method before inspecting any elements.
    pub fn from_method(name: &str) -> Option<Self> {
        match name {
            "sum" => Some(Self::Sum),
            "mean" => Some(Self::Mean),
            "var" => Some(Self::Var),
            "std" => Some(Self::Std),
            "min" => Some(Self::Min),
            "max" => Some(Self::Max),
            "argmin" => Some(Self::Argmin),
            "argmax" => Some(Self::Argmax),
            "cumsum" => Some(Self::Cumsum),
            _ => None,
        }
    }

    /// Integer sums widen to i64. Floating sums widen to binary64.
    pub fn dtype(self, input: DType) -> DType {
        match self {
            Self::Min | Self::Max => input,
            Self::Argmin | Self::Argmax => DType::I64,
            Self::Sum | Self::Cumsum if !matches!(input, DType::F32 | DType::F64) => DType::I64,
            _ => DType::F64,
        }
    }

    /// Validate the shape and the divisor before allocating a result.
    pub fn plan(self, source: &Layout, axis: usize, correction: i64) -> Result<Layout, Error> {
        let mut shape = source.shape().to_vec();
        let n = *shape.get(axis).ok_or(Error::Bounds)?;
        if n == 0 && !matches!(self, Self::Sum | Self::Cumsum) {
            return Err(Error::Empty);
        }
        if matches!(self, Self::Var | Self::Std)
            && usize::try_from(correction).map_or(true, |c| c >= n)
        {
            return Err(Error::Correction);
        }
        if self != Self::Cumsum {
            shape.remove(axis);
        }
        Layout::from_shape(self.dtype(source.dtype()), &shape)
    }
}
