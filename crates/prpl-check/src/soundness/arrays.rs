//! Shape constraints live for one call. Repeated dimensions must agree on every axis.
use super::SoundTy;
use super::types::{describe_sound_ty, is_type_compatible};
use crate::units::{ArrayShape, ShapeDim};
use prpl_diag::{Diagnostic, error_text, expressions};
use prpl_syntax::ast::{Expr, UnaryOp};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Dimensions {
    names: BTreeMap<String, ShapeDim>,
    guarded: bool,
}

impl Dimensions {
    pub(super) fn guarded_binding() -> Self {
        Self {
            guarded: true,
            ..Self::default()
        }
    }

    pub(super) fn rigid(expected: &SoundTy) -> Self {
        let mut dims = Self::default();
        if let SoundTy::Array(_, shape) = expected {
            let _ = dims.bind(&shape.dims, &shape.dims);
        }
        dims
    }

    fn bind(&mut self, expected: &[ShapeDim], actual: &[ShapeDim]) -> Result<(), String> {
        if actual.len() != expected.len() {
            return Err(format!(
                error_text!(array_rank),
                expected.len(),
                actual.len()
            ));
        }
        for (axis, (pattern, found)) in expected.iter().zip(actual).enumerate() {
            let required = match pattern {
                ShapeDim::Fixed(_) => pattern,
                ShapeDim::Named(name) if name == "_" => continue,
                ShapeDim::Named(name) => self
                    .names
                    .entry(name.clone())
                    .or_insert_with(|| found.clone()),
            };
            if required != found {
                return Err(format!(
                    error_text!(array_axis),
                    axis,
                    label(required),
                    label(found)
                ));
            }
        }
        Ok(())
    }

    pub(super) fn resolve(&self, ty: &mut SoundTy) {
        match ty {
            SoundTy::Array(_, shape) => {
                for dim in &mut shape.dims {
                    if let ShapeDim::Named(name) = dim
                        && let Some(bound) = self.names.get(name)
                    {
                        *dim = bound.clone();
                    }
                }
            }
            SoundTy::Result(inner, _) | SoundTy::Optional(inner) => self.resolve(inner),
            _ => {}
        }
    }

    fn constrain(
        &mut self,
        value: &Expr,
        actual: &SoundTy,
        (mutable, elem): (bool, &SoundTy),
        shape: &ArrayShape,
    ) -> Result<(), String> {
        let leaf = match actual {
            SoundTy::Array(leaf, dims) => {
                self.bind(&shape.dims, &dims.dims)?;
                leaf.as_ref()
            }
            SoundTy::List(_) => {
                match literal_dims(value)? {
                    Some(dims) => {
                        let visible = if dims.last() == Some(&ShapeDim::Fixed(0)) {
                            dims.len().min(shape.dims.len())
                        } else {
                            shape.dims.len()
                        };
                        self.bind(&shape.dims[..visible], &dims)?;
                    }
                    None if self.guarded => {}
                    None => return Err(error_text!(array_spread_length).to_owned()),
                }
                list_element(actual, shape.dims.len())
            }
            _ => return Ok(()),
        };
        if is_type_compatible(leaf, elem, mutable) || bounded_literal(value, elem) {
            return Ok(());
        }
        Err(format!(
            error_text!(array_element),
            describe_sound_ty(elem),
            describe_sound_ty(leaf)
        ))
    }

    pub(super) fn check(
        &mut self,
        value: &Expr,
        actual: &SoundTy,
        (mutable, expected): (bool, &SoundTy),
        file: &str,
        line: usize,
        diags: &mut Vec<Diagnostic>,
    ) -> bool {
        let SoundTy::Array(elem, shape) = expected else {
            return false;
        };
        if !matches!(actual, SoundTy::Array(..) | SoundTy::List(_)) {
            return false;
        }
        if let Err(why) = self.constrain(value, actual, (mutable, elem), shape) {
            let fixed_literal = self.guarded
                && shape.dims.iter().all(|d| matches!(d, ShapeDim::Fixed(_)))
                && matches!(literal_dims(value), Ok(Some(dims)) if dims != shape.dims);
            diags.push(if fixed_literal {
                prpl_diag::soundness::array_literal_shape(file, line)
            } else {
                expressions::static_array_shape(file, line, why)
            });
        }
        true
    }
}

