//! Non-coercing scalar limits at typed boundaries.
use crate::ast::TypeExpr;
use crate::record_contract::Entry;

/// Measure the declared scalar only after verifying its runtime kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Scalar {
    /// Checked signed integer.
    Int,
    /// Finite floating-point value.
    Float,
    /// Length in Unicode scalar values.
    Text,
}

impl Scalar {
    /// Select a check for a resolved scalar refinement.
    #[must_use]
    pub fn from_limits(ty: &TypeExpr) -> Option<Self> {
        let TypeExpr::Limits { base, .. } = ty else {
            return None;
        };
        let TypeExpr::Named { path, args } = base.as_ref() else {
            return None;
        };
        let [name] = path.as_slice() else {
            return None;
        };
        if !args.is_empty() {
            return None;
        }
        match name.as_str() {
            "int" => Some(Self::Int),
            "float" => Some(Self::Float),
            "text" => Some(Self::Text),
            _ => None,
        }
    }

    /// The runtime tag accepted for this limit.
    #[must_use]
    pub const fn entry(self) -> Entry {
        match self {
            Self::Int => Entry::Int,
            Self::Float => Entry::Float,
            Self::Text => Entry::Text,
        }
    }
}
