//! Preserve explicit shape information on the binding that owns it.
use prpl_stdlib_meta::array::DType;
use prpl_syntax::ast::{ArrayDim, FnDecl, TypeExpr};

/// Shape metadata at an invocation boundary. Keep ordinary signatures empty.
#[derive(Debug, Clone, Default)]
pub struct ArraySignature {
    /// Only typed parameters need an entry.
    pub params: Vec<(usize, Box<PirArray>)>,
    /// Layout of the successful result.
    pub result: Option<Box<PirArray>>,
}

impl ArraySignature {
    pub(crate) fn lower(fd: &FnDecl, space: MemorySpace) -> Self {
        let params = fd
            .params
            .iter()
            .enumerate()
            .filter_map(|(idx, p)| {
                PirArray::lower(&p.ty, p.is_mut, p.line, space).map(|layout| (idx, layout))
            })
            .collect();
        let result = fd
            .ret
            .as_ref()
            .filter(|ret| !ret.is_yield)
            .and_then(|ret| PirArray::lower(&ret.ok_ty, false, fd.line, space));
        Self { params, result }
    }
}

/// Address space for the owner. A host list cannot double as a device pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemorySpace {
    /// CPU address space.
    Host,
    /// Per-invocation device storage.
    Device,
}

/// Contract of a typed array declaration before storage selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PirArray {
    /// Source location of the declaration.
    pub line: usize,
    /// Logical scalar type, absent for non-numerical elements.
    pub dtype: Option<DType>,
    /// Extents in source order, preserving symbol identities.
    pub shape: Vec<ArrayDim>,
    /// Required byte strides on dense materialization. A nested list is not a flat pointer.
    pub dense_strides: Option<Vec<Option<i64>>>,
    /// Location of the original allocation.
    pub space: MemorySpace,
    /// Whether this binding permits writes.
    pub mutable: bool,
}

impl PirArray {
    pub(crate) fn lower(
        ty: &TypeExpr,
        mutable: bool,
        line: usize,
        space: MemorySpace,
    ) -> Option<Box<Self>> {
        let TypeExpr::Array { elem, dims } = ty else {
            return None;
        };
        let dtype = match elem.as_ref() {
            TypeExpr::Named { path, .. } => path.last().and_then(|name| DType::from_name(name)),
            _ => None,
        };
        let axes: Vec<_> = dims
            .iter()
            .map(|dim| match dim {
                ArrayDim::Fixed(n) => i64::try_from(*n).ok(),
                ArrayDim::Named(_) => None,
            })
            .collect();
        Some(Box::new(Self {
            line,
            dtype,
            shape: dims.clone(),
            mutable,
            space,
            dense_strides: dtype.and_then(|kind| kind.strides(&axes)),
        }))
    }
}