fn label(dim: &ShapeDim) -> String {
    match dim {
        ShapeDim::Fixed(n) => n.to_string(),
        ShapeDim::Named(name) => name.clone(),
    }
}

fn list_element(mut ty: &SoundTy, rank: usize) -> &SoundTy {
    for _ in 0..rank {
        let SoundTy::List(element) = ty else { break };
        ty = element;
    }
    ty
}

pub(super) fn bounded_literal(expr: &Expr, elem: &SoundTy) -> bool {
    let SoundTy::Int(lo, hi) = elem else {
        return false;
    };
    let number = match expr {
        Expr::List { items, .. } => {
            return items.iter().all(|(_, item)| bounded_literal(item, elem));
        }
        Expr::Int {
            value, unit: None, ..
        } => *value,
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
            ..
        } => {
            let Expr::Int {
                value, unit: None, ..
            } = **expr
            else {
                return false;
            };
            let Some(number) = value.checked_neg() else {
                return false;
            };
            number
        }
        _ => return false,
    };
    lo.is_none_or(|n| number >= n) && hi.is_none_or(|n| number <= n)
}

fn literal_dims(value: &Expr) -> Result<Option<Vec<ShapeDim>>, String> {
    let Expr::List { items, .. } = value else {
        return Ok(None);
    };
    let mut dims = vec![ShapeDim::Fixed(0)];
    let mut length = 0;
    for (row, (spread, child)) in items.iter().enumerate() {
        let mut inner = literal_dims(child)?.unwrap_or_default();
        let width = if *spread {
            let Some(ShapeDim::Fixed(width)) = inner.first().cloned() else {
                return Ok(None);
            };
            inner.remove(0);
            width
        } else {
            1
        };
        if width == 0 {
            continue;
        }
        if length == 0 {
            dims.extend(inner);
        } else if inner != dims[1..] {
            return Err(format!(error_text!(array_ragged), row + 1));
        }
        length += width;
    }
    dims[0] = ShapeDim::Fixed(length);
    Ok(Some(dims))
}

/// A list carries a rank even when its extents cannot be determined.
/// An inline literal also provides extents without turning a list into a fixed array.
struct Operand<'a> {
    leaf: &'a SoundTy,
    rank: usize,
    known: Option<ArrayShape>,
    fixed: bool,
}

impl<'a> Operand<'a> {
    fn new((value, ty): (&Expr, &'a SoundTy)) -> Result<Self, String> {
        let mut rank = 0;
        let mut leaf = ty;
        while let SoundTy::List(elem) = leaf {
            rank += 1;
            leaf = elem;
        }
        let fixed = matches!(ty, SoundTy::Array(..));
        let known = if let SoundTy::Array(elem, shape) = leaf {
            leaf = elem;
            rank += shape.dims.len();
            fixed.then(|| shape.clone())
        } else if rank == 0 {
            Some(ArrayShape { dims: Vec::new() })
        } else {
            literal_dims(value)?
                .filter(|dims| dims.len() == rank)
                .map(|dims| ArrayShape { dims })
        };
        Ok(Self {
            leaf,
            rank,
            known,
            fixed,
        })
    }
}

/// Preserve a fixed result only when the shape follows from the operands.
/// In particular, do not infer a list binding's length from an earlier assignment.
pub(super) struct Broadcast<'a> {
    pub(super) left: &'a SoundTy,
    pub(super) right: &'a SoundTy,
    rank: usize,
    fixed: Option<ArrayShape>,
}

impl<'a> Broadcast<'a> {
    pub(super) fn pair(
        left: (&Expr, &'a SoundTy),
        right: (&Expr, &'a SoundTy),
    ) -> Result<Self, String> {
        let a = Operand::new(left)?;
        let b = Operand::new(right)?;
        let shape = a
            .known
            .zip(b.known)
            .map(|(x, y)| x.broadcast(&y))
            .transpose()?;
        Ok(Self {
            left: a.leaf,
            right: b.leaf,
            rank: a.rank.max(b.rank),
            fixed: shape.filter(|_| a.fixed || b.fixed),
        })
    }

    pub(super) fn result(self, element: SoundTy) -> SoundTy {
        if let Some(shape) = self.fixed {
            return SoundTy::Array(Box::new(element), shape);
        }
        (0..self.rank).fold(element, |ty, _| SoundTy::List(Box::new(ty)))
    }
}
