//! Deterministic worst-case stack bound and shared-stack planner for freestanding embedded builds (`R36`).

use crate::embedded::EmbeddedArch;
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use std::collections::{BTreeMap, BTreeSet};

/// Error returned when a fixed-stack embedded plan cannot be proven bounded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackPlanError {
    /// Call graph contains a cycle (unbounded recursion).
    Recursion(String),
    /// Call to an external function with unknown stack frame size.
    UnknownExternal(String),
    /// Computed worst-case stack exceeds the configured reservation.
    UndersizedReservation {
        /// Computed worst-case stack requirement in bytes.
        needed: usize,
        /// Configured static stack reservation in bytes.
        reserved: usize,
    },
}

/// Configuration for an embedded shared-stack plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackPlanConfig {
    /// Target MCU architecture (determines alignment and saved-context size).
    pub arch: EmbeddedArch,
    /// Maximum nested interrupt depth permitted on the target.
    pub max_irq_nesting: usize,
    /// Maximum simultaneous preempting priority levels (1 = cooperative shared stack).
    pub preemption_levels: usize,
    /// Configured static stack reservation in bytes.
    pub reservation_bytes: usize,
}

/// Verified worst-case stack report for an embedded module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackPlanReport {
    /// Per-function local frame size in bytes (ABI-aligned).
    pub fn_frames: BTreeMap<String, usize>,
    /// Maximum call-chain depth in bytes across non-preempting tasks (shared stack).
    pub shared_task_bytes: usize,
    /// Sum of all task call-chain bytes if stacks were not shared.
    pub unshared_sum_bytes: usize,
    /// Total worst-case stack bytes including preemption and interrupt nesting.
    pub worst_case_bytes: usize,
}

const fn stack_align(arch: EmbeddedArch) -> usize {
    match arch {
        EmbeddedArch::ArmCortexM0Plus | EmbeddedArch::ArmCortexM4 | EmbeddedArch::ArmCortexM7 => 8,
        EmbeddedArch::Riscv32Ec | EmbeddedArch::Riscv32Imc | EmbeddedArch::Riscv32Imac => 16,
    }
}

const fn saved_context_bytes(arch: EmbeddedArch) -> usize {
    match arch {
        EmbeddedArch::ArmCortexM0Plus => 32,
        EmbeddedArch::ArmCortexM4 | EmbeddedArch::ArmCortexM7 | EmbeddedArch::Riscv32Ec => 64,
        EmbeddedArch::Riscv32Imc | EmbeddedArch::Riscv32Imac => 128,
    }
}

const fn align_up(bytes: usize, align: usize) -> usize {
    (bytes + align - 1) & !(align - 1)
}

struct FrameScan {
    locals: usize,
    callees: BTreeSet<String>,
}

impl Visitor for FrameScan {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        if matches!(
            stmt,
            PirStmt::Let { .. }
                | PirStmt::LetPattern { .. }
                | PirStmt::ForRange { .. }
                | PirStmt::ForEach { .. }
        ) {
            self.locals += 1;
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if let PirExpr::Call { callee, .. } = expr {
            self.callees.insert(callee.clone());
        }
        walk_expr(self, expr)
    }
}

fn scan_function(f: &PirFn, arch: EmbeddedArch) -> (usize, BTreeSet<String>) {
    let mut scan = FrameScan {
        locals: f.params.len(),
        callees: BTreeSet::new(),
    };
    let _ = scan.block(&f.body);
    let raw = 16 + scan.locals * 8;
    (align_up(raw, stack_align(arch)), scan.callees)
}

fn chain_bytes(
    name: &str,
    frames: &BTreeMap<String, usize>,
    edges: &BTreeMap<String, BTreeSet<String>>,
    externs: &BTreeSet<String>,
    visiting: &mut BTreeSet<String>,
    memo: &mut BTreeMap<String, usize>,
) -> Result<usize, StackPlanError> {
    if let Some(&cached) = memo.get(name) {
        return Ok(cached);
    }
    if externs.contains(name) {
        return Err(StackPlanError::UnknownExternal(name.to_owned()));
    }
    if !visiting.insert(name.to_owned()) {
        return Err(StackPlanError::Recursion(name.to_owned()));
    }
    let self_frame = frames.get(name).copied().unwrap_or(0);
    let mut max_child = 0usize;
    if let Some(callees) = edges.get(name) {
        for callee in callees {
            if frames.contains_key(callee) || externs.contains(callee) {
                let child = chain_bytes(callee, frames, edges, externs, visiting, memo)?;
                max_child = max_child.max(child);
            }
        }
    }
    visiting.remove(name);
    let total = self_frame + max_child;
    memo.insert(name.to_owned(), total);
    Ok(total)
}

