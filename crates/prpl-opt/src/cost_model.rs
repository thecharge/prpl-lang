//! Hardware-measured target cost model & fallback specialization (`Task 16.6`).
//!
//! Drives CPU scalar/SIMD, GPU workgroup/transfer, MCU static buffer/stack, and
//! WASM memory-bound specialization from measured target parameters while preserving
//! exact overflow, fault, and IEEE-754 float semantics with a checked fallback path.

use crate::facts::ModuleFacts;
use crate::passes::expr_is_pure_and_reuse_safe;
use prpl_pir::PirStmt;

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

/// Compile-time diagnostic emitted when static stack/arena lifetime requirements
/// exceed the target or declared fixed memory budget (`20.5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetDiagnostic {
    /// Required static bytes (stack + arena), or `None` on arithmetic overflow.
    pub required_bytes: Option<usize>,
    /// Maximum allowed budget in bytes.
    pub budget_bytes: usize,
    /// Human-readable reason explaining the impossible budget.
    pub message: String,
}

/// Fail closed at compile time when static stack + arena footprint exceeds a
/// declared fixed budget or the target's static SRAM ceiling (`20.5`).
pub fn check_static_budget(
    model: TargetCostModel,
    stack_bytes: usize,
    arena_bytes: usize,
    declared_budget: Option<usize>,
) -> Result<usize, BudgetDiagnostic> {
    let limit = match (declared_budget, model.max_static_bytes) {
        (Some(decl), target_max) if target_max > 0 => decl.min(target_max),
        (Some(decl), _) => decl,
        (None, target_max) if target_max > 0 => target_max,
        (None, _) => usize::MAX,
    };
    let Some(total) = stack_bytes.checked_add(arena_bytes) else {
        return Err(BudgetDiagnostic {
            required_bytes: None,
            budget_bytes: limit,
            message: format!(
                "static footprint overflow ({stack_bytes} + {arena_bytes} bytes) exceeds budget {limit} bytes"
            ),
        });
    };
    if total > limit {
        return Err(BudgetDiagnostic {
            required_bytes: Some(total),
            budget_bytes: limit,
            message: format!(
                "static footprint {total} bytes (stack {stack_bytes} + arena {arena_bytes}) exceeds fixed budget {limit} bytes"
            ),
        });
    }
    Ok(total)
}

/// Compact dictionary-encoded string column plan (`20.5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DictColumnPlan {
    /// Code width in bytes (`1` for `u8` <= 255 distinct, `2` for `u16` <= 65535, `0` = raw).
    pub code_bytes: u8,
    /// Number of distinct dictionary entries.
    pub dictionary_entries: usize,
    /// Total encoded code-column size in bytes (`rows * code_bytes`, or raw estimate).
    pub encoded_bytes: usize,
}

/// Plan a compact dictionary-encoded string column for `rows` with `distinct_values` (`20.5`).
#[must_use]
pub fn plan_dictionary_column(rows: usize, distinct_values: usize) -> DictColumnPlan {
    if distinct_values <= 255 {
        DictColumnPlan {
            code_bytes: 1,
            dictionary_entries: distinct_values,
            encoded_bytes: rows,
        }
    } else if distinct_values <= 65_535 {
        DictColumnPlan {
            code_bytes: 2,
            dictionary_entries: distinct_values,
            encoded_bytes: rows.saturating_mul(2),
        }
    } else {
        DictColumnPlan {
            code_bytes: 0,
            dictionary_entries: distinct_values,
            encoded_bytes: rows.saturating_mul(16),
        }
    }
}

/// Analysis result for prechecked restartable hot-loop blocks with scalar fault replay (`20.5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestartableBlockPlan {
    /// True when the loop body can run in a prechecked fast block and replay scalar on fault.
    pub restartable: bool,
    /// Reason why restartability was rejected (None when `restartable == true`).
    pub rejection_reason: Option<&'static str>,
}

/// Analyze whether `body` is safe to execute as a prechecked restartable hot-loop block
/// with exact scalar replay on overflow/bounds fault (`20.5`).
#[must_use]
pub fn analyze_restartable_block(body: &[PirStmt], facts: &ModuleFacts) -> RestartableBlockPlan {
    for stmt in body {
        if let Some(reason) = stmt_prevents_restart(stmt, facts) {
            return RestartableBlockPlan {
                restartable: false,
                rejection_reason: Some(reason),
            };
        }
    }
    RestartableBlockPlan {
        restartable: true,
        rejection_reason: None,
    }
}

