//! Signed byte addressing. All construction paths prove the reachable interval.
use super::DType;

/// The caller maps failures to a source diagnostic before evaluating a kernel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArrayError {
    /// The shape does not describe the given data or stride count.
    Shape,
    /// An offset, stride or size cannot fit the host index.
    Overflow,
    /// A byte address is not on an element boundary.
    Alignment,
    /// A reachable element falls outside the owner.
    Bounds,
    /// No proof of disjoint write positions.
    Overlap,
    /// Could not reserve the requested result.
    Capacity,
    /// Element types do not match the input descriptor.
    Element,
    /// Invalid scalar parameters for a sequence or grid.
    Parameters,
    /// Converting this value would change its representation.
    Range,
    /// An integer result exceeded the destination range.
    Arithmetic,
    /// Integer powers need nonnegative exponents.
    Exponent,
    /// A divisor was positive or negative zero.
    Zero,
    /// The selected axis has no result for this operation.
    Empty,
    /// A variance correction would invalidate its divisor.
    Correction,
    /// Non-numeric, malformed or unsupported NPY data.
    Npy,
    /// Quantile probability outside the closed unit interval.
    Probability,
    /// Quantization needs a finite, nonempty interval and representable scale.
    Quantization,
}

/// A layout validated against an immutable allocation size, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    dtype: DType,
    bytes: i64,
    offset: i64,
    shape: Vec<usize>,
    strides: Vec<i64>,
    count: usize,
}

fn signed(n: usize) -> Result<i64, ArrayError> {
    i64::try_from(n).map_err(|_| ArrayError::Overflow)
}

fn count(shape: &[usize]) -> Result<usize, ArrayError> {
    if shape.contains(&0) {
        return Ok(0);
    }
    shape.iter().try_fold(1_usize, |n, &axis| {
        n.checked_mul(axis).ok_or(ArrayError::Overflow)
    })
}

impl Layout {
    /// Allocate a dense result from the shape alone.
    pub fn from_shape(dtype: DType, shape: &[usize]) -> Result<Self, ArrayError> {
        Self::dense(dtype, count(shape)?, shape)
    }

    /// Validate dense storage and derive row-order byte strides.
    pub fn dense(dtype: DType, elements: usize, shape: &[usize]) -> Result<Self, ArrayError> {
        if count(shape)? != elements {
            return Err(ArrayError::Shape);
        }
        let mut step = dtype.bytes();
        let mut strides = Vec::with_capacity(shape.len());
        for &n in shape.iter().rev() {
            strides.push(step);
            step = step.checked_mul(signed(n)?).ok_or(ArrayError::Overflow)?;
        }
        strides.reverse();
        Self::checked(dtype, elements, 0, shape, &strides)
    }

    /// Validate a caller-provided descriptor before using the underlying memory.
    pub fn checked(
        dtype: DType,
        elements: usize,
        offset: i64,
        shape: &[usize],
        strides: &[i64],
    ) -> Result<Self, ArrayError> {
        if shape.len() != strides.len() {
            return Err(ArrayError::Shape);
        }
        let width = dtype.bytes();
        let bytes = signed(elements)?
            .checked_mul(width)
            .ok_or(ArrayError::Overflow)?;
        if offset < 0 || offset > bytes {
            return Err(ArrayError::Bounds);
        }
        let count = count(shape)?;
        signed(count)?
            .checked_mul(width)
            .ok_or(ArrayError::Overflow)?;
        validate_axes(shape, strides, width)?;
        if count > 0 {
            let (lo, hi) = interval(shape, strides, offset)?;
            if lo < 0 || hi > bytes - width {
                return Err(ArrayError::Bounds);
            }
        }
        if offset % width != 0 {
            return Err(ArrayError::Alignment);
        }
        Ok(Self {
            dtype,
            bytes,
            offset,
            shape: shape.to_vec(),
            strides: strides.to_vec(),
            count,
        })
    }

    /// Scalar representation of each addressed element.
    pub const fn dtype(&self) -> DType {
        self.dtype
    }

    /// Original byte capacity of the data.
    pub const fn bytes(&self) -> i64 {
        self.bytes
    }

    /// First logical element, relative to the allocation base.
    pub const fn offset(&self) -> i64 {
        self.offset
    }

    /// Extents in logical axis order.
    pub fn shape(&self) -> &[usize] {
        &self.shape
    }

    /// Signed byte distances in logical axis order.
    pub fn strides(&self) -> &[i64] {
        &self.strides
    }

    /// Number of logical elements, including repetitions.
    pub const fn count(&self) -> usize {
        self.count
    }

