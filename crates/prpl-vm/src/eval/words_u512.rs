//! Zero-`unsafe` 512-bit unsigned/two's-complement arithmetic for the PRPL VM.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::needless_range_loop
)]
use std::cmp::Ordering;
use std::fmt;

/// Little-endian 512-bit word (`8 × u64`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct U512(pub [u64; 8]);

impl U512 {
    pub const ZERO: Self = Self([0; 8]);
    pub const ONE: Self = Self([1, 0, 0, 0, 0, 0, 0, 0]);
    pub const MAX: Self = Self([u64::MAX; 8]);

    pub const fn from_u64(v: u64) -> Self {
        Self([v, 0, 0, 0, 0, 0, 0, 0])
    }

    pub const fn from_i64(v: i64) -> Self {
        let fill = if v < 0 { u64::MAX } else { 0 };
        Self([v.cast_unsigned(), fill, fill, fill, fill, fill, fill, fill])
    }

    pub const fn is_zero(self) -> bool {
        (self.0[0]
            | self.0[1]
            | self.0[2]
            | self.0[3]
            | self.0[4]
            | self.0[5]
            | self.0[6]
            | self.0[7])
            == 0
    }

    pub const fn is_neg_signed(self) -> bool {
        (self.0[7] >> 63) != 0
    }

    pub const fn bitnot(self) -> Self {
        Self([
            !self.0[0], !self.0[1], !self.0[2], !self.0[3], !self.0[4], !self.0[5], !self.0[6],
            !self.0[7],
        ])
    }

    pub const fn bitand(self, rhs: Self) -> Self {
        Self([
            self.0[0] & rhs.0[0],
            self.0[1] & rhs.0[1],
            self.0[2] & rhs.0[2],
            self.0[3] & rhs.0[3],
            self.0[4] & rhs.0[4],
            self.0[5] & rhs.0[5],
            self.0[6] & rhs.0[6],
            self.0[7] & rhs.0[7],
        ])
    }

    pub const fn bitor(self, rhs: Self) -> Self {
        Self([
            self.0[0] | rhs.0[0],
            self.0[1] | rhs.0[1],
            self.0[2] | rhs.0[2],
            self.0[3] | rhs.0[3],
            self.0[4] | rhs.0[4],
            self.0[5] | rhs.0[5],
            self.0[6] | rhs.0[6],
            self.0[7] | rhs.0[7],
        ])
    }

    pub const fn bitxor(self, rhs: Self) -> Self {
        Self([
            self.0[0] ^ rhs.0[0],
            self.0[1] ^ rhs.0[1],
            self.0[2] ^ rhs.0[2],
            self.0[3] ^ rhs.0[3],
            self.0[4] ^ rhs.0[4],
            self.0[5] ^ rhs.0[5],
            self.0[6] ^ rhs.0[6],
            self.0[7] ^ rhs.0[7],
        ])
    }

    pub fn shl(self, n: u32) -> Self {
        if n >= 512 {
            return Self::ZERO;
        }
        let word_shift = (n / 64) as usize;
        let bit_shift = n % 64;
        let mut out = [0u64; 8];
        for i in word_shift..8 {
            let mut val = self.0[i - word_shift] << bit_shift;
            if bit_shift > 0 && i > word_shift {
                val |= self.0[i - word_shift - 1] >> (64 - bit_shift);
            }
            out[i] = val;
        }
        Self(out)
    }

    pub fn shr_logical(self, n: u32) -> Self {
        if n >= 512 {
            return Self::ZERO;
        }
        let word_shift = (n / 64) as usize;
        let bit_shift = n % 64;
        let mut out = [0u64; 8];
        for i in 0..(8 - word_shift) {
            let mut val = self.0[i + word_shift] >> bit_shift;
            if bit_shift > 0 && i + word_shift + 1 < 8 {
                val |= self.0[i + word_shift + 1] << (64 - bit_shift);
            }
            out[i] = val;
        }
        Self(out)
    }

    pub fn shr_arith(self, n: u32) -> Self {
        if !self.is_neg_signed() {
            return self.shr_logical(n);
        }
        if n >= 512 {
            return Self::MAX;
        }
        let fill = Self::MAX.shl(512 - n);
        self.shr_logical(n).bitor(fill)
    }

