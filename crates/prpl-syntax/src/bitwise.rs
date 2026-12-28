//! Integer operators. Keep angle tokens separate for nested generic types.
use crate::SyntaxKind as K;
use crate::ast::{BinOp, Expr, FnDecl, IndexItem, TypeDecl, TypeExpr, UnaryOp};
use crate::parser::Parser;
use serde::{Deserialize, Serialize};

/// Declared left-operand widths, including the target-dependent index types.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Width {
    /// Eight bits.
    Byte,
    /// Sixteen bits.
    Half,
    /// Thirty-two bits.
    Word,
    /// Sixty-four bits.
    Double,
    /// One hundred and twenty-eight bits.
    Quad,
    /// Two hundred and fifty-six bits.
    Oct,
    /// Five hundred and twelve bits.
    Hex,
    /// The destination machine's pointer width.
    Pointer,
}

impl Width {
    /// Maximum legal shift distance.
    pub const fn limit(self) -> i64 {
        match self {
            Self::Byte => 7,
            Self::Half => 15,
            Self::Word => 31,
            Self::Double => 63,
            Self::Quad => 127,
            Self::Oct => 255,
            Self::Hex => 511,
            Self::Pointer => usize::BITS as i64 - 1,
        }
    }
}

/// The declared integer width and signedness, independent of the stored value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct IntFormat {
    /// Count constraint.
    pub width: Width,
    /// Sign-extend the stored pattern when read.
    pub signed: bool,
}

impl IntFormat {
    /// Bounds expressible with two signed PRPL integers for the small formats.
    #[must_use]
    pub const fn narrow_bounds(self) -> Option<(i64, i64)> {
        if self.needs_word() {
            return None;
        }
        let sign_bit = 1_i64 << self.width.limit();
        Some(if self.signed {
            (-sign_bit, sign_bit - 1)
        } else {
            (0, 2 * sign_bit - 1)
        })
    }

    /// True if the ordinary signed integer representation cannot contain the domain.
    pub const fn needs_word(self) -> bool {
        matches!(
            self.width,
            Width::Double | Width::Quad | Width::Oct | Width::Hex | Width::Pointer
        )
    }

    /// Resolve a scalar name. Plain int and i64 use the signed fast path.
    pub fn named(name: &str) -> Option<Self> {
        use prpl_constants::types::{
            I8, I16, I32, I128, I256, I512, ISIZE, U8, U16, U32, U64, U128, U256, U512, USIZE,
        };
        let width = match name {
            I8 | U8 => Width::Byte,
            I16 | U16 => Width::Half,
            I32 | U32 => Width::Word,
            U64 => Width::Double,
            I128 | U128 => Width::Quad,
            I256 | U256 => Width::Oct,
            I512 | U512 => Width::Hex,
            ISIZE | USIZE => Width::Pointer,
            _ => return None,
        };
        Some(Self {
            width,
            signed: matches!(name, I8 | I16 | I32 | I128 | I256 | I512 | ISIZE),
        })
    }

    /// The parser stores a prefixed 64-bit bit pattern in an i64. In a
    /// context that can hold it use its magnitude, never a computed negative.
    pub fn magnitude(self, expr: &Expr) -> Option<u64> {
        let Expr::Int {
            value,
            unsigned_pattern: true,
            unit: None,
            ..
        } = expr
        else {
            return None;
        };
        self.needs_word().then(|| value.cast_unsigned())
    }

