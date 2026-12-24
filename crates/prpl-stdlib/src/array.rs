//! Scalar domains and byte strides for native numerical arrays.
use prpl_constants::types;

mod elementwise;
mod layout;
mod npy;
mod reduction;
mod sampling;
mod selection;
mod sequence;
mod storage;
pub use elementwise::{ElementOp, exact_float};
pub use layout::{ArrayError, Layout};
pub use npy::Npy;
pub use reduction::Reduction;
pub use sampling::Stream;
pub use sequence::{IntegerRange, Linspace};
pub use storage::{Array, Element, Transfer, WriteView};

/// Maximum rank of public hosted numerical descriptors.
pub const MAX_RANK: usize = 8;

macro_rules! methods {
    ($(($name:ident, $arity:literal, $signature:literal, $help:literal)),* $(,)?) => {
        /// Numerical operations supported by the hosted backends.
        pub const NAMES: &[&str] = &[$(stringify!($name)),*];
        pub(crate) const MEMBERS: &[crate::catalog::StdMemberSpec] = &[
            $(crate::catalog::std_m(stringify!($name), concat!("array.", stringify!($name), $signature), $help)),*
        ];
        /// Number of operands, before execution.
        pub fn arity(method: &str) -> Option<usize> {
            match method {
                $(stringify!($name) => Some($arity),)*
                _ => None,
            }
        }
    };
}

