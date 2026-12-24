//! Preserve the domain of a generated input before the general value type
//! drops its range, storage width, alias or optionality.

use super::{LowerCtx, numeric_bound};
use crate::PirBound;
use prpl_constants::types::{BOOL, F64, FLOAT, I64, INT, U64, UINT64};
use prpl_syntax::ast::{ArrayDim, Expr, LimitBound, TypeExpr};
use prpl_syntax::bitwise::IntFormat;

/// A source `any()` with its declared domain, if representable.
#[derive(Clone, Debug)]
pub struct PirInput {
    /// Location for a type that cannot be represented.
    pub line: usize,
    /// Absent domains must produce an unknown result.
    pub domain: Option<Domain>,
}

/// Finite shape of a symbolic input.
#[derive(Clone, Debug)]
pub enum Domain {
    /// A primitive value with its actual input width.
    Scalar(Scalar),
    /// Both endpoints apply in addition to the primitive's representable range.
    Limited(Scalar, Option<PirBound>, Option<PirBound>),
    /// Fixed-length array of scalars.
    Array(Box<Self>, usize),
    /// All required fields, in declaration order.
    Record(Vec<(String, Self)>),
}

/// Primitive input representation. Narrow integers are extended to PRPL
/// integers when read, exactly as they are in the evaluator.
#[derive(Clone, Copy, Debug)]
pub enum Scalar {
    /// Plain PRPL integer.
    Int,
    /// An explicitly sized signed or unsigned integer below 64 bits.
    Narrow(IntFormat),
    /// Unsigned 64-bit integer.
    Unsigned,
    /// Full binary64 floating-point input.
    Float,
    /// Truth value.
    Bool,
}

impl LowerCtx<'_> {
    pub(super) fn generated_input(
        &self,
        value: &Expr,
        ann: Option<&TypeExpr>,
    ) -> Option<Box<PirInput>> {
        let Expr::Call { callee, args, line } = value else {
            return None;
        };
        if !args.is_empty() || !matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "any")
        {
            return None;
        }
        let domain = match ann {
            None => Some(Domain::Scalar(Scalar::Int)),
            Some(ty) => self.input_domain(ty, 0, &mut 4096),
        };
        Some(Box::new(PirInput {
            line: *line,
            domain,
        }))
    }

    fn input_domain(&self, ty: &TypeExpr, depth: usize, remaining: &mut usize) -> Option<Domain> {
        // Bound both type expansion (including recursive aliases) and scalarization.
        if depth > 32 {
            return None;
        }
        *remaining = remaining.checked_sub(1)?;
        match ty {
            TypeExpr::Named { path, args } if path.len() == 1 && args.is_empty() => {
                self.named_input(ty, &path[0], depth, remaining)
            }
            TypeExpr::Limits { base, lo, hi, .. } => self
                .input_domain(base, depth + 1, remaining)?
                .limited(lo.as_ref(), hi.as_ref()),
            TypeExpr::Array { elem, dims } => self
                .input_domain(elem, depth + 1, remaining)?
                .fixed_array(dims, remaining),
            TypeExpr::Record(fields) => {
                let mut out = Vec::new();
                for f in fields {
                    if f.optional {
                        return None;
                    }
                    out.push((
                        f.name.clone(),
                        self.input_domain(&f.ty, depth + 1, remaining)?,
                    ));
                }
                Some(Domain::Record(out))
            }
            _ => None,
        }
    }

    fn named_input(
        &self,
        ty: &TypeExpr,
        name: &str,
        depth: usize,
        remaining: &mut usize,
    ) -> Option<Domain> {
        let kind = match name {
            INT | I64 => Scalar::Int,
            FLOAT | F64 => Scalar::Float,
            U64 | UINT64 => Scalar::Unsigned,
            BOOL => Scalar::Bool,
            _ => {
                if let Some(bits) = IntFormat::declared(ty, |_| None) {
                    if bits.needs_word() {
                        // The solver represents integer inputs with at most 64 bits.
                        // Never prove a claim by silently truncating the domain.
                        return None;
                    }
                    Scalar::Narrow(bits)
                } else {
                    let decl = self.declarations.get(name)?;
                    if !decl.tparams.is_empty() {
                        return None;
                    }
                    return self.input_domain(&decl.ty, depth + 1, remaining);
                }
            }
        };
        Some(Domain::Scalar(kind))
    }
}

impl Domain {
    fn limited(self, lo: Option<&LimitBound>, hi: Option<&LimitBound>) -> Option<Self> {
        let Self::Scalar(kind) = self else {
            return None;
        };
        if matches!(kind, Scalar::Unsigned | Scalar::Bool) {
            return None;
        }
        let lo = match lo {
            Some(b) => Some(numeric_bound(b)?),
            None => None,
        };
        let hi = match hi {
            Some(b) => Some(numeric_bound(b)?),
            None => None,
        };
        Some(Self::Limited(kind, lo, hi))
    }

    fn fixed_array(self, dims: &[ArrayDim], remaining: &mut usize) -> Option<Self> {
        let [ArrayDim::Fixed(n)] = dims else {
            return None;
        };
        if !matches!(self, Self::Scalar(_) | Self::Limited(..)) {
            return None;
        }
        *remaining = remaining.checked_sub(*n)?;
        Some(Self::Array(Box::new(self), *n))
    }
}
