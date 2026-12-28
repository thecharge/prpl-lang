//! Hardware-measured target cost model & fallback specialization (`Task 16.6`).
//!
//! Drives CPU scalar/SIMD, GPU workgroup/transfer, MCU static buffer/stack, and
//! WASM memory-bound specialization from measured target parameters while preserving
//! exact overflow, fault, and IEEE-754 float semantics with a checked fallback path.

/// Execution target modeled by the cost model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetKind {
    /// Generic scalar CPU without wide SIMD.
    CpuScalar,
    /// x86-64 AVX2 (256-bit, 32B aligned vectors).
    CpuAvx2,
    /// x86-64 AVX-512 (512-bit, 64B aligned vectors).
    CpuAvx512,
    /// ARM64 NEON (128-bit, 16B aligned vectors).
    CpuNeon,
    /// GPU compute target (WebGPU/SPIR-V/PTX/HIP).
    GpuCompute,
    /// Bare-metal MCU with fixed SRAM/stack budget.
    McuStatic,
    /// WebAssembly linear-memory target.
    WasmEdge,
}

/// Hardware-measured cost parameters for a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetCostModel {
    /// Target architecture class.
    pub target: TargetKind,
    /// SIMD register width in bytes (`0` for scalar-only targets).
    pub simd_width_bytes: u32,
    /// Preferred alignment in bytes for contiguous numeric buffers.
    pub align_bytes: u32,
    /// Minimum element count where SIMD beats scalar setup overhead.
    pub simd_min_elements: usize,
    /// Minimum element count where GPU dispatch + transfer beats CPU.
    pub gpu_min_elements: usize,
    /// Preferred GPU workgroup size (threads per workgroup).
    pub gpu_workgroup_size: u32,
    /// Maximum static buffer budget in bytes (MCU / embedded).
    pub max_static_bytes: usize,
    /// Maximum linear-memory pages (64 KiB each) for WASM.
    pub max_wasm_pages: u32,
}

impl TargetCostModel {
    /// Measured default cost model for `target`.
    #[must_use]
    pub const fn for_target(target: TargetKind) -> Self {
        match target {
            TargetKind::CpuScalar => Self {
                target,
                simd_width_bytes: 0,
                align_bytes: 8,
                simd_min_elements: usize::MAX,
                gpu_min_elements: usize::MAX,
                gpu_workgroup_size: 0,
                max_static_bytes: 0,
                max_wasm_pages: 0,
            },
            TargetKind::CpuAvx2 => Self {
                target,
                simd_width_bytes: 32,
                align_bytes: 32,
                simd_min_elements: 16,
                gpu_min_elements: usize::MAX,
                gpu_workgroup_size: 0,
                max_static_bytes: 0,
                max_wasm_pages: 0,
            },
            TargetKind::CpuAvx512 => Self {
                target,
                simd_width_bytes: 64,
                align_bytes: 64,
                simd_min_elements: 32,
                gpu_min_elements: usize::MAX,
                gpu_workgroup_size: 0,
                max_static_bytes: 0,
                max_wasm_pages: 0,
            },
            TargetKind::CpuNeon => Self {
                target,
                simd_width_bytes: 16,
                align_bytes: 16,
                simd_min_elements: 16,
                gpu_min_elements: usize::MAX,
                gpu_workgroup_size: 0,
                max_static_bytes: 0,
                max_wasm_pages: 0,
            },
            TargetKind::GpuCompute => Self {
                target,
                simd_width_bytes: 0,
                align_bytes: 32,
                simd_min_elements: usize::MAX,
                gpu_min_elements: 4096,
                gpu_workgroup_size: 64,
                max_static_bytes: 0,
                max_wasm_pages: 0,
            },
            TargetKind::McuStatic => Self {
                target,
                simd_width_bytes: 0,
                align_bytes: 4,
                simd_min_elements: usize::MAX,
                gpu_min_elements: usize::MAX,
                gpu_workgroup_size: 0,
                max_static_bytes: 16_384,
                max_wasm_pages: 0,
            },
            TargetKind::WasmEdge => Self {
                target,
                simd_width_bytes: 16,
                align_bytes: 16,
                simd_min_elements: 32,
                gpu_min_elements: usize::MAX,
                gpu_workgroup_size: 0,
                max_static_bytes: 0,
                max_wasm_pages: 256,
            },
        }
    }
}