methods! {
    (quantize_sq8, 3, "(values: float[], low: float, high: float): int[]", "Map a floating vector to signed codes from -127 to 127. Round half steps upward."),
    (save, 1, "(a: record): int[]", "Encode a numeric array as NPY 1.0 bytes in row order, without opening a file."),
    (load, 1, "(bytes: int[]): record", "Read a numeric NPY 1.0 byte list in row order. Object arrays are rejected."),
    (sum, 2, "(a: record, axis: int): record", "Sum an axis using checked integers or the fixed floating reduction tree."),
    (mean, 2, "(a: record, axis: int): record", "Compute the binary64 arithmetic mean along one axis."),
    (var, 3, "(a: record, axis: int, correction: int): record", "Compute variance with divisor length minus correction."),
    (std, 3, "(a: record, axis: int, correction: int): record", "Compute standard deviation with divisor length minus correction."),
    (min, 2, "(a: record, axis: int): record", "Select the smallest value along one nonempty axis."),
    (max, 2, "(a: record, axis: int): record", "Select the largest value along one nonempty axis."),
    (argmin, 2, "(a: record, axis: int): record", "Return the first minimum position along an axis."),
    (argmax, 2, "(a: record, axis: int): record", "Return the first maximum position along an axis."),
    (cumsum, 2, "(a: record, axis: int): record", "Accumulate successive totals along one axis and keep the original shape."),
    (quantile, 3, "(a: record, q: float, axis: int): record", "Interpolate a quantile from zero to one along a nonempty axis."),
    (sort, 2, "(a: record, axis: int): record", "Sort each lane in ascending order, preserving ties and placing NaNs last."),
    (argsort, 2, "(a: record, axis: int): record", "Return stable ascending positions along one axis."),
    (unique, 1, "(a: record): record", "Return sorted distinct values and counts from all elements."),
    (dot, 2, "(a: record, b: record): record", "Multiply two matching vectors and sum the products."),
    (matmul, 2, "(a: record, b: record): record", "Multiply the last two axes and broadcast the leading axes."),
    (where, 3, "(flags: bool[], yes: T, no: T): record", "Select between matching numeric branches using a trailing boolean vector."),
    (concatenate, 3, "(a: record, b: record, axis: int): record", "Join arrays along one existing axis. All other lengths must agree."),
    (stack, 3, "(a: record, b: record, axis: int): record", "Join two equal shapes on a new axis of length two."),
    (add, 2, "(a: T, b: T): record", "Add matching arrays or a scalar with trailing-axis broadcasting."),
    (subtract, 2, "(a: T, b: T): record", "Subtract the second operand from the first without integer wrap."),
    (multiply, 2, "(a: T, b: T): record", "Multiply element pairs after expanding singleton axes."),
    (divide, 2, "(a: T, b: T): record", "Divide into binary64. Reject zero divisors and inexact integer conversions."),
    (power, 2, "(a: T, b: T): record", "Raise each base to its exponent. Integer exponents must be nonnegative."),
    (abs, 1, "(a: record): record", "Take magnitudes without signed overflow."),
    (sqrt, 1, "(a: record): record", "Take square roots. Negative inputs yield NaN."),
    (sin, 1, "(a: record): record", "Take the sine of each value in radians."),
    (cos, 1, "(a: record): record", "Take the cosine of each value in radians."),
    (exp, 1, "(a: record): record", "Raise e to each value. Overflow yields positive infinity."),
    (log, 1, "(a: record): record", "Take natural logarithms. Zero yields negative infinity."),
    (clip, 3, "(a: record, low: T, high: T): record", "Clamp elements within inclusive bounds. Reject reversed bounds."),
    (isnan, 1, "(a: record): bool[]", "Identify NaNs in logical order. Integer elements always return false."),
    (isfinite, 1, "(a: record): bool[]", "Identify finite values in logical order. Integer elements always return true."),
    (astype, 2, "(a: record, dtype: text): record", "Copy into an explicit width without losing precision. Keep integer and float families separate."),
    (ones, 2, "(shape: int[], dtype: text): record", "Fill a dense array with ones of the requested type."),
    (full, 3, "(shape: int[], value: T, dtype: text): record", "Check value against the requested type before allocating a filled array."),
    (zeros_like, 1, "(a: record): record", "Return a dense array of zeros with the original shape and dtype."),
    (zeros, 1, "(shape: int[]): record", "Create a floating array of positive zeros. Empty axes retain their dimensions."),
    (arange, 3, "(start: int, stop: int, step: int): record", "Generate integers up to the exclusive stop. Use a negative step to descend."),
    (linspace, 4, "(start: float, stop: float, count: int, endpoint: bool): record", "Space count values evenly. Include the stop when endpoint is true and count exceeds one."),
    (meshgrid, 3, "(x: record, y: record, order: text): record", "Share two vectors as coordinate grids. Use xy for rows of y and ij for rows of x."),
    (diag, 2, "(a: record, offset: int): record", "Place a vector on a diagonal. A positive offset shifts the start to the right."),
    (eye, 2, "(rows: int, columns: int): record", "Build a rectangular floating matrix with ones on its main diagonal."),
    (default_rng, 1, "(seed: int): record", "Start a reproducible simulation stream. Each sample has an independent index."),
    (words, 3, "(rng: record, start: int, count: int): int[]", "Return unsigned 32-bit samples from the specified stream window."),
    (uniform, 3, "(rng: record, start: int, count: int): float[]", "Sample from zero inclusive to one exclusive."),
    (normal, 3, "(rng: record, start: int, count: int): float[]", "Generate standard normal samples from independent uniform pairs."),
    (array, 1, "(values: T[]): record", "Copy one numeric vector or rectangular matrix. Inspect shape and byte strides on the result."),
    (asarray, 1, "(a: record): record", "Share a compatible array without copying its input elements."),
    (view, 4, "(a: record, offset: int, shape: int[], strides: int[]): record", "Borrow from the original allocation using byte offsets and signed byte strides."),
    (transpose, 1, "(a: record): record", "Exchange matrix rows and columns without moving the data."),
    (reverse, 2, "(a: record, axis: int): record", "Reverse one zero-based axis using a negative stride."),
    (reshape, 2, "(a: record, shape: int[]): record", "Change shape in row order. Use -1 to infer one length. Check transfer for copies."),
    (ravel, 1, "(a: record): record", "Read a flat vector in row order, sharing contiguous storage."),
    (slice, 5, "(a: record, axis: int, start: int, stop: int, step: int): record", "Share a half-open range. Use stop -1 to include index zero when stepping backwards."),
    (take, 2, "(a: record, indices: int[]): record", "Copy flat positions in request order. Negative positions count from the end."),
    (mask, 2, "(a: record, flags: bool[]): record", "Copy elements selected by one boolean per flat position."),
    (broadcast_to, 2, "(a: record, shape: int[]): record", "Repeat singleton axes as a read-only view."),
    (values, 1, "(a: record): T[]", "Copy the selected logical elements to a flat list in row order."),
    (assign, 2, "(a: record, values: T[]): record", "Return an updated copy after checking that all destinations are disjoint."),
}