    pub fn wrapping_add(self, rhs: Self) -> (Self, bool) {
        let mut out = [0u64; 8];
        let mut carry = 0u128;
        for i in 0..8 {
            let sum = u128::from(self.0[i]) + u128::from(rhs.0[i]) + carry;
            out[i] = sum as u64;
            carry = sum >> 64;
        }
        (Self(out), carry != 0)
    }

    pub fn wrapping_neg(self) -> Self {
        self.bitnot().wrapping_add(Self::ONE).0
    }

    pub fn wrapping_sub(self, rhs: Self) -> (Self, bool) {
        let mut out = [0u64; 8];
        let mut borrow = 0i128;
        for i in 0..8 {
            let diff = i128::from(self.0[i]) - i128::from(rhs.0[i]) - borrow;
            if diff < 0 {
                out[i] = (diff + (1i128 << 64)) as u64;
                borrow = 1;
            } else {
                out[i] = diff as u64;
                borrow = 0;
            }
        }
        (Self(out), borrow != 0)
    }

    pub fn checked_add_unsigned(self, rhs: Self) -> Option<Self> {
        let (res, carry) = self.wrapping_add(rhs);
        (!carry).then_some(res)
    }

    pub fn checked_sub_unsigned(self, rhs: Self) -> Option<Self> {
        let (res, borrow) = self.wrapping_sub(rhs);
        (!borrow).then_some(res)
    }

    pub fn checked_add_signed(self, rhs: Self) -> Option<Self> {
        let (res, _) = self.wrapping_add(rhs);
        let sa = self.is_neg_signed();
        let sb = rhs.is_neg_signed();
        let sr = res.is_neg_signed();
        (sa != sb || sa == sr).then_some(res)
    }

    pub fn checked_sub_signed(self, rhs: Self) -> Option<Self> {
        let (res, _) = self.wrapping_sub(rhs);
        let sa = self.is_neg_signed();
        let sb = rhs.is_neg_signed();
        let sr = res.is_neg_signed();
        (sa == sb || sa == sr).then_some(res)
    }

    pub fn checked_mul_unsigned(self, rhs: Self) -> Option<Self> {
        let mut out = [0u64; 8];
        for i in 0..8 {
            if self.0[i] == 0 {
                continue;
            }
            let mut carry = 0u128;
            for j in 0..8 {
                let prod = u128::from(self.0[i]) * u128::from(rhs.0[j]);
                if i + j >= 8 {
                    if prod != 0 {
                        return None;
                    }
                    continue;
                }
                let acc = prod + u128::from(out[i + j]) + carry;
                out[i + j] = acc as u64;
                carry = acc >> 64;
            }
            if carry != 0 {
                return None;
            }
        }
        Some(Self(out))
    }

    pub fn div_rem_unsigned(self, rhs: Self) -> Option<(Self, Self)> {
        if rhs.is_zero() {
            return None;
        }
        let mut q = Self::ZERO;
        let mut r = Self::ZERO;
        for bit in (0..512u32).rev() {
            r = r.shl(1);
            let w = (bit / 64) as usize;
            let b = bit % 64;
            r.0[0] |= (self.0[w] >> b) & 1;
            if r.cmp_unsigned(rhs) != Ordering::Less {
                r = r.wrapping_sub(rhs).0;
                q.0[w] |= 1u64 << b;
            }
        }
        Some((q, r))
    }

    pub fn checked_mul_signed(self, rhs: Self) -> Option<Self> {
        let neg = self.is_neg_signed() != rhs.is_neg_signed();
        let a = if self.is_neg_signed() {
            self.wrapping_neg()
        } else {
            self
        };
        let b = if rhs.is_neg_signed() {
            rhs.wrapping_neg()
        } else {
            rhs
        };
        let mag = a.checked_mul_unsigned(b)?;
        if mag.is_zero() {
            return Some(Self::ZERO);
        }
        let res = if neg { mag.wrapping_neg() } else { mag };
        (res.is_neg_signed() == neg).then_some(res)
    }