fn stmt_prevents_restart(stmt: &PirStmt, facts: &ModuleFacts) -> Option<&'static str> {
    match stmt {
        PirStmt::Let { value, .. } | PirStmt::Assign { value, .. } | PirStmt::Expr(value) => {
            if expr_is_pure_and_reuse_safe(value, facts) {
                None
            } else {
                Some("impure or trapping expression cannot be speculatively replayed")
            }
        }
        PirStmt::Print { .. } | PirStmt::Exit(_) | PirStmt::Defer(_) | PirStmt::Yield(_) => {
            Some("observable side effect or cleanup cannot be replayed")
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            if !expr_is_pure_and_reuse_safe(cond, facts) {
                return Some("impure branch condition");
            }
            then_body
                .iter()
                .chain(else_body.iter())
                .find_map(|s| stmt_prevents_restart(s, facts))
        }
        PirStmt::Skip | PirStmt::Stop => None,
        _ => Some("unsupported statement in restartable hot-loop block"),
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

    #[test]
    fn static_budget_diagnostics_fail_closed_on_impossible_footprint() {
        let mcu = TargetCostModel::for_target(TargetKind::McuStatic);
        assert_eq!(check_static_budget(mcu, 4096, 8192, None), Ok(12_288));

        let err = check_static_budget(mcu, 12_000, 8_000, None).unwrap_err();
        assert_eq!(err.required_bytes, Some(20_000));
        assert_eq!(err.budget_bytes, 16_384);
        assert!(err.message.contains("exceeds fixed budget"));

        let cpu = TargetCostModel::for_target(TargetKind::CpuAvx2);
        let declared_err = check_static_budget(cpu, 2048, 4096, Some(4096)).unwrap_err();
        assert_eq!(declared_err.budget_bytes, 4096);

        let overflow_err = check_static_budget(mcu, usize::MAX, 1, None).unwrap_err();
        assert_eq!(overflow_err.required_bytes, None);
    }

    #[test]
    fn dictionary_column_planning_uses_1byte_codes_for_compact_cardinality() {
        let compact = plan_dictionary_column(1_000_000, 200);
        assert_eq!(compact.code_bytes, 1);
        assert_eq!(compact.dictionary_entries, 200);
        assert_eq!(compact.encoded_bytes, 1_000_000);

        let medium = plan_dictionary_column(100_000, 500);
        assert_eq!(medium.code_bytes, 2);
        assert_eq!(medium.encoded_bytes, 200_000);

        let raw = plan_dictionary_column(1000, 100_000);
        assert_eq!(raw.code_bytes, 0);
    }

    #[test]
    fn restartable_hot_loop_block_accepts_pure_and_rejects_io() {
        use prpl_pir::lower_program;
        use prpl_syntax::parse;

        let pure_src =
            "fn f(n: int): int {\nlet mut s = 0\nfor i in 0..n {\ns = s + i\n}\nreturn s\n}\n";
        let parsed = parse(pure_src, "pure_loop.prpl");
        let checked = prpl_check::check_program(&parsed.program, "pure_loop.prpl");
        let pir = lower_program(&parsed.program, &checked);
        let facts = ModuleFacts::analyze(&pir);
        let PirStmt::ForRange { body, .. } = &pir.functions[0].body[1] else {
            panic!("expected ForRange");
        };
        let plan = analyze_restartable_block(body, &facts);
        assert!(plan.restartable);
        assert_eq!(plan.rejection_reason, None);

        let io_src = "fn g(n: int) {\nfor i in 0..n {\nprint(i)\n}\n}\n";
        let parsed_io = parse(io_src, "io_loop.prpl");
        let checked_io = prpl_check::check_program(&parsed_io.program, "io_loop.prpl");
        let pir_io = lower_program(&parsed_io.program, &checked_io);
        let facts_io = ModuleFacts::analyze(&pir_io);
        let PirStmt::ForRange { body: io_body, .. } = &pir_io.functions[0].body[0] else {
            panic!("expected ForRange");
        };
        let io_plan = analyze_restartable_block(io_body, &facts_io);
        assert!(!io_plan.restartable);
        assert!(io_plan.rejection_reason.is_some());
    }
}