    /// Canonical PRPL scalar type name for diagnostics.
    pub const fn type_name(self) -> &'static str {
        use prpl_constants::types;
        let (signed, unsigned) = match self.width {
            Width::Byte => (types::I8, types::U8),
            Width::Half => (types::I16, types::U16),
            Width::Word => (types::I32, types::U32),
            Width::Double => (types::I64, types::U64),
            Width::Quad => (types::I128, types::U128),
            Width::Oct => (types::I256, types::U256),
            Width::Hex => (types::I512, types::U512),
            Width::Pointer => (types::ISIZE, types::USIZE),
        };
        if self.signed { signed } else { unsigned }
    }

    /// Extract `(limbs, negative, line)` from a wide integer literal or unary negation of one.
    pub fn wide_literal(expr: &Expr) -> Option<([u64; 8], bool, usize)> {
        match expr {
            Expr::WideInt {
                limbs,
                unit: None,
                line,
            } => Some((*limbs, false, *line)),
            Expr::Unary {
                op: UnaryOp::Neg,
                expr,
                line,
            } => match expr.as_ref() {
                Expr::WideInt {
                    limbs, unit: None, ..
                } => Some((*limbs, true, *line)),
                _ => None,
            },
            _ => None,
        }
    }

    /// True if `(limbs, negative)` fits within this fixed-width integer format.
    #[must_use]
    pub fn fits_wide(self, limbs: [u64; 8], negative: bool) -> bool {
        if limbs == [0; 8] {
            return true;
        }
        if !self.signed && negative {
            return false;
        }
        let bits = u32::try_from(self.width.limit() + 1).unwrap_or(64);
        let max_bits = if self.signed { bits - 1 } else { bits };
        let high_zero = bits_clear_above(limbs, max_bits);
        high_zero || (self.signed && negative && is_exact_power_of_two(limbs, max_bits))
    }

    /// Resolve simple declared aliases without treating arbitrary ranges as bit widths.
    pub fn declared<'a>(
        mut ty: &'a TypeExpr,
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
    ) -> Option<Self> {
        let mut seen = std::collections::BTreeSet::new();
        loop {
            match ty {
                TypeExpr::Named { path, args } if path.len() == 1 && args.is_empty() => {
                    let name = path[0].as_str();
                    if let Some(format) = Self::named(name) {
                        return Some(format);
                    }
                    let decl = lookup(name)?;
                    if !decl.tparams.is_empty() || !seen.insert(name) {
                        return None;
                    }
                    ty = &decl.ty;
                }
                TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => ty = base,
                _ => return None,
            }
        }
    }

    /// Only plain scalar results carry a width across a call.
    pub fn result<'a>(
        function: &'a FnDecl,
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
    ) -> Option<Self> {
        let ret = function.ret.as_ref()?;
        if ret.is_yield || ret.err_ty.is_some() {
            return None;
        }
        Self::declared(&ret.ok_ty, lookup)
    }

    /// Follow the left operand through an uninterrupted chain of bit operations.
    pub fn operand<'a>(
        mut expr: &'a Expr,
        variable: impl Fn(&str, Projection<'_>) -> Option<Self>,
        result: impl Fn(&str) -> Option<Self>,
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
    ) -> Option<Self> {
        loop {
            match expr {
                Expr::Ident { name, .. } => return variable(name, Projection::Value),
                Expr::Call { callee, .. } => return result(identifier(callee)?),
                Expr::Field { value, field, .. } => {
                    return variable(identifier(value)?, Projection::Field(field));
                }
                Expr::Index { value, indices, .. }
                    if indices.iter().all(|i| matches!(i, IndexItem::Single(_))) =>
                {
                    return variable(identifier(value)?, Projection::Element(indices.len()));
                }
                Expr::As { ty, .. } => return Self::declared(ty, lookup),
                Expr::Binary { op, left, .. }
                    if matches!(op, BinOp::Bit(_)) || (op.is_arithmetic() && *op != BinOp::Div) =>
                {
                    expr = left;
                }
                Expr::Unary {
                    op: UnaryOp::Complement | UnaryOp::Neg,
                    expr: inner,
                    ..
                } => expr = inner,
                _ => return None,
            }
        }
    }

    /// Interpret the low bits with the declared sign.
    pub fn normalize(self, value: i64) -> i64 {
        if self.width.limit() >= 63 {
            return value;
        }
        let distance = 63 - self.width.limit();
        if self.signed {
            (value << distance) >> distance
        } else {
            value & (i64::MAX >> (distance - 1))
        }
    }

    /// Count validation and right-shift semantics for the normalized operand.
    pub const fn operator(self, op: BitOp) -> BitOp {
        match op {
            BitOp::Shl => BitOp::LimitedLeft(self.width),
            BitOp::Shr if self.signed => BitOp::LimitedRight(self.width),
            BitOp::Shr | BitOp::Ushr => BitOp::LimitedLogical(self.width),
            other => other,
        }
    }
}

fn identifier(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Ident { name, .. } => Some(name),
        _ => None,
    }
}

/// Read a binding directly or select one scalar from a typed container.
pub enum Projection<'a> {
    /// The binding itself.
    Value,
    /// One named record field.
    Field(&'a str),
    /// One scalar at a full set of indices.
    Element(usize),
}

/// Fixed-width binary integer operators.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum BitOp {
    /// Intersection of the set bits.
    And,
    /// Union of the set bits.
    Or,
    /// Bits set in exactly one operand.
    Xor,
    /// Discard high bits.
    Shl,
    /// Extend the sign bit.
    Shr,
    /// Fill with zero.
    Ushr,
    /// Left shift with the declared count bound in lowered code.
    LimitedLeft(Width),
    /// Sign-extending shift with the declared count bound.
    LimitedRight(Width),
    /// Zero-extending shift with the declared count bound.
    LimitedLogical(Width),
}