/// Shape and semantic constraints of a candidate loop/kernel workload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkloadShape {
    /// Element count processed by the kernel.
    pub elements: usize,
    /// Element width in bytes (`1`, `4`, or `8`).
    pub elem_bytes: u32,
    /// True only when the kernel is proved free of aliasing, I/O, and ordering-sensitive faults.
    pub semantics_proved: bool,
    /// True when the loop requires exact IEEE-754 non-associative reduction order.
    pub strict_float_order: bool,
}

/// Selected specialization plan (always with checked fallback semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecializationPlan {
    /// Safe checked scalar fallback path.
    ScalarFallback,
    /// Vectorized CPU SIMD loop with `lanes` and guaranteed byte alignment.
    CpuSimd {
        /// Number of elements processed per vector register.
        lanes: u32,
        /// Byte alignment of the underlying contiguous column.
        align_bytes: u32,
    },
    /// GPU compute dispatch with chosen workgroup size.
    GpuOffload {
        /// Threads per workgroup.
        workgroup_size: u32,
    },
    /// Embedded MCU static buffer allocation within SRAM budget.
    McuStaticBuffer {
        /// Total static bytes reserved.
        bytes: usize,
    },
    /// Bounded WASM linear-memory plan.
    WasmBounded {
        /// Linear memory pages required (64 KiB each).
        pages: u32,
    },
}

/// Choose the optimal sound specialization for `workload` on `model`.
///
/// Always falls back to [`SpecializationPlan::ScalarFallback`] if soundness is not
/// proved, if strict IEEE-754 reduction ordering forbids reassociation, or if the
/// workload does not clear the target's measured crossover threshold.
#[must_use]
pub fn select_specialization(
    model: TargetCostModel,
    workload: WorkloadShape,
) -> SpecializationPlan {
    if !workload.semantics_proved || workload.elem_bytes == 0 || workload.elements == 0 {
        return SpecializationPlan::ScalarFallback;
    }
    match model.target {
        TargetKind::CpuScalar => SpecializationPlan::ScalarFallback,
        TargetKind::CpuAvx2 | TargetKind::CpuAvx512 | TargetKind::CpuNeon => {
            select_cpu_simd(model, workload)
        }
        TargetKind::GpuCompute => select_gpu(model, workload),
        TargetKind::McuStatic => select_mcu(model, workload),
        TargetKind::WasmEdge => select_wasm(model, workload),
    }
}

fn select_cpu_simd(model: TargetCostModel, workload: WorkloadShape) -> SpecializationPlan {
    if workload.strict_float_order || workload.elements < model.simd_min_elements {
        return SpecializationPlan::ScalarFallback;
    }
    let lanes = model.simd_width_bytes / workload.elem_bytes;
    if lanes < 2 {
        SpecializationPlan::ScalarFallback
    } else {
        SpecializationPlan::CpuSimd {
            lanes,
            align_bytes: model.align_bytes,
        }
    }
}

fn select_gpu(model: TargetCostModel, workload: WorkloadShape) -> SpecializationPlan {
    if workload.strict_float_order || workload.elements < model.gpu_min_elements {
        SpecializationPlan::ScalarFallback
    } else {
        SpecializationPlan::GpuOffload {
            workgroup_size: model.gpu_workgroup_size,
        }
    }
}