    pub fn checked_div_signed(self, rhs: Self) -> Option<Self> {
        if rhs.is_zero() {
            return None;
        }
        let neg = self.is_neg_signed() != rhs.is_neg_signed();
        let a = if self.is_neg_signed() {
            self.wrapping_neg()
        } else {
            self
        };
        let b = if rhs.is_neg_signed() {
            rhs.wrapping_neg()
        } else {
            rhs
        };
        let (q, _) = a.div_rem_unsigned(b)?;
        if q.is_zero() {
            return Some(Self::ZERO);
        }
        let res = if neg { q.wrapping_neg() } else { q };
        (res.is_neg_signed() == neg).then_some(res)
    }

    pub fn rem_signed(self, rhs: Self) -> Option<Self> {
        if rhs.is_zero() {
            return None;
        }
        let neg = self.is_neg_signed();
        let a = if neg { self.wrapping_neg() } else { self };
        let b = if rhs.is_neg_signed() {
            rhs.wrapping_neg()
        } else {
            rhs
        };
        let (_, r) = a.div_rem_unsigned(b)?;
        Some(if neg && !r.is_zero() {
            r.wrapping_neg()
        } else {
            r
        })
    }

    pub fn checked_pow(self, mut exp: u32, signed: bool) -> Option<Self> {
        let mut base = self;
        let mut acc = Self::ONE;
        while exp > 0 {
            if exp & 1 != 0 {
                acc = if signed {
                    acc.checked_mul_signed(base)?
                } else {
                    acc.checked_mul_unsigned(base)?
                };
            }
            exp >>= 1;
            if exp > 0 {
                base = if signed {
                    base.checked_mul_signed(base)?
                } else {
                    base.checked_mul_unsigned(base)?
                };
            }
        }
        Some(acc)
    }

    pub fn cmp_unsigned(self, rhs: Self) -> Ordering {
        for i in (0..8).rev() {
            match self.0[i].cmp(&rhs.0[i]) {
                Ordering::Equal => {}
                ord => return ord,
            }
        }
        Ordering::Equal
    }

    pub fn to_u64(self) -> Option<u64> {
        (self.0[1..].iter().all(|&w| w == 0)).then_some(self.0[0])
    }

    pub fn to_i64(self) -> Option<i64> {
        let v = self.0[0].cast_signed();
        let expected = if v < 0 { u64::MAX } else { 0 };
        (self.0[1..].iter().all(|&w| w == expected)).then_some(v)
    }

    pub fn fmt_decimal(self, signed: bool, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let neg = signed && self.is_neg_signed();
        let mut v = if neg { self.wrapping_neg() } else { self };
        if v.is_zero() {
            return out.write_str("0");
        }
        let mut digits = Vec::with_capacity(160);
        while !v.is_zero() {
            let mut rem = 0u128;
            for i in (0..8).rev() {
                let cur = (rem << 64) | u128::from(v.0[i]);
                v.0[i] = (cur / 10) as u64;
                rem = cur % 10;
            }
            digits.push(b'0' + rem as u8);
        }
        if neg {
            digits.push(b'-');
        }
        digits.reverse();
        let s = std::str::from_utf8(&digits).unwrap_or("0");
        out.write_str(s)
    }
}

#[cfg(test)]
mod tests {
    use super::U512;
    use std::cmp::Ordering;
    use std::fmt;

    const I512_MAX: U512 = U512([
        u64::MAX,
        u64::MAX,
        u64::MAX,
        u64::MAX,
        u64::MAX,
        u64::MAX,
        u64::MAX,
        i64::MAX as u64,
    ]);
    const I512_MIN: U512 = U512([0, 0, 0, 0, 0, 0, 0, 1u64 << 63]);

    struct Dec(U512, bool);

