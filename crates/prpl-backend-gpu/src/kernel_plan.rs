//! Portable GPU `KernelPlan`, widened 2D `u32` dispatch bounds, and explicit dtype/profile
//! capability matrix (`P6`, `SYS-GPU-05`, `SYS-GPU-06`, `D07..D09`, `D11`, `D12`).
//!
//! Rejects unsupported profiles such as WGSL `i64`/`f64` fail-closed (zero silent narrowing)
//! and validates host 2D dispatch grid dimensions in widened `u64` arithmetic so flattened
//! `u32` lane indices can never wrap around (`D11`/`D12`).

use std::fmt;

/// Portable GPU execution profile with explicit scalar dtype and workgroup limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GpuTargetProfile {
    /// WebGPU WGSL compute shader (no 64-bit integer or f64 storage; `workgroup_size <= 256`).
    WgslWebGpu,
    /// Vulkan 1.1+ SPIR-V 1.3 compute shader.
    SpirvVulkan13,
    /// NVIDIA CUDA PTX compute kernel.
    PtxCuda,
    /// AMD `ROCm` HIP compute kernel.
    HipRocm,
    /// Deterministic CPU fallback runner.
    CpuFallback,
}

/// Scalar kernel element dtype in the explicit GPU profile capability matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KernelDType {
    /// Signed 8-bit integer (`i8`).
    I8,
    /// Unsigned 32-bit integer (`u32`).
    U32,
    /// Signed 32-bit integer (`i32`).
    I32,
    /// IEEE-754 binary32 (`f32`).
    F32,
    /// Signed 64-bit integer (`i64`).
    I64,
    /// IEEE-754 binary64 (`f64`).
    F64,
}

impl KernelDType {
    /// Element storage width in bytes.
    #[must_use]
    pub const fn byte_width(self) -> usize {
        match self {
            Self::I8 => 1,
            Self::U32 | Self::I32 | Self::F32 => 4,
            Self::I64 | Self::F64 => 8,
        }
    }
}

impl GpuTargetProfile {
    /// Explicit dtype capability matrix: returns `true` only when `dtype` is natively
    /// supported without silent narrowing or emulation (`SYS-GPU-05`).
    #[must_use]
    pub const fn supports_dtype(self, dtype: KernelDType) -> bool {
        match self {
            Self::WgslWebGpu => matches!(
                dtype,
                KernelDType::U32 | KernelDType::I32 | KernelDType::F32
            ),
            Self::SpirvVulkan13 => matches!(
                dtype,
                KernelDType::U32 | KernelDType::I32 | KernelDType::F32 | KernelDType::I64
            ),
            Self::PtxCuda | Self::HipRocm | Self::CpuFallback => true,
        }
    }

    /// Maximum workgroup X dimension for this profile.
    #[must_use]
    pub const fn max_workgroup_size_x(self) -> u32 {
        match self {
            Self::WgslWebGpu => 256,
            Self::SpirvVulkan13 | Self::PtxCuda | Self::HipRocm | Self::CpuFallback => 1024,
        }
    }

    /// Maximum workgroups along a single dispatch axis (`maxComputeWorkgroupsPerDimension`).
    #[must_use]
    pub const fn max_groups_per_dim(self) -> u32 {
        match self {
            Self::WgslWebGpu
            | Self::SpirvVulkan13
            | Self::PtxCuda
            | Self::HipRocm
            | Self::CpuFallback => 65_535,
        }
    }
}

/// Validated 2D compute dispatch grid (`groups_x`, `groups_y`, `local_size_x`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchGrid2D {
    /// Number of workgroups along X (`>= 1`).
    pub groups_x: u32,
    /// Number of workgroups along Y (`>= 1`).
    pub groups_y: u32,
    /// Threads per workgroup along X (`>= 1`).
    pub local_size_x: u32,
    /// Logical element count guarded inside the kernel (`D07`).
    pub logical_len: u64,
}

/// Machine-checkable lane certificate proving `u32` flattened dispatch indices cannot wrap (`D11`/`D12`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneCertificate {
    /// Widened `u64` row stride `groups_x * local_size_x` (`<= u32::MAX as u64`).
    pub row_stride_lanes: u64,
    /// Total launched lanes `groups_x * local_size_x * groups_y` (`<= u32::MAX as u64 + 1`).
    pub total_launched_lanes: u64,
    /// Maximum flattened lane index `total_launched_lanes - 1` (fits strictly in `u32`).
    pub max_flat_lane_index: u32,
    /// Logical element count (`<= total_launched_lanes`).
    pub logical_len: u64,
}

/// Portable validated GPU kernel execution plan (`P6`, `SYS-GPU-05`, `SYS-GPU-06`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelPlan {
    /// Kernel entry-point name.
    pub name: String,
    /// Selected execution profile.
    pub profile: GpuTargetProfile,
    /// Element scalar dtype.
    pub dtype: KernelDType,
    /// Validated 2D dispatch grid.
    pub dispatch: DispatchGrid2D,
    /// Flattened-index non-wrap lane certificate (`D07..D09`, `D11`, `D12`).
    pub lane_cert: LaneCertificate,
}

