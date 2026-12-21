//! GPU compute kernel backend (`Task 11.5`, `Task 15.8`, `S-L3-5`, `S-L3-6`):
//! lowers verified `@gpu fn` kernels to executable binary SPIR-V 1.3 compute shaders
//! (`rspirv`, `spirv-val` + Mesa Lavapipe Vulkan validated) and PTX 8.0 compute kernels.
//!
//! Supported v1.0 GPU codegen subset:
//! - Elementwise affine `i64` kernels (`y[i] = x[i] * scale + bias`)
//! - Canonical flat-array `f32` SAXPY (`y[i] = a * x[i] + y[i]`)
//! - Flat-array `f32` elementwise binary kernels (`y[i] = y[i] (+|-|*) x[i]`)
//!
//! Unsupported `@gpu` bodies return explicit compile-time errors (zero silent fallbacks).
//! In v1.0.0-alpha.1, host-side `gpu.run` executes a deterministic CPU loop while
//! `prpl build --backend gpu` emits validated AOT SPIR-V, PTX, and WGSL shaders.

pub mod ptx;
pub mod spirv;
pub mod wgsl;

pub use ptx::{emit_ptx, emit_ptx_entry};
pub use spirv::{emit_spirv_bytes, emit_spirv_words, validate_spirv_words};
pub use wgsl::emit_wgsl;

use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt, pir_verify};
use prpl_syntax::ast::{AssignOp, BinOp};

/// Binary SPIR-V magic number (`0x0723_0203`).
pub const SPIRV_MAGIC: u32 = 0x0723_0203;
/// Binary SPIR-V 1.3 version word (universally supported by Vulkan 1.1+ & Lavapipe).
pub const SPIRV_VERSION_1_3: u32 = 0x0001_0300;

/// GPU backend adapter implementing [`BackendAdapter`].
#[derive(Debug, Default, Clone, Copy)]
pub struct GpuBackend;

impl BackendAdapter for GpuBackend {
    fn name(&self) -> &'static str {
        "gpu"
    }

    fn capabilities(&self) -> TargetCapabilities {
        TargetCapabilities::empty().with(TargetCap::Gpu)
    }

    fn emit(&self, module: &PirModule) -> Result<String, String> {
        pir_verify(module)?;
        let kernels = extract_gpu_kernels(module)?;
        let mut combined = String::from(".version 8.0\n.target sm_80\n.address_size 64\n\n");
        for (idx, kernel) in kernels.iter().enumerate() {
            if idx > 0 {
                combined.push('\n');
            }
            emit_ptx_entry(&mut combined, kernel)?;
        }
        Ok(combined)
    }
}

/// Supported elementwise binary operator for flat-array `f32` kernels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuBinOp {
    /// `y[i] + x[i]`
    Add,
    /// `y[i] - x[i]`
    Sub,
    /// `y[i] * x[i]`
    Mul,
}

/// Verified v1.0 GPU compute kernel computation pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuKernelKind {
    /// Elementwise affine integer kernel (`out[i] = in[i] * scale + bias`).
    AffineI64 {
        /// Multiplicative factor.
        scale: i64,
        /// Additive bias.
        bias: i64,
    },
    /// Canonical `f32` SAXPY kernel (`y[i] = a * x[i] + y[i]`).
    SaxpyF32,
    /// Flat-array elementwise `f32` binary update (`y[i] = y[i] <op> x[i]`).
    BinaryArrayF32 {
        /// Elementwise operator.
        op: GpuBinOp,
    },
}

/// Verified GPU compute kernel specification lowered from a `@gpu fn`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuKernelSpec {
    /// Entry-point kernel name.
    pub name: String,
    /// Verified kernel computation kind.
    pub kind: GpuKernelKind,
    /// Compute workgroup X dimension (`LocalSize` / `.reqntid`).
    pub local_size_x: u32,
}

impl GpuKernelSpec {
    fn validate(&self) -> Result<(), String> {
        if self.name.is_empty() || self.local_size_x == 0 {
            return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
        }
        Ok(())
    }

    /// Return a WGSL/PTX-safe entry-point identifier, mangling reserved words (`G4`).
    #[must_use]
    pub fn safe_entry_name(&self) -> String {
        const RESERVED: &[&str] = &[
            "filter",
            "module",
            "handle",
            "target",
            "fn",
            "let",
            "var",
            "const",
            "struct",
            "type",
            "return",
            "entry",
            "reg",
            "param",
            "global",
            "local",
            "shared",
            "private",
            "workgroup",
            "uniform",
            "storage",
            "override",
            "alias",
            "discard",
            "loop",
            "switch",
        ];
        if RESERVED.contains(&self.name.as_str())
            || self.name.starts_with(|c: char| c.is_ascii_digit())
            || !self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            let clean: String = self
                .name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            format!("prpl_k_{clean}")
        } else {
            self.name.clone()
        }
    }

    /// Construct an affine `i64` kernel specification.
    pub fn affine_i64(name: impl Into<String>, scale: i64, bias: i64, local_size_x: u32) -> Self {
        Self {
            name: name.into(),
            kind: GpuKernelKind::AffineI64 { scale, bias },
            local_size_x,
        }
    }

    /// Construct a canonical `f32` SAXPY kernel specification.
    pub fn saxpy_f32(name: impl Into<String>, local_size_x: u32) -> Self {
        Self {
            name: name.into(),
            kind: GpuKernelKind::SaxpyF32,
            local_size_x,
        }
    }
}