    /// Map one logical coordinate to an element index within the owner.
    pub fn index(&self, indices: &[usize]) -> Result<usize, ArrayError> {
        if indices.len() != self.shape.len() {
            return Err(ArrayError::Shape);
        }
        let mut address = self.offset;
        for ((&i, &extent), &step) in indices.iter().zip(&self.shape).zip(&self.strides) {
            if i >= extent {
                return Err(ArrayError::Bounds);
            }
            // Every partial sum lies between the extrema checked at construction.
            address += signed(i)? * step;
        }
        usize::try_from(address / self.dtype.bytes()).map_err(|_| ArrayError::Bounds)
    }

    /// Map a flat logical position in row order without allocating indices.
    pub fn flat_index(&self, mut i: usize) -> Option<usize> {
        if i >= self.count {
            return None;
        }
        let mut address = self.offset;
        for (&n, &step) in self.shape.iter().zip(&self.strides).rev() {
            address += i64::try_from(i % n).ok()? * step;
            i /= n;
        }
        usize::try_from(address / self.dtype.bytes()).ok()
    }

    pub(super) fn view(
        &self,
        offset: i64,
        shape: &[usize],
        strides: &[i64],
    ) -> Result<Self, ArrayError> {
        let n =
            usize::try_from(self.bytes / self.dtype.bytes()).map_err(|_| ArrayError::Overflow)?;
        Self::checked(self.dtype, n, offset, shape, strides)
    }

    /// Exchange two axes without moving any element.
    pub fn transpose(&self, a: usize, b: usize) -> Result<Self, ArrayError> {
        let mut shape = self.shape().to_vec();
        let mut strides = self.strides().to_vec();
        if a >= shape.len() || b >= shape.len() {
            return Err(ArrayError::Bounds);
        }
        shape.swap(a, b);
        strides.swap(a, b);
        self.view(self.offset(), &shape, &strides)
    }

    /// Traverse an axis in reverse order, including empty axes.
    pub fn reverse(&self, axis: usize) -> Result<Self, ArrayError> {
        let mut strides = self.strides().to_vec();
        let step = strides.get_mut(axis).ok_or(ArrayError::Bounds)?;
        let mut offset = self.offset();
        if self.count() > 0 {
            let last = i64::try_from(self.shape()[axis] - 1).map_err(|_| ArrayError::Overflow)?;
            offset += last * *step;
        }
        *step = -*step;
        self.view(offset, self.shape(), &strides)
    }

    /// Align trailing axes. A repeated address has a zero stride.
    pub fn broadcast_to(&self, shape: &[usize]) -> Result<Self, ArrayError> {
        let current = self.shape();
        let prefix = shape
            .len()
            .checked_sub(current.len())
            .ok_or(ArrayError::Shape)?;
        let mut strides = vec![0; shape.len()];
        for (i, &n) in current.iter().enumerate() {
            if n == shape[prefix + i] {
                strides[prefix + i] = self.strides()[i];
            } else if n != 1 {
                return Err(ArrayError::Shape);
            }
        }
        self.view(self.offset(), shape, &strides)
    }

    /// Each axis must skip the complete span occupied by all faster axes.
    /// This suffices for disjointness and can reject irregular injective layouts.
    pub fn unique(&self) -> Result<(), ArrayError> {
        if self.count == 0 {
            return Ok(());
        }
        let mut axes: Vec<_> = self
            .strides
            .iter()
            .zip(&self.shape)
            .filter(|&(_, &extent)| extent > 1)
            .map(|(&step, &extent)| (step.abs(), extent))
            .collect();
        axes.sort_unstable();
        let mut occupied = self.dtype.bytes();
        for (step, extent) in axes {
            if step < occupied {
                return Err(ArrayError::Overlap);
            }
            occupied += step * signed(extent - 1)?;
        }
        Ok(())
    }
}

fn validate_axes(shape: &[usize], strides: &[i64], width: i64) -> Result<(), ArrayError> {
    for (&axis, &stride) in shape.iter().zip(strides) {
        signed(axis)?;
        if stride == i64::MIN {
            return Err(ArrayError::Overflow);
        }
        if stride % width != 0 {
            return Err(ArrayError::Alignment);
        }
    }
    Ok(())
}

fn interval(shape: &[usize], strides: &[i64], start: i64) -> Result<(i64, i64), ArrayError> {
    let (mut lo, mut hi) = (start, start);
    for (&extent, &stride) in shape.iter().zip(strides) {
        let span = signed(extent - 1)?
            .checked_mul(stride)
            .ok_or(ArrayError::Overflow)?;
        let end = if span < 0 { &mut lo } else { &mut hi };
        *end = end.checked_add(span).ok_or(ArrayError::Overflow)?;
    }
    Ok((lo, hi))
}