impl BitOp {
    /// A signed or unsigned count outside this inclusive limit faults.
    pub const fn limit(self) -> i64 {
        match self {
            Self::LimitedLeft(w) | Self::LimitedRight(w) | Self::LimitedLogical(w) => w.limit(),
            _ => 63,
        }
    }

    /// Reference the shared diagnostic for the declared count range.
    pub const fn count_message(self) -> &'static str {
        use prpl_diag::native;
        match self.limit() {
            7 => native::SHIFT_COUNT_8,
            15 => native::SHIFT_COUNT_16,
            31 => native::SHIFT_COUNT_32,
            127 => native::SHIFT_COUNT_128,
            255 => native::SHIFT_COUNT_256,
            511 => native::SHIFT_COUNT_512,
            _ => native::SHIFT_COUNT,
        }
    }

    /// Whether this operator validates its right operand as a shift count.
    pub const fn is_shift(self) -> bool {
        !matches!(self, Self::And | Self::Or | Self::Xor)
    }

    /// Return None for a count outside the signed int representation.
    pub fn apply(self, a: i64, b: i64) -> Option<i64> {
        match self {
            Self::And => Some(a & b),
            Self::Or => Some(a | b),
            Self::Xor => Some(a ^ b),
            _ if b > self.limit() => None,
            Self::Shl | Self::LimitedLeft(_) => a.checked_shl(b.try_into().ok()?),
            Self::Shr | Self::LimitedRight(_) => a.checked_shr(b.try_into().ok()?),
            Self::Ushr | Self::LimitedLogical(_) => a
                .cast_unsigned()
                .checked_shr(b.try_into().ok()?)
                .map(u64::cast_signed),
        }
    }
}

impl Parser<'_> {
    pub(super) fn parse_mask(&mut self) -> Expr {
        self.mask_level(BitOp::Or, |p| {
            p.mask_level(BitOp::Xor, |p| {
                p.mask_level(BitOp::And, Self::parse_equality)
            })
        })
    }

    fn mask_level(&mut self, op: BitOp, next: fn(&mut Self) -> Expr) -> Expr {
        let mut left = next(self);
        while self.mask_operator() == Some(op) {
            let line = self.bump().line;
            self.skip_blank_lines();
            left = binary(op, line, left, self.extend_expr(line, next));
        }
        left
    }

    fn mask_operator(&self) -> Option<BitOp> {
        match self.cur().kind {
            K::Pipe => Some(BitOp::Or),
            K::Amp => Some(BitOp::And),
            K::Ident if self.cur().text == "xor" => Some(BitOp::Xor),
            _ => None,
        }
    }

    pub(super) fn parse_shift(&mut self) -> Expr {
        let mut left = self.parse_additive();
        while let Some((op, length)) = self.shift_operator() {
            let line = self.cur().line;
            for _ in 0..length {
                self.bump();
            }
            self.skip_blank_lines();
            left = binary(op, line, left, self.extend_expr(line, Self::parse_additive));
        }
        left
    }

    fn shift_operator(&self) -> Option<(BitOp, usize)> {
        let k = self.cur().kind;
        let adjacent = |offset| {
            self.peek_kind(offset) == k
                && self.tokens[self.pos + offset].span.start == self.cur().span.start + offset
        };
        if !matches!(k, K::Lt | K::Gt) || !adjacent(1) {
            return None;
        }
        Some(if k == K::Lt {
            (BitOp::Shl, 2)
        } else if adjacent(2) {
            (BitOp::Ushr, 3)
        } else {
            (BitOp::Shr, 2)
        })
    }
}

fn binary(op: BitOp, line: usize, left: Expr, right: Expr) -> Expr {
    Expr::Binary {
        op: BinOp::Bit(op),
        left: Box::new(left),
        right: Box::new(right),
        line,
    }
}

fn bits_clear_above(limbs: [u64; 8], bit_index: u32) -> bool {
    if bit_index >= 512 {
        return true;
    }
    let word = (bit_index / 64) as usize;
    let rem = bit_index % 64;
    (limbs[word] >> rem) == 0 && limbs[word + 1..].iter().all(|&w| w == 0)
}

fn is_exact_power_of_two(limbs: [u64; 8], bit_index: u32) -> bool {
    if bit_index >= 512 {
        return false;
    }
    let word = (bit_index / 64) as usize;
    let mask = 1u64 << (bit_index % 64);
    limbs[word] == mask
        && limbs[..word].iter().all(|&w| w == 0)
        && limbs[word + 1..].iter().all(|&w| w == 0)
}
