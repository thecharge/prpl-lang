//! Plan shape changes and signed slices before accessing any values.
use super::{ArrayError as Error, Layout, Transfer};

fn inferred(dims: &[i64], count: usize) -> Result<Vec<usize>, Error> {
    let mut shape = Vec::with_capacity(dims.len());
    let mut missing = None;
    let mut product = 1_usize;
    for (i, &dim) in dims.iter().enumerate() {
        let n = match dim {
            -1 if missing.is_none() => {
                missing = Some(i);
                1
            }
            n if n >= 0 => usize::try_from(n).map_err(|_| Error::Overflow)?,
            _ => return Err(Error::Shape),
        };
        product = product.checked_mul(n).ok_or(Error::Overflow)?;
        shape.push(n);
    }
    if let Some(i) = missing {
        if product == 0 || !count.is_multiple_of(product) {
            return Err(Error::Shape);
        }
        shape[i] = count / product;
    }
    Ok(shape)
}

impl Layout {
    fn contiguous(&self) -> bool {
        if self.count() == 0 {
            return true;
        }
        let mut step = self.dtype().bytes();
        for (&n, &stride) in self.shape().iter().zip(self.strides()).rev() {
            if n > 1 && stride != step {
                return false;
            }
            step *= i64::try_from(n).expect("validated nonempty layout");
        }
        true
    }

    /// Compute the target descriptor. A copy reads the source in logical row order.
    pub fn reshape(&self, dims: &[i64]) -> Result<(Self, Transfer), Error> {
        let shape = inferred(dims, self.count())?;
        let dense = Self::dense(self.dtype(), self.count(), &shape)?;
        if !self.contiguous() {
            return Ok((dense, Transfer::Copied));
        }
        let shared = self.view(self.offset(), &shape, dense.strides())?;
        Ok((shared, Transfer::Shared))
    }

    /// Select absolute positions in a half-open interval. Minus one is the
    /// exclusive boundary before the first position for a descending range.
    pub fn slice(&self, axis: usize, start: i64, end: i64, step: i64) -> Result<Self, Error> {
        let mut shape = self.shape().to_vec();
        let mut strides = self.strides().to_vec();
        let dim = *shape.get(axis).ok_or(Error::Bounds)?;
        let len = i64::try_from(dim).map_err(|_| Error::Overflow)?;
        let low = if step < 0 { -1 } else { 0 };
        let valid = low..=len + low;
        if step == 0 || !valid.contains(&start) || !valid.contains(&end) {
            return Err(Error::Bounds);
        }
        let amount = if (end > start) == (step > 0) {
            end.abs_diff(start).div_ceil(step.unsigned_abs())
        } else {
            0
        };
        shape[axis] = usize::try_from(amount).map_err(|_| Error::Overflow)?;
        let stride = strides[axis];
        strides[axis] = stride.checked_mul(step).ok_or(Error::Overflow)?;
        let offset = if amount == 0 || self.count() == 0 {
            self.offset()
        } else {
            // The start lies inside an already validated nonempty view.
            self.offset() + stride * start
        };
        self.view(offset, &shape, &strides)
    }

    /// Resolve a signed logical position, with negative indices relative to the end.
    pub fn take_index(&self, position: i64) -> Result<usize, Error> {
        let count = i64::try_from(self.count()).map_err(|_| Error::Overflow)?;
        let logical = if position < 0 {
            count + position
        } else {
            position
        };
        let flat = usize::try_from(logical).map_err(|_| Error::Bounds)?;
        self.flat_index(flat).ok_or(Error::Bounds)
    }
}