    impl fmt::Display for Dec {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.0.fmt_decimal(self.1, f)
        }
    }

    #[test]
    fn shl_handles_boundaries_word_shifts_and_bit_carries() {
        assert_eq!(U512::MAX.shl(512), U512::ZERO);
        assert_eq!(U512::MAX.shl(513), U512::ZERO);
        assert_eq!(U512::ONE.shl(511), I512_MIN);
        assert_eq!(U512::from_u64(0x1234).shl(0), U512::from_u64(0x1234));
        let v = U512([
            0xF000_0000_0000_0001,
            0x0000_0000_0000_000A,
            0x5,
            0,
            0,
            0,
            0,
            0,
        ]);
        assert_eq!(
            v.shl(64),
            U512([0, 0xF000_0000_0000_0001, 0xA, 0x5, 0, 0, 0, 0])
        );
        assert_eq!(v.shl(68), U512([0, 0x10, 0xAF, 0x50, 0, 0, 0, 0]));
        assert_eq!(
            U512([1u64 << 63, 0, 0, 0, 0, 0, 0, 0]).shl(65),
            U512([0, 0, 1, 0, 0, 0, 0, 0])
        );
    }

    #[test]
    fn shr_logical_handles_boundaries_word_shifts_and_bit_borrows() {
        assert_eq!(U512::MAX.shr_logical(512), U512::ZERO);
        assert_eq!(U512::MAX.shr_logical(513), U512::ZERO);
        assert_eq!(U512::MAX.shr_logical(511), U512::ONE);
        let v = U512([
            0x5,
            0x0000_0000_0000_00A0,
            0x0000_0000_0000_000F,
            0,
            0,
            0,
            0,
            0xF0,
        ]);
        assert_eq!(v.shr_logical(64), U512([0xA0, 0xF, 0, 0, 0, 0, 0xF0, 0]));
        assert_eq!(
            v.shr_logical(68),
            U512([0xF000_0000_0000_000A, 0, 0, 0, 0, 0, 0xF, 0])
        );
    }

    #[test]
    fn shr_arith_handles_signed_positive_negative_and_large_counts() {
        assert_eq!(U512::from_u64(64).shr_arith(2), U512::from_u64(16));
        assert_eq!(U512::from_i64(-16).shr_arith(2), U512::from_i64(-4));
        assert_eq!(U512::from_i64(-16).shr_arith(512), U512::MAX);
        assert_eq!(U512::from_i64(-16).shr_arith(513), U512::MAX);
        assert_eq!(I512_MIN.shr_arith(511), U512::MAX);
        assert_eq!(
            I512_MIN.shr_arith(1),
            U512([0, 0, 0, 0, 0, 0, 0, 0xC000_0000_0000_0000])
        );
    }

    #[test]
    fn wrapping_add_neg_and_sub_propagate_carry_and_borrow() {
        let a = U512([u64::MAX, 1, 0, 0, 0, 0, 0, 0]);
        let b = U512([2, 3, 0, 0, 0, 0, 0, 0]);
        assert_eq!(a.wrapping_add(b), (U512([1, 5, 0, 0, 0, 0, 0, 0]), false));
        assert_eq!(U512::MAX.wrapping_add(U512::ONE), (U512::ZERO, true));
        assert_eq!(U512::ONE.wrapping_neg(), U512::MAX);
        assert_eq!(U512::from_i64(42).wrapping_neg(), U512::from_i64(-42));

        let c = U512([0, 2, 5, 0, 0, 0, 0, 0]);
        let d = U512([1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            c.wrapping_sub(d),
            (U512([u64::MAX, 1, 5, 0, 0, 0, 0, 0]), false)
        );
        assert_eq!(
            U512::from_u64(5).wrapping_sub(U512::from_u64(5)),
            (U512::ZERO, false)
        );
        assert_eq!(U512::ZERO.wrapping_sub(U512::ONE), (U512::MAX, true));
    }

    #[test]
    fn checked_add_and_sub_unsigned_and_signed_cover_overflows() {
        assert_eq!(
            U512::from_u64(3).checked_add_unsigned(U512::from_u64(4)),
            Some(U512::from_u64(7))
        );
        assert_eq!(U512::MAX.checked_add_unsigned(U512::ONE), None);
        assert_eq!(
            U512::from_u64(7).checked_sub_unsigned(U512::from_u64(4)),
            Some(U512::from_u64(3))
        );
        assert_eq!(U512::ZERO.checked_sub_unsigned(U512::ONE), None);

        assert_eq!(
            U512::from_i64(5).checked_add_signed(U512::from_i64(-10)),
            Some(U512::from_i64(-5))
        );
        assert_eq!(
            U512::from_i64(5).checked_add_signed(U512::from_i64(3)),
            Some(U512::from_i64(8))
        );
        assert_eq!(I512_MAX.checked_add_signed(U512::ONE), None);
        assert_eq!(I512_MIN.checked_add_signed(U512::from_i64(-1)), None);

        assert_eq!(
            U512::from_i64(3).checked_sub_signed(U512::from_i64(10)),
            Some(U512::from_i64(-7))
        );
        assert_eq!(
            U512::from_i64(5).checked_sub_signed(U512::from_i64(-3)),
            Some(U512::from_i64(8))
        );
        assert_eq!(I512_MAX.checked_sub_signed(U512::from_i64(-1)), None);
        assert_eq!(I512_MIN.checked_sub_signed(U512::ONE), None);
    }

    #[test]
    fn checked_mul_unsigned_handles_multiword_and_overflow() {
        assert_eq!(
            U512::from_u64(6).checked_mul_unsigned(U512::from_u64(7)),
            Some(U512::from_u64(42))
        );
        let a = U512([u64::MAX, 2, 0, 0, 0, 0, 0, 0]);
        let b = U512([u64::MAX, 3, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            a.checked_mul_unsigned(b),
            Some(U512([1, u64::MAX - 6, 11, 0, 0, 0, 0, 0]))
        );
        let mid = U512([0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(
            mid.checked_mul_unsigned(U512::from_u64(2)),
            Some(U512([0, 0, 0, 0, 2, 0, 0, 0]))
        );
        assert_eq!(mid.checked_mul_unsigned(mid), None);
        assert_eq!(I512_MIN.checked_mul_unsigned(U512::from_u64(2)), None);
    }

    #[test]
    fn div_rem_unsigned_handles_zero_and_multiword() {
        assert_eq!(U512::from_u64(10).div_rem_unsigned(U512::ZERO), None);
        assert_eq!(
            U512::from_u64(100).div_rem_unsigned(U512::from_u64(7)),
            Some((U512::from_u64(14), U512::from_u64(2)))
        );
        let big = U512([5, 3, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            big.div_rem_unsigned(U512::from_u64(2)),
            Some((U512([(1u64 << 63) + 2, 1, 0, 0, 0, 0, 0, 0]), U512::ONE))
        );
    }

    #[test]
    fn signed_mul_covers_all_signs_and_overflows() {
        assert_eq!(
            U512::from_i64(6).checked_mul_signed(U512::from_i64(7)),
            Some(U512::from_i64(42))
        );
        assert_eq!(
            U512::from_i64(6).checked_mul_signed(U512::from_i64(-7)),
            Some(U512::from_i64(-42))
        );
        assert_eq!(
            U512::from_i64(-6).checked_mul_signed(U512::from_i64(7)),
            Some(U512::from_i64(-42))
        );
        assert_eq!(
            U512::from_i64(-6).checked_mul_signed(U512::from_i64(-7)),
            Some(U512::from_i64(42))
        );
        assert_eq!(
            U512::from_i64(-5).checked_mul_signed(U512::ZERO),
            Some(U512::ZERO)
        );
        assert_eq!(I512_MIN.checked_mul_signed(U512::from_i64(-1)), None);
        let mid = U512([0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(mid.checked_mul_signed(mid), None);
    }

    #[test]
    fn signed_div_and_rem_cover_all_signs_and_edge_cases() {
        assert_eq!(U512::from_i64(20).checked_div_signed(U512::ZERO), None);
        assert_eq!(
            U512::from_i64(20).checked_div_signed(U512::from_i64(6)),
            Some(U512::from_i64(3))
        );
        assert_eq!(
            U512::from_i64(20).checked_div_signed(U512::from_i64(-6)),
            Some(U512::from_i64(-3))
        );
        assert_eq!(
            U512::from_i64(-20).checked_div_signed(U512::from_i64(6)),
            Some(U512::from_i64(-3))
        );
        assert_eq!(
            U512::from_i64(-20).checked_div_signed(U512::from_i64(-6)),
            Some(U512::from_i64(3))
        );
        assert_eq!(
            U512::from_i64(-2).checked_div_signed(U512::from_i64(5)),
            Some(U512::ZERO)
        );
        assert_eq!(I512_MIN.checked_div_signed(U512::from_i64(-1)), None);

        assert_eq!(U512::from_i64(20).rem_signed(U512::ZERO), None);
        assert_eq!(
            U512::from_i64(20).rem_signed(U512::from_i64(6)),
            Some(U512::from_i64(2))
        );
        assert_eq!(
            U512::from_i64(20).rem_signed(U512::from_i64(-6)),
            Some(U512::from_i64(2))
        );
        assert_eq!(
            U512::from_i64(-20).rem_signed(U512::from_i64(6)),
            Some(U512::from_i64(-2))
        );
        assert_eq!(
            U512::from_i64(-20).rem_signed(U512::from_i64(-6)),
            Some(U512::from_i64(-2))
        );
        assert_eq!(
            U512::from_i64(-18).rem_signed(U512::from_i64(6)),
            Some(U512::ZERO)
        );
    }

    #[test]
    fn checked_pow_covers_signed_unsigned_and_overflow_paths() {
        assert_eq!(U512::from_u64(9).checked_pow(0, false), Some(U512::ONE));
        assert_eq!(I512_MAX.checked_pow(1, true), Some(I512_MAX));
        assert_eq!(U512::MAX.checked_pow(1, false), Some(U512::MAX));
        assert_eq!(
            U512::from_i64(-3).checked_pow(5, true),
            Some(U512::from_i64(-243))
        );
        assert_eq!(
            U512::from_u64(3).checked_pow(5, false),
            Some(U512::from_u64(243))
        );
        let b200 = U512::ONE.shl(200);
        assert_eq!(b200.checked_pow(3, true), None);
        assert_eq!(b200.checked_pow(3, false), None);
        let b300 = U512::ONE.shl(300);
        assert_eq!(b300.checked_pow(2, true), None);
        assert_eq!(b300.checked_pow(2, false), None);
    }

    #[test]
    fn comparisons_and_conversions_work() {
        let lo = U512([10, 1, 0, 0, 0, 0, 0, 0]);
        let hi = U512([1, 2, 0, 0, 0, 0, 0, 0]);
        assert_eq!(lo.cmp_unsigned(hi), Ordering::Less);
        assert_eq!(hi.cmp_unsigned(lo), Ordering::Greater);
        assert_eq!(lo.cmp_unsigned(lo), Ordering::Equal);

        assert_eq!(U512::from_u64(42).to_u64(), Some(42));
        assert_eq!(U512([42, 1, 0, 0, 0, 0, 0, 0]).to_u64(), None);

        assert_eq!(U512::from_i64(0).to_i64(), Some(0));
        assert_eq!(U512::from_i64(42).to_i64(), Some(42));
        assert_eq!(U512::from_i64(-42).to_i64(), Some(-42));
        assert_eq!(U512([42, 1, 0, 0, 0, 0, 0, 0]).to_i64(), None);
        assert_eq!(
            U512([
                (-42i64).cast_unsigned(),
                0,
                u64::MAX,
                u64::MAX,
                u64::MAX,
                u64::MAX,
                u64::MAX,
                u64::MAX,
            ])
            .to_i64(),
            None
        );
    }

    #[test]
    fn decimal_formatting_covers_zero_signed_and_multiword() {
        assert_eq!(format!("{}", Dec(U512::ZERO, false)), "0");
        assert_eq!(format!("{}", Dec(U512::ZERO, true)), "0");
        assert_eq!(format!("{}", Dec(U512::from_u64(12345), false)), "12345");
        assert_eq!(format!("{}", Dec(U512::from_i64(-12345), true)), "-12345");
        assert_eq!(
            format!("{}", Dec(U512([0, 1, 0, 0, 0, 0, 0, 0]), false)),
            "18446744073709551616"
        );
        assert_eq!(
            format!("{}", Dec(U512::MAX, false)),
            "13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084095"
        );
    }
}
