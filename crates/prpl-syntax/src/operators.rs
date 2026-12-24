//! Operator families used by both type checking and evaluation.
use crate::ast::{AssignOp, BinOp};

impl AssignOp {
    /// Map a compound assignment operator to its binary operator (`+=` → `+`).
    pub const fn binary(self) -> Option<BinOp> {
        match self {
            AssignOp::Set => None,
            AssignOp::Add => Some(BinOp::Add),
            AssignOp::Sub => Some(BinOp::Sub),
            AssignOp::Mul => Some(BinOp::Mul),
            AssignOp::Div => Some(BinOp::Div),
        }
    }
}

impl BinOp {
    /// Apply these operators to corresponding elements when either operand has axes.
    #[must_use]
    pub const fn is_arithmetic(self) -> bool {
        matches!(
            self,
            Self::Add | Self::Sub | Self::Mul | Self::Div | Self::Rem | Self::Pow
        )
    }

    /// Relational and equality operators produce a single boolean.
    #[must_use]
    pub const fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge
        )
    }
}
