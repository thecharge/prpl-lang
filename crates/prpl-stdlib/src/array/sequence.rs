//! Checked, allocation-free scalar generators for one-dimensional arrays.
use super::ArrayError as Error;

/// A half-open integer progression. The mathematical distance can exceed i64.
pub struct IntegerRange {
    next: i64,
    step: i64,
    remaining: usize,
}

impl IntegerRange {
    /// Reject a zero step and any byte count that cannot fit a signed offset.
    pub fn new(start: i64, end: i64, step: i64) -> Result<Self, Error> {
        if step == 0 {
            return Err(Error::Parameters);
        }
        let count = if (end > start) == (step > 0) {
            start.abs_diff(end).div_ceil(step.unsigned_abs())
        } else {
            0
        };
        if count > i64::MAX.cast_unsigned() / 8 {
            return Err(Error::Overflow);
        }
        Ok(Self {
            next: start,
            step,
            remaining: usize::try_from(count).map_err(|_| Error::Overflow)?,
        })
    }
}

impl Iterator for IntegerRange {
    type Item = i64;
    fn next(&mut self) -> Option<i64> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        let item = self.next;
        if self.remaining > 0 {
            // The next point is strictly inside the representable interval.
            self.next += self.step;
        }
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for IntegerRange {}

/// A finite interval with an explicit endpoint convention.
pub struct Linspace {
    start: f64,
    end: f64,
    intervals: usize,
    positions: std::ops::Range<usize>,
}

impl Linspace {
    /// Validate both endpoints even for an empty result.
    pub fn new(start: f64, end: f64, count: i64, endpoint: bool) -> Result<Self, Error> {
        if !start.is_finite() || !end.is_finite() || count < 0 {
            return Err(Error::Parameters);
        }
        if count > i64::MAX / 8 {
            return Err(Error::Overflow);
        }
        let n = usize::try_from(count).map_err(|_| Error::Overflow)?;
        Ok(Self {
            start,
            end,
            intervals: n.saturating_sub(usize::from(endpoint)),
            positions: 0..n,
        })
    }
}

impl Iterator for Linspace {
    type Item = f64;
    fn next(&mut self) -> Option<f64> {
        let i = self.positions.next()?;
        if i == 0 {
            return Some(self.start);
        }
        if i == self.intervals {
            return Some(self.end);
        }
        // Positions are converted to binary64 under the interpolation error contract.
        #[allow(clippy::cast_precision_loss)]
        let t = i as f64 / self.intervals as f64;
        if self.start.is_sign_negative() == self.end.is_sign_negative() {
            Some(self.start + (self.end - self.start) * t)
        } else {
            Some(self.start * (1.0 - t) + self.end * t)
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.positions.size_hint()
    }
}

impl ExactSizeIterator for Linspace {}