/// Extract and validate all `@gpu fn` kernels from a verified [`PirModule`].
///
/// Returns `Err` if no `@gpu` kernels exist or if any `@gpu` kernel body falls outside
/// the verified v1.0 SPIR-V/PTX kernel subset (zero silent fallbacks).
pub fn extract_gpu_kernels(module: &PirModule) -> Result<Vec<GpuKernelSpec>, String> {
    let gpu_fns: Vec<&PirFn> = module.functions.iter().filter(|f| f.is_gpu).collect();
    if gpu_fns.is_empty() {
        return Err(prpl_diag::error_text!(no_gpu_kernel).to_owned());
    }
    let mut out = Vec::with_capacity(gpu_fns.len());
    for f in gpu_fns {
        let kind = match_gpu_fn_kind(f)
            .ok_or_else(|| format!(prpl_diag::error_text!(unsupported_gpu_kernel), f.name))?;
        out.push(GpuKernelSpec {
            name: f.name.clone(),
            kind,
            local_size_x: 64,
        });
    }
    Ok(out)
}

fn match_gpu_fn_kind(f: &PirFn) -> Option<GpuKernelKind> {
    if f.body.len() != 1 {
        return None;
    }
    match &f.body[0] {
        PirStmt::Return(Some(expr)) => {
            match_affine(expr).map(|(scale, bias)| GpuKernelKind::AffineI64 { scale, bias })
        }
        PirStmt::AssignTarget { target, op, value } => {
            if let Some((y_name, idx_name)) = match_var_index(target) {
                if match_saxpy_assign(&y_name, &idx_name, *op, value) {
                    return Some(GpuKernelKind::SaxpyF32);
                }
                if let Some(bin_op) = match_binary_array_assign(&y_name, &idx_name, *op, value) {
                    return Some(GpuKernelKind::BinaryArrayF32 { op: bin_op });
                }
            }
            None
        }
        _ => None,
    }
}

fn match_var_index(expr: &PirExpr) -> Option<(String, String)> {
    if let PirExpr::Index { base, index, .. } = expr
        && let (PirExpr::Var(b, _), PirExpr::Var(i, _)) = (base.as_ref(), index.as_ref())
    {
        return Some((b.clone(), i.clone()));
    }
    None
}

fn match_scalar_times_index(expr: &PirExpr, idx_name: &str, y_name: &str) -> bool {
    if let PirExpr::Binary {
        op: BinOp::Mul,
        left,
        right,
        ..
    } = expr
    {
        let left_is_x = match_var_index(left).is_some_and(|(b, i)| i == idx_name && b != y_name);
        let right_is_x = match_var_index(right).is_some_and(|(b, i)| i == idx_name && b != y_name);
        let left_is_scalar = matches!(left.as_ref(), PirExpr::Var(_, _) | PirExpr::Float(_));
        let right_is_scalar = matches!(right.as_ref(), PirExpr::Var(_, _) | PirExpr::Float(_));
        return (left_is_scalar && right_is_x) || (right_is_scalar && left_is_x);
    }
    false
}

fn match_saxpy_assign(y_name: &str, idx_name: &str, op: AssignOp, value: &PirExpr) -> bool {
    if op == AssignOp::Add {
        return match_scalar_times_index(value, idx_name, y_name);
    }
    if op != AssignOp::Set {
        return false;
    }
    if let PirExpr::Binary {
        op: BinOp::Add,
        left,
        right,
        ..
    } = value
    {
        let left_is_y = match_var_index(left).is_some_and(|(b, i)| b == y_name && i == idx_name);
        let right_is_y = match_var_index(right).is_some_and(|(b, i)| b == y_name && i == idx_name);
        if (left_is_y && match_scalar_times_index(right, idx_name, y_name))
            || (right_is_y && match_scalar_times_index(left, idx_name, y_name))
        {
            return true;
        }
    }
    false
}

fn match_binary_array_assign(
    y_name: &str,
    idx_name: &str,
    op: AssignOp,
    value: &PirExpr,
) -> Option<GpuBinOp> {
    let is_x = |e: &PirExpr| match_var_index(e).is_some_and(|(b, i)| i == idx_name && b != y_name);
    let is_y = |e: &PirExpr| match_var_index(e).is_some_and(|(b, i)| i == idx_name && b == y_name);
    let operation = match (op, value) {
        (AssignOp::Add, x) if is_x(x) => BinOp::Add,
        (AssignOp::Sub, x) if is_x(x) => BinOp::Sub,
        (AssignOp::Mul, x) if is_x(x) => BinOp::Mul,
        (
            AssignOp::Set,
            PirExpr::Binary {
                op, left, right, ..
            },
        ) if is_y(left) && is_x(right) => *op,
        _ => return None,
    };
    match operation {
        BinOp::Add => Some(GpuBinOp::Add),
        BinOp::Sub => Some(GpuBinOp::Sub),
        BinOp::Mul => Some(GpuBinOp::Mul),
        _ => None,
    }
}