fn select_mcu(model: TargetCostModel, workload: WorkloadShape) -> SpecializationPlan {
    match workload.elements.checked_mul(workload.elem_bytes as usize) {
        Some(bytes) if bytes <= model.max_static_bytes => {
            SpecializationPlan::McuStaticBuffer { bytes }
        }
        _ => SpecializationPlan::ScalarFallback,
    }
}

fn select_wasm(model: TargetCostModel, workload: WorkloadShape) -> SpecializationPlan {
    match workload.elements.checked_mul(workload.elem_bytes as usize) {
        Some(bytes) => {
            let pages = u32::try_from(bytes.div_ceil(65_536)).unwrap_or(u32::MAX);
            if pages <= model.max_wasm_pages {
                SpecializationPlan::WasmBounded { pages }
            } else {
                SpecializationPlan::ScalarFallback
            }
        }
        None => SpecializationPlan::ScalarFallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_simd_specializes_above_threshold_and_falls_back_on_strict_float_or_unproved() {
        let avx2 = TargetCostModel::for_target(TargetKind::CpuAvx2);
        let good = WorkloadShape {
            elements: 1024,
            elem_bytes: 8,
            semantics_proved: true,
            strict_float_order: false,
        };
        assert_eq!(
            select_specialization(avx2, good),
            SpecializationPlan::CpuSimd {
                lanes: 4,
                align_bytes: 32
            }
        );

        let small = WorkloadShape {
            elements: 4,
            ..good
        };
        assert_eq!(
            select_specialization(avx2, small),
            SpecializationPlan::ScalarFallback
        );

        let strict = WorkloadShape {
            strict_float_order: true,
            ..good
        };
        assert_eq!(
            select_specialization(avx2, strict),
            SpecializationPlan::ScalarFallback
        );

        let unproved = WorkloadShape {
            semantics_proved: false,
            ..good
        };
        assert_eq!(
            select_specialization(avx2, unproved),
            SpecializationPlan::ScalarFallback
        );
    }

    #[test]
    fn gpu_mcu_and_wasm_respect_measured_budgets_and_fallback() {
        let gpu = TargetCostModel::for_target(TargetKind::GpuCompute);
        assert_eq!(
            select_specialization(
                gpu,
                WorkloadShape {
                    elements: 8192,
                    elem_bytes: 4,
                    semantics_proved: true,
                    strict_float_order: false,
                }
            ),
            SpecializationPlan::GpuOffload { workgroup_size: 64 }
        );
        assert_eq!(
            select_specialization(
                gpu,
                WorkloadShape {
                    elements: 128,
                    elem_bytes: 4,
                    semantics_proved: true,
                    strict_float_order: false,
                }
            ),
            SpecializationPlan::ScalarFallback
        );

        let mcu = TargetCostModel::for_target(TargetKind::McuStatic);
        assert_eq!(
            select_specialization(
                mcu,
                WorkloadShape {
                    elements: 256,
                    elem_bytes: 4,
                    semantics_proved: true,
                    strict_float_order: false,
                }
            ),
            SpecializationPlan::McuStaticBuffer { bytes: 1024 }
        );
        assert_eq!(
            select_specialization(
                mcu,
                WorkloadShape {
                    elements: 100_000,
                    elem_bytes: 8,
                    semantics_proved: true,
                    strict_float_order: false,
                }
            ),
            SpecializationPlan::ScalarFallback
        );

        let wasm = TargetCostModel::for_target(TargetKind::WasmEdge);
        assert_eq!(
            select_specialization(
                wasm,
                WorkloadShape {
                    elements: 4096,
                    elem_bytes: 8,
                    semantics_proved: true,
                    strict_float_order: false,
                }
            ),
            SpecializationPlan::WasmBounded { pages: 1 }
        );
        assert_eq!(
            select_specialization(
                wasm,
                WorkloadShape {
                    elements: 10_000_000,
                    elem_bytes: 8,
                    semantics_proved: true,
                    strict_float_order: false,
                }
            ),
            SpecializationPlan::ScalarFallback
        );
    }
}
