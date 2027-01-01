//! GPU compute kernel backend (`Task 11.5`, `Task 15.8`, `S-L3-5`, `S-L3-6`):
//! lowers verified `@gpu fn` kernels to executable binary SPIR-V 1.3 compute shaders
//! (`rspirv`, `spirv-val` + Mesa Lavapipe Vulkan validated) and PTX compute kernels.
//!
//! Supported v1.0 GPU codegen subset:
//! - Elementwise affine `i64` kernels (`y[i] = x[i] * scale + bias`)
//! - Canonical flat-array `f32` SAXPY (`y[i] = a * x[i] + y[i]`)
//! - Flat-array `f32` elementwise binary kernels (`y[i] = y[i] (+|-|*) x[i]`)
//!
//! Unsupported `@gpu` bodies return explicit compile-time errors (zero silent fallbacks).
//! In v1.0.0-alpha.1, host-side `gpu.run` executes a deterministic CPU loop while
//! `prpl build --backend gpu` emits SPIR-V, PTX, WGSL and HIP device source.

mod arguments;
pub mod group;
mod hip;
pub mod kernel_plan;
pub mod ptx;
pub mod spirv;
mod spirv_reduce;
pub mod wgsl;

pub use arguments::{LaunchArguments, Parameter};
pub use hip::{emit_hip, hip_entry};
pub use ptx::{PtxTarget, emit_ptx, emit_ptx_entry};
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
        PtxTarget::default().emit(&kernels)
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
    /// Explicit binary32 WebGPU map from x[i] and optionally y[i] to y[i].
    WebMath(prpl_stdlib_meta::math::WebMath),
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
    /// Workgroup tree reduction summing `x[0..n]` into per-block partial sums `y[block_id]`
    /// using workgroup shared memory and barriers.
    ReduceSumF32,
    /// Warp/wavefront/subgroup butterfly shuffle reduction summing `x[0..n]` into `y[block_id]`.
    WarpReduceSumF32,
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
            "prpl_root",
            "prpl_round",
            "prpl_next",
            "prpl_x",
            "prpl_y",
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

    /// Construct a shared-memory + barrier `f32` sum reduction kernel specification.
    pub fn reduce_sum_f32(name: impl Into<String>, local_size_x: u32) -> Self {
        Self {
            name: name.into(),
            kind: GpuKernelKind::ReduceSumF32,
            local_size_x,
        }
    }

    /// Construct a warp/wavefront butterfly shuffle `f32` sum reduction kernel specification.
    pub fn warp_reduce_sum_f32(name: impl Into<String>, local_size_x: u32) -> Self {
        Self {
            name: name.into(),
            kind: GpuKernelKind::WarpReduceSumF32,
            local_size_x,
        }
    }
}