/// Logical element type. Storage can be dense or a checked nested PRPL list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DType {
    /// Logical value.
    Bool,
    /// Signed 8-bit integer.
    I8,
    /// Signed 16-bit integer.
    I16,
    /// Signed 32-bit integer.
    I32,
    /// Signed 64-bit integer.
    I64,
    /// Unsigned 8-bit integer.
    U8,
    /// Unsigned 16-bit integer.
    U16,
    /// Unsigned 32-bit integer.
    U32,
    /// Unsigned 64-bit integer.
    U64,
    /// IEEE binary32.
    F32,
    /// IEEE binary64.
    F64,
    /// Two binary32 components.
    C64,
    /// Two binary64 components.
    C128,
}

impl DType {
    /// Resolve a scalar annotation without erasing its width.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            types::BOOL => Self::Bool,
            types::I8 => Self::I8,
            types::I16 => Self::I16,
            types::I32 => Self::I32,
            types::I64 | types::INT => Self::I64,
            types::U8 => Self::U8,
            types::U16 => Self::U16,
            types::U32 => Self::U32,
            types::U64 | types::UINT64 => Self::U64,
            types::F32 => Self::F32,
            types::F64 | types::FLOAT => Self::F64,
            _ => return None,
        })
    }

    /// Byte distance between adjacent elements in a packed row.
    pub const fn bytes(self) -> i64 {
        match self {
            Self::Bool | Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::I64 | Self::U64 | Self::F64 | Self::C64 => 8,
            Self::C128 => 16,
        }
    }

    /// Strides for an explicit dense conversion. Unknown extents defer the
    /// preceding stride until runtime. A zero extent forces the product to zero.
    pub fn strides(self, axes: &[Option<i64>]) -> Option<Vec<Option<i64>>> {
        let mut stride = Some(self.bytes());
        let mut result = Vec::with_capacity(axes.len());
        for &extent in axes.iter().rev() {
            result.push(stride);
            stride = match (stride, extent) {
                (_, Some(n)) if n < 0 => return None,
                (_, Some(0)) | (Some(0), _) => Some(0),
                (Some(step), Some(n)) => Some(step.checked_mul(n)?),
                _ => None,
            };
        }
        result.reverse();
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::DType;

    #[test]
    fn dtype_strides_cover_dense_zero_unknown_negative_and_overflow() {
        assert_eq!(
            DType::F32.strides(&[Some(2), Some(3), Some(4)]),
            Some(vec![Some(48), Some(16), Some(4)])
        );
        assert_eq!(DType::F32.strides(&[Some(2), Some(-1)]), None);
        assert_eq!(DType::I64.strides(&[Some(-3)]), None);
        assert_eq!(
            DType::F32.strides(&[Some(2), Some(0), Some(4)]),
            Some(vec![Some(0), Some(16), Some(4)])
        );
        assert_eq!(
            DType::F32.strides(&[Some(2), None, Some(4)]),
            Some(vec![None, Some(16), Some(4)])
        );
        assert_eq!(DType::F64.strides(&[Some(i64::MAX), Some(2)]), None);
    }

    #[test]
    fn dtype_bytes_and_names_match_contract() {
        assert_eq!(DType::from_name("bool").map(DType::bytes), Some(1));
        assert_eq!(DType::from_name("i16").map(DType::bytes), Some(2));
        assert_eq!(DType::from_name("f32").map(DType::bytes), Some(4));
        assert_eq!(DType::from_name("f64").map(DType::bytes), Some(8));
        assert_eq!(DType::C128.bytes(), 16);
        assert_eq!(DType::from_name("unknown"), None);
    }
}