/// Analyze a PIR module for fixed-stack embedded execution (`R36`).
pub fn plan_embedded_stack(
    module: &PirModule,
    config: StackPlanConfig,
) -> Result<StackPlanReport, StackPlanError> {
    let externs: BTreeSet<String> = module.externs.iter().map(|e| e.name.clone()).collect();
    let mut fn_frames = BTreeMap::new();
    let mut edges = BTreeMap::new();
    for f in &module.functions {
        let (frame, callees) = scan_function(f, config.arch);
        fn_frames.insert(f.name.clone(), frame);
        edges.insert(f.name.clone(), callees);
    }
    let mut memo = BTreeMap::new();
    let mut visiting = BTreeSet::new();
    let mut task_costs = Vec::new();
    for f in &module.functions {
        let cost = chain_bytes(
            &f.name,
            &fn_frames,
            &edges,
            &externs,
            &mut visiting,
            &mut memo,
        )?;
        task_costs.push(cost);
    }
    let shared_task_bytes = task_costs.iter().copied().max().unwrap_or(0);
    let unshared_sum_bytes: usize = task_costs.iter().sum();
    let ctx = saved_context_bytes(config.arch);
    let levels = config.preemption_levels.max(1);
    let worst_case_bytes = align_up(
        shared_task_bytes * levels + config.max_irq_nesting * ctx + (levels - 1) * ctx,
        stack_align(config.arch),
    );
    if worst_case_bytes > config.reservation_bytes {
        return Err(StackPlanError::UndersizedReservation {
            needed: worst_case_bytes,
            reserved: config.reservation_bytes,
        });
    }
    Ok(StackPlanReport {
        fn_frames,
        shared_task_bytes,
        unshared_sum_bytes,
        worst_case_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lower(src: &str) -> PirModule {
        let parsed = prpl_syntax::parse(src, "mcu.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "mcu.prpl");
        prpl_pir::lower_program(&parsed.program, &checked)
    }

    #[test]
    fn sequential_tasks_share_stack_and_preemption_adds_context() {
        let m = lower(
            "fn leaf(x: int): int { return x + 1 }\n\
             fn task_a(n: int): int { let a = leaf(n)\nreturn a }\n\
             fn task_b(n: int): int { let b = leaf(n)\nreturn b }\n",
        );
        let coop = plan_embedded_stack(
            &m,
            StackPlanConfig {
                arch: EmbeddedArch::Riscv32Imac,
                max_irq_nesting: 1,
                preemption_levels: 1,
                reservation_bytes: 4096,
            },
        )
        .expect("bounded cooperative plan");
        assert!(coop.shared_task_bytes < coop.unshared_sum_bytes);
        let preempt = plan_embedded_stack(
            &m,
            StackPlanConfig {
                arch: EmbeddedArch::Riscv32Imac,
                max_irq_nesting: 2,
                preemption_levels: 2,
                reservation_bytes: 4096,
            },
        )
        .expect("bounded preemptive plan");
        assert!(preempt.worst_case_bytes > coop.worst_case_bytes);
    }

    #[test]
    fn rejects_recursion_unknown_extern_and_undersized_reservation() {
        let rec = lower("fn f(n: int): int { if n <= 0 { return 0 }\nreturn f(n - 1) }");
        assert!(matches!(
            plan_embedded_stack(
                &rec,
                StackPlanConfig {
                    arch: EmbeddedArch::ArmCortexM4,
                    max_irq_nesting: 1,
                    preemption_levels: 1,
                    reservation_bytes: 4096,
                }
            ),
            Err(StackPlanError::Recursion(_))
        ));

        let ext = lower("extern fn ext_io(x: int): int\nfn run(x: int): int { return ext_io(x) }");
        assert!(matches!(
            plan_embedded_stack(
                &ext,
                StackPlanConfig {
                    arch: EmbeddedArch::ArmCortexM4,
                    max_irq_nesting: 1,
                    preemption_levels: 1,
                    reservation_bytes: 4096,
                }
            ),
            Err(StackPlanError::UnknownExternal(_))
        ));

        let ok = lower("fn main(): int { return 1 }");
        assert!(matches!(
            plan_embedded_stack(
                &ok,
                StackPlanConfig {
                    arch: EmbeddedArch::ArmCortexM4,
                    max_irq_nesting: 2,
                    preemption_levels: 1,
                    reservation_bytes: 16,
                }
            ),
            Err(StackPlanError::UndersizedReservation { .. })
        ));
    }
}