/// Return the name for mapping a failed device lowering back to its source declaration.
pub fn unsupported_kernel(module: &PirModule) -> Option<&str> {
    module
        .functions
        .iter()
        .find(|f| f.is_gpu && match_gpu_fn_kind(f).is_none())
        .map(|f| f.name.as_str())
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

fn lane_u32_guard(stmt: &PirStmt, first_param: Option<&(String, prpl_types::Ty)>) -> bool {
    let Some((lane, prpl_types::Ty::Int)) = first_param else {
        return false;
    };
    if let PirStmt::Expr(inner) = stmt {
        match inner {
            PirExpr::CheckRange {
                expr,
                lo: Some(prpl_pir::PirBound::Int(0)),
                hi: Some(prpl_pir::PirBound::Int(4_294_967_295)),
                ..
            } => matches!(expr.as_ref(), PirExpr::Var(name, _) if name == lane),
            PirExpr::CheckContract { expr, guard, .. } => {
                guard.word() == prpl_syntax::bitwise::IntFormat::named("u32")
                    && matches!(expr.as_ref(), PirExpr::Var(name, _) if name == lane)
            }
            PirExpr::Int(_)
            | PirExpr::Word { .. }
            | PirExpr::Float(_)
            | PirExpr::Decimal(_)
            | PirExpr::Bool(_)
            | PirExpr::Null
            | PirExpr::Text(_)
            | PirExpr::Format(_)
            | PirExpr::Var(_, _)
            | PirExpr::List { .. }
            | PirExpr::CheckRange { .. }
            | PirExpr::RecordLit { .. }
            | PirExpr::CheckRecord { .. }
            | PirExpr::Ternary { .. }
            | PirExpr::Range { .. }
            | PirExpr::Field { .. }
            | PirExpr::FieldExpr { .. }
            | PirExpr::ListLen(_)
            | PirExpr::Unary { .. }
            | PirExpr::Binary { .. }
            | PirExpr::Call { .. }
            | PirExpr::MethodCall { .. }
            | PirExpr::IndirectCall { .. }
            | PirExpr::Index { .. }
            | PirExpr::Slice { .. }
            | PirExpr::As { .. }
            | PirExpr::Quantity { .. }
            | PirExpr::Is { .. }
            | PirExpr::OrElse { .. }
            | PirExpr::Lambda { .. }
            | PirExpr::Spread(_)
            | PirExpr::ForExpr(_, _) => false,
        }
    } else {
        false
    }
}

fn match_gpu_fn_kind(f: &PirFn) -> Option<GpuKernelKind> {
    use prpl_types::Ty;
    if f.has_quantity_signature || f.has_rest_param || f.is_generator {
        return None;
    }
    let body = match f.body.as_slice() {
        [stmt] => stmt,
        [guard, stmt] if lane_u32_guard(guard, f.params.first()) => stmt,
        _ => return None,
    };
    match body {
        PirStmt::Return(Some(expr)) => {
            let [(input, Ty::Int)] = f.params.as_slice() else {
                return None;
            };
            if f.ret != Ty::Int || f.mut_params != [false] {
                return None;
            }
            match_affine(expr, input).map(|(scale, bias)| GpuKernelKind::AffineI64 { scale, bias })
        }
        PirStmt::AssignTarget {
            target,
            op,
            value,
            guard: None,
            contract: None,
            ..
        } => {
            let (y, index) = match_var_index(target)?;
            match_array_kernel(f, &index, &y, *op, value)
        }
        _ => None,
    }
}

fn only_last_mutable(params: &[bool]) -> bool {
    params
        .split_last()
        .is_some_and(|(last, rest)| *last && !rest.contains(&true))
}

fn match_array_kernel(
    f: &PirFn,
    index: &str,
    y: &str,
    op: AssignOp,
    value: &PirExpr,
) -> Option<GpuKernelKind> {
    use prpl_types::Ty;
    let [
        (lane, Ty::Int),
        scalars @ ..,
        (input, Ty::List(x_ty)),
        (output, Ty::List(y_ty)),
    ] = f.params.as_slice()
    else {
        return None;
    };
    if lane != index
        || output != y
        || **x_ty != Ty::Float
        || **y_ty != Ty::Float
        || f.ret != Ty::Void
    {
        return None;
    }
    if !only_last_mutable(&f.mut_params) || input == output {
        return None;
    }
    match scalars {
        [] if op == AssignOp::Set && matches!(value, PirExpr::MethodCall { .. }) => {
            match_web_math(value, index, input, output)
        }
        [(scale, Ty::Float)] if match_saxpy_assign(y, index, op, value, scale, input) => {
            Some(GpuKernelKind::SaxpyF32)
        }
        [] | [(_, Ty::Int)] => match_binary_array_assign(y, index, op, value, input)
            .map(|op| GpuKernelKind::BinaryArrayF32 { op }),
        _ => None,
    }
}

fn match_web_math(expr: &PirExpr, lane: &str, x: &str, y: &str) -> Option<GpuKernelKind> {
    let PirExpr::MethodCall {
        receiver,
        method,
        args,
        ..
    } = expr
    else {
        return None;
    };
    if !matches!(receiver.as_ref(), PirExpr::Var(name,_) if name=="math" || name=="std/math") {
        return None;
    }
    let (op, single) = prpl_stdlib_meta::math::lookup(method)?;
    if args.len() != op.arity()
        || !args.iter().zip([x, y]).all(|(arg, array)| {
            match_var_index(arg).is_some_and(|(base, index)| base == array && index == lane)
        })
    {
        return None;
    }
    op.web_math(single).map(GpuKernelKind::WebMath)
}

fn match_var_index(expr: &PirExpr) -> Option<(String, String)> {
    if let PirExpr::Index { base, index, .. } = expr
        && let (PirExpr::Var(b, _), PirExpr::Var(i, _)) = (base.as_ref(), index.as_ref())
    {
        return Some((b.clone(), i.clone()));
    }
    None
}

fn match_scalar_times_index(expr: &PirExpr, idx_name: &str, x_name: &str, scale: &str) -> bool {
    if let PirExpr::Binary {
        op: BinOp::Mul,
        left,
        right,
        ..
    } = expr
    {
        let left_is_x = match_var_index(left).is_some_and(|(b, i)| i == idx_name && b == x_name);
        let right_is_x = match_var_index(right).is_some_and(|(b, i)| i == idx_name && b == x_name);
        let left_is_scalar = matches!(left.as_ref(), PirExpr::Var(name, _) if name == scale);
        let right_is_scalar = matches!(right.as_ref(), PirExpr::Var(name, _) if name == scale);
        return (left_is_scalar && right_is_x) || (right_is_scalar && left_is_x);
    }
    false
}

fn match_saxpy_assign(
    y_name: &str,
    idx_name: &str,
    op: AssignOp,
    value: &PirExpr,
    scale: &str,
    x_name: &str,
) -> bool {
    if op == AssignOp::Add {
        return match_scalar_times_index(value, idx_name, x_name, scale);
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
        if (left_is_y && match_scalar_times_index(right, idx_name, x_name, scale))
            || (right_is_y && match_scalar_times_index(left, idx_name, x_name, scale))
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
    x_name: &str,
) -> Option<GpuBinOp> {
    let is_x = |e: &PirExpr| match_var_index(e).is_some_and(|(b, i)| i == idx_name && b == x_name);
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

fn match_affine(expr: &PirExpr, input: &str) -> Option<(i64, i64)> {
    match expr {
        PirExpr::Binary {
            op: BinOp::Add,
            left,
            right,
            ..
        } => {
            if let (Some(scale), PirExpr::Int(bias)) = (match_scale(left, input), right.as_ref()) {
                return Some((scale, *bias));
            }
            if let (PirExpr::Int(bias), Some(scale)) = (left.as_ref(), match_scale(right, input)) {
                return Some((scale, *bias));
            }
            if let (PirExpr::Var(name, _), PirExpr::Int(bias)) = (left.as_ref(), right.as_ref())
                && name == input
            {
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
            if let (Some(scale), PirExpr::Int(bias)) = (match_scale(left, input), right.as_ref()) {
                return bias.checked_neg().map(|nb| (scale, nb));
            }
            if let (PirExpr::Var(name, _), PirExpr::Int(bias)) = (left.as_ref(), right.as_ref())
                && name == input
            {
                return bias.checked_neg().map(|nb| (1, nb));
            }
            None
        }
        other => match_scale(other, input).map(|scale| (scale, 0)),
    }
}

fn match_scale(expr: &PirExpr, input: &str) -> Option<i64> {
    if let PirExpr::Binary {
        op: BinOp::Mul,
        left,
        right,
        ..
    } = expr
    {
        if let (PirExpr::Var(name, _), PirExpr::Int(k)) = (left.as_ref(), right.as_ref())
            && name == input
        {
            return Some(*k);
        }
        if let (PirExpr::Int(k), PirExpr::Var(name, _)) = (left.as_ref(), right.as_ref())
            && name == input
        {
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

/// Deterministic CPU fallback runner matching `ReduceSumF32` / `WarpReduceSumF32` per-workgroup
/// partial sum semantics.
pub fn execute_reduce_sum_f32_software(
    input: &HostStagingBuffer<f32>,
    local_size_x: u32,
) -> Result<HostStagingBuffer<f32>, String> {
    if !local_size_x.is_power_of_two() {
        return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
    }
    let width = local_size_x as usize;
    let out = input
        .as_slice()
        .chunks(width)
        .map(|chunk| chunk.iter().copied().sum())
        .collect();
    Ok(HostStagingBuffer::from_vec(out))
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