/// Fail-closed validation error for portable GPU [`KernelPlan`] and 2D dispatch bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KernelPlanError {
    /// Empty kernel name.
    EmptyKernelName,
    /// Requested dtype is unsupported by `profile` (zero silent narrowing allowed).
    UnsupportedDTypeForProfile {
        /// Target profile.
        profile: GpuTargetProfile,
        /// Rejected scalar dtype.
        dtype: KernelDType,
    },
    /// Workgroup size is zero or exceeds the profile's limit.
    InvalidWorkgroupSize {
        /// Requested workgroup size.
        local_size_x: u32,
        /// Profile limit.
        max_local_size_x: u32,
    },
    /// Zero logical length requires no dispatch.
    EmptyDispatch,
    /// Dispatch grid dimensions exceed per-axis hardware limits.
    GridDimensionLimitExceeded {
        /// Requested groups along an axis.
        requested: u64,
        /// Maximum groups permitted per axis.
        limit: u32,
    },
    /// Flattened `u32` lane index would wrap around (`D11` counterexample / `D12` violation).
    U32FlattenedIndexWrap {
        /// Widened total launched lanes exceeding `2^32`.
        total_lanes: u128,
    },
    /// Total launched lanes do not cover `logical_len`.
    InsufficientCoverage {
        /// Launched lanes.
        launched: u64,
        /// Required logical elements.
        logical_len: u64,
    },
}

impl fmt::Display for KernelPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for KernelPlanError {}

/// Validate an explicit 2D dispatch grid in widened arithmetic (`D11`/`D12`) and issue a
/// [`LaneCertificate`] proving `gid.x + gid.y * (num_wg.x * local_size_x)` never wraps `u32`.
pub fn validate_2d_dispatch_grid(
    profile: GpuTargetProfile,
    grid: DispatchGrid2D,
) -> Result<LaneCertificate, KernelPlanError> {
    if grid.local_size_x == 0 || grid.local_size_x > profile.max_workgroup_size_x() {
        return Err(KernelPlanError::InvalidWorkgroupSize {
            local_size_x: grid.local_size_x,
            max_local_size_x: profile.max_workgroup_size_x(),
        });
    }
    if grid.logical_len == 0 {
        return Err(KernelPlanError::EmptyDispatch);
    }
    let max_dim = profile.max_groups_per_dim();
    if grid.groups_x == 0 || grid.groups_x > max_dim {
        return Err(KernelPlanError::GridDimensionLimitExceeded {
            requested: u64::from(grid.groups_x),
            limit: max_dim,
        });
    }
    if grid.groups_y == 0 || grid.groups_y > max_dim {
        return Err(KernelPlanError::GridDimensionLimitExceeded {
            requested: u64::from(grid.groups_y),
            limit: max_dim,
        });
    }

    let row_stride = u128::from(grid.groups_x) * u128::from(grid.local_size_x);
    let total_lanes = row_stride * u128::from(grid.groups_y);
    let max_u32_lanes = u128::from(u32::MAX) + 1;
    if row_stride > u128::from(u32::MAX) || total_lanes > max_u32_lanes {
        return Err(KernelPlanError::U32FlattenedIndexWrap { total_lanes });
    }

    let total_u64 = u64::try_from(total_lanes).unwrap_or(u64::MAX);
    if total_u64 < grid.logical_len {
        return Err(KernelPlanError::InsufficientCoverage {
            launched: total_u64,
            logical_len: grid.logical_len,
        });
    }
    let max_flat_lane_index = u32::try_from(total_lanes - 1).unwrap_or(u32::MAX);
    Ok(LaneCertificate {
        row_stride_lanes: u64::try_from(row_stride).unwrap_or(u64::MAX),
        total_launched_lanes: total_u64,
        max_flat_lane_index,
        logical_len: grid.logical_len,
    })
}

/// Compute a certified 2D dispatch grid `(groups_x, groups_y)` for `logical_len` elements
/// under `profile`, failing closed if `u32` lane space or axis limits would be exceeded.
pub fn plan_2d_dispatch(
    profile: GpuTargetProfile,
    logical_len: u64,
    local_size_x: u32,
) -> Result<(DispatchGrid2D, LaneCertificate), KernelPlanError> {
    if local_size_x == 0 || local_size_x > profile.max_workgroup_size_x() {
        return Err(KernelPlanError::InvalidWorkgroupSize {
            local_size_x,
            max_local_size_x: profile.max_workgroup_size_x(),
        });
    }
    if logical_len == 0 {
        return Err(KernelPlanError::EmptyDispatch);
    }
    let total_groups = logical_len.div_ceil(u64::from(local_size_x));
    let max_x = u64::from(profile.max_groups_per_dim());
    let (dim_x, dim_y) = if total_groups <= max_x {
        (total_groups, 1)
    } else {
        let rows = total_groups.div_ceil(max_x);
        (max_x, rows)
    };
    if dim_y > u64::from(profile.max_groups_per_dim()) {
        return Err(KernelPlanError::GridDimensionLimitExceeded {
            requested: dim_y,
            limit: profile.max_groups_per_dim(),
        });
    }
    let grid = DispatchGrid2D {
        groups_x: u32::try_from(dim_x).unwrap_or(u32::MAX),
        groups_y: u32::try_from(dim_y).unwrap_or(u32::MAX),
        local_size_x,
        logical_len,
    };
    let cert = validate_2d_dispatch_grid(profile, grid)?;
    Ok((grid, cert))
}

impl KernelPlan {
    /// Construct and validate a portable [`KernelPlan`], rejecting unsupported dtypes
    /// (such as WGSL `i64`/`f64`) and unsafe 2D `u32` grid bounds fail-closed.
    pub fn build(
        name: impl Into<String>,
        profile: GpuTargetProfile,
        dtype: KernelDType,
        logical_len: u64,
        local_size_x: u32,
    ) -> Result<Self, KernelPlanError> {
        let name = name.into();
        if name.is_empty() {
            return Err(KernelPlanError::EmptyKernelName);
        }
        if !profile.supports_dtype(dtype) {
            return Err(KernelPlanError::UnsupportedDTypeForProfile { profile, dtype });
        }
        let (dispatch, lane_cert) = plan_2d_dispatch(profile, logical_len, local_size_x)?;
        Ok(Self {
            name,
            profile,
            dtype,
            dispatch,
            lane_cert,
        })
    }
}
