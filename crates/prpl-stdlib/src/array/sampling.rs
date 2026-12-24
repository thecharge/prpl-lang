//! Stateless sampling for simulations. No shared cursor or worker-specific state.
use super::ArrayError;

/// The low-level stream uses the seed's entire bit pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stream(u64);

impl Stream {
    /// Start a stream with a signed PRPL seed.
    pub const fn new(seed: i64) -> Self {
        Self(seed.cast_unsigned())
    }

    /// The 64-bit state at index zero already includes the Weyl increment.
    const fn mixed(self, index: u64) -> u64 {
        let delta = index.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0.wrapping_add(delta);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    /// Unsigned 32-bit result, representable as a PRPL int.
    pub const fn word(self, index: u64) -> u32 {
        (self.mixed(index) >> 32) as u32
    }

    /// Uniform binary64 in the half-open interval from zero to one.
    pub fn uniform(self, index: u64) -> f64 {
        // Only the most significant 53 bits survive the shift.
        #[allow(clippy::cast_precision_loss)]
        let bits = (self.mixed(index) >> 11) as f64;
        bits * (1.0 / 9_007_199_254_740_992.0)
    }

    /// One standard normal using an independent Box-Muller pair per index.
    pub fn normal(self, index: u64) -> f64 {
        let even = index.wrapping_mul(2);
        let u = self.uniform(even);
        let v = self.uniform(even.wrapping_add(1));
        libm::sqrt(-2.0 * libm::log(1.0 - u)) * libm::cos(std::f64::consts::TAU * v)
    }

    /// Reject invalid stream windows before calculating storage or evaluating samples.
    pub fn window(start: i64, count: i64) -> Result<std::ops::Range<u64>, ArrayError> {
        if start < 0 || count < 0 {
            return Err(ArrayError::Bounds);
        }
        let end = start.checked_add(count).ok_or(ArrayError::Overflow)?;
        Ok(start.cast_unsigned()..end.cast_unsigned())
    }
}