fn match_affine(expr: &PirExpr) -> Option<(i64, i64)> {
    match expr {
        PirExpr::Binary {
            op: BinOp::Add,
            left,
            right,
            ..
        } => {
            if let (Some(scale), PirExpr::Int(bias)) = (match_scale(left), right.as_ref()) {
                return Some((scale, *bias));
            }
            if let (PirExpr::Int(bias), Some(scale)) = (left.as_ref(), match_scale(right)) {
                return Some((scale, *bias));
            }
            if let (PirExpr::Var(_, _), PirExpr::Int(bias)) = (left.as_ref(), right.as_ref()) {
                return Some((1, *bias));
            }
            None
        }
        PirExpr::Binary {
            op: BinOp::Sub,
            left,
            right,
            ..
        } => {
            if let (Some(scale), PirExpr::Int(bias)) = (match_scale(left), right.as_ref()) {
                return bias.checked_neg().map(|nb| (scale, nb));
            }
            if let (PirExpr::Var(_, _), PirExpr::Int(bias)) = (left.as_ref(), right.as_ref()) {
                return bias.checked_neg().map(|nb| (1, nb));
            }
            None
        }
        other => match_scale(other).map(|scale| (scale, 0)),
    }
}

fn match_scale(expr: &PirExpr) -> Option<i64> {
    if let PirExpr::Binary {
        op: BinOp::Mul,
        left,
        right,
        ..
    } = expr
    {
        if let (PirExpr::Var(_, _), PirExpr::Int(k)) = (left.as_ref(), right.as_ref()) {
            return Some(*k);
        }
        if let (PirExpr::Int(k), PirExpr::Var(_, _)) = (left.as_ref(), right.as_ref()) {
            return Some(*k);
        }
    }
    None
}

/// Host-visible staging buffer used by the deterministic software fallback and
/// Vulkan Lavapipe parity harness (ordinary heap-allocated staging buffer, not OS-pinned DMA).
#[derive(Debug, Clone, PartialEq)]
pub struct HostStagingBuffer<T> {
    data: Vec<T>,
}

impl<T> HostStagingBuffer<T> {
    /// Create a host staging buffer from a `Vec<T>`.
    pub const fn from_vec(data: Vec<T>) -> Self {
        Self { data }
    }

    /// Borrow underlying buffer elements.
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    /// Mutably borrow underlying buffer elements.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.data
    }
}

/// Deterministic CPU fallback runner matching `AffineI64` SPIR-V/PTX kernel semantics.
pub fn execute_affine_software(
    kernel: &GpuKernelSpec,
    input: &HostStagingBuffer<i64>,
) -> Result<HostStagingBuffer<i64>, String> {
    let GpuKernelKind::AffineI64 { scale, bias } = kernel.kind else {
        return Err(format!(
            prpl_diag::error_text!(expected_affine_kernel),
            kernel.name
        ));
    };
    let mut out = Vec::with_capacity(input.as_slice().len());
    for &x in input.as_slice() {
        let scaled = x
            .checked_mul(scale)
            .ok_or_else(|| prpl_diag::error_text!(kernel_overflow).to_owned())?;
        let res = scaled
            .checked_add(bias)
            .ok_or_else(|| prpl_diag::error_text!(kernel_overflow).to_owned())?;
        out.push(res);
    }
    Ok(HostStagingBuffer::from_vec(out))
}

/// Deterministic CPU fallback runner matching `SaxpyF32` SPIR-V/PTX kernel semantics.
pub fn execute_saxpy_f32_software(
    a: f32,
    x: &HostStagingBuffer<f32>,
    y: &mut HostStagingBuffer<f32>,
) -> Result<(), String> {
    if x.as_slice().len() != y.as_slice().len() {
        return Err(prpl_diag::error_text!(saxpy_length).to_owned());
    }
    for (xv, yv) in x.as_slice().iter().zip(y.as_mut_slice().iter_mut()) {
        *yv += a * *xv;
    }
    Ok(())
}

#[test]
fn portable_entry_names_and_workgroup_boundary() {
    for (name, expected) in [
        ("compute_2", "compute_2"),
        ("fn", "prpl_k_fn"),
        ("2nd", "prpl_k_2nd"),
        ("x.y_2", "prpl_k_x_y_2"),
    ] {
        let mut spec = GpuKernelSpec {
            name: name.into(),
            kind: GpuKernelKind::SaxpyF32,
            local_size_x: 256,
        };
        assert_eq!(spec.safe_entry_name(), expected);
        let source = emit_wgsl(&spec).unwrap();
        assert!(source.contains(expected) && source.contains("256"));
        spec.local_size_x = 257;
        assert!(emit_wgsl(&spec).is_err());
    }
}
