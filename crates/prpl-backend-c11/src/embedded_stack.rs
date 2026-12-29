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
    /// Compiler `-fstack-usage` reported unbounded dynamic stack allocation (`alloca`/VLA).
    DynamicStack(String),
    /// Computed worst-case stack exceeds the configured reservation.
    UndersizedReservation {
        /// Computed worst-case stack requirement in bytes.
        needed: usize,
        /// Configured static stack reservation in bytes.
        reserved: usize,
    },
}

/// Provenance of per-function stack frame measurements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackUsageSource {
    /// Measured from compiler `-fstack-usage` `.su` sidecar output.
    SuSidecar,
    /// Conservative static estimate derived from PIR locals and ABI alignment.
    StaticEstimate,
}

impl StackUsageSource {
    /// Machine-readable label for `chip-assurance.json`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SuSidecar => "su_sidecar",
            Self::StaticEstimate => "static_estimate",
        }
    }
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
    /// Source of per-function stack frame measurements.
    pub source: StackUsageSource,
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
    extern_frame_bytes: Option<usize>,
    visiting: &mut BTreeSet<String>,
    memo: &mut BTreeMap<String, usize>,
) -> Result<usize, StackPlanError> {
    if let Some(&cached) = memo.get(name) {
        return Ok(cached);
    }
    if externs.contains(name) {
        return extern_frame_bytes.ok_or_else(|| StackPlanError::UnknownExternal(name.to_owned()));
    }
    if !visiting.insert(name.to_owned()) {
        return Err(StackPlanError::Recursion(name.to_owned()));
    }
    let self_frame = frames.get(name).copied().unwrap_or(0);
    let mut max_child = 0usize;
    if let Some(callees) = edges.get(name) {
        for callee in callees {
            if frames.contains_key(callee) || externs.contains(callee) {
                let child = chain_bytes(
                    callee,
                    frames,
                    edges,
                    externs,
                    extern_frame_bytes,
                    visiting,
                    memo,
                )?;
                max_child = max_child.max(child);
            }
        }
    }
    visiting.remove(name);
    let total = self_frame + max_child;
    memo.insert(name.to_owned(), total);
    Ok(total)
}

/// Parse GCC/Clang `-fstack-usage` `.su` sidecar lines into per-symbol byte counts.
///
/// Format: `<file>:<line>:<col>:<func>\t<bytes>\t<static|dynamic|bounded[,...]>`
/// Fails closed with [`StackPlanError::DynamicStack`] if any function has unbounded dynamic stack.
pub fn parse_stack_usage_su(su_text: &str) -> Result<BTreeMap<String, usize>, StackPlanError> {
    let mut frames = BTreeMap::new();
    for raw_line in su_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split('\t');
        let Some(location) = parts.next() else {
            continue;
        };
        let Some(bytes_str) = parts.next() else {
            continue;
        };
        let qualifier = parts.next().unwrap_or("").trim();
        let symbol = location.rsplit(':').next().unwrap_or(location).trim();
        if symbol.is_empty() {
            continue;
        }
        if qualifier.contains("dynamic") && !qualifier.contains("bounded") {
            return Err(StackPlanError::DynamicStack(symbol.to_owned()));
        }
        let Ok(bytes) = bytes_str.trim().parse::<usize>() else {
            continue;
        };
        let entry = frames.entry(symbol.to_owned()).or_insert(0);
        *entry = (*entry).max(bytes);
    }
    Ok(frames)
}

/// Analyze a PIR module for fixed-stack embedded execution (`R36`), using static estimates.
pub fn plan_embedded_stack(
    module: &PirModule,
    config: StackPlanConfig,
) -> Result<StackPlanReport, StackPlanError> {
    plan_embedded_stack_with_su(module, config, None)
}

fn lookup_su_frame(su_frames: &BTreeMap<String, usize>, name: &str) -> Option<usize> {
    su_frames
        .get(name)
        .or_else(|| su_frames.get(&format!("prpl_fn_{name}")))
        .copied()
}

/// Analyze a PIR module for fixed-stack embedded execution, incorporating real `-fstack-usage`
/// `.su` measurements when available and falling back to conservative static estimates otherwise.
pub fn plan_embedded_stack_with_su(
    module: &PirModule,
    config: StackPlanConfig,
    su_text: Option<&str>,
) -> Result<StackPlanReport, StackPlanError> {
    plan_embedded_stack_with_su_and_extern_budget(module, config, su_text, None)
}

/// Like [`plan_embedded_stack_with_su`], with an optional conservative per-call frame budget
/// (in bytes) for audited board driver `extern fn` hooks that already passed zero-syscall audit.
pub fn plan_embedded_stack_with_su_and_extern_budget(
    module: &PirModule,
    config: StackPlanConfig,
    su_text: Option<&str>,
    extern_frame_bytes: Option<usize>,
) -> Result<StackPlanReport, StackPlanError> {
    let su_frames = match su_text {
        Some(text) => parse_stack_usage_su(text)?,
        None => BTreeMap::new(),
    };
    let source = if su_frames.is_empty() {
        StackUsageSource::StaticEstimate
    } else {
        StackUsageSource::SuSidecar
    };
    let externs: BTreeSet<String> = module.externs.iter().map(|e| e.name.clone()).collect();
    let mut fn_frames = BTreeMap::new();
    let mut edges = BTreeMap::new();
    let align = stack_align(config.arch);
    let aligned_extern = extern_frame_bytes.map(|b| align_up(b, align));
    for f in &module.functions {
        let (static_frame, callees) = scan_function(f, config.arch);
        let measured = lookup_su_frame(&su_frames, &f.name).map_or(0, |b| align_up(b, align));
        fn_frames.insert(f.name.clone(), static_frame.max(measured));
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
            aligned_extern,
            &mut visiting,
            &mut memo,
        )?;
        task_costs.push(cost);
    }
    let su_entry_max = su_frames
        .values()
        .copied()
        .max()
        .map_or(0, |b| align_up(b, align));
    let shared_task_bytes = task_costs
        .iter()
        .copied()
        .max()
        .unwrap_or(0)
        .max(su_entry_max);
    let unshared_sum_bytes: usize = task_costs.iter().sum();
    let ctx = saved_context_bytes(config.arch);
    let levels = config.preemption_levels.max(1);
    let worst_case_bytes = align_up(
        shared_task_bytes * levels + config.max_irq_nesting * ctx + (levels - 1) * ctx,
        align,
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
        source,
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
        let m = lower(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-c11/embedded_stack_sequential_tasks_share_stack_and_preemption_adds.prpl"
        )));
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

    #[test]
    fn su_sidecar_parsing_overrides_frames_and_rejects_dynamic_stack() {
        let m = lower("fn step(x: int): int { return x + 1 }\nfn main(): int { return step(1) }");
        let su = "mcu.embedded.c:10:5:prpl_fn_step\t256\tstatic\nmcu.embedded.c:20:5:prpl_fn_main\t128\tstatic\n";
        let rep = plan_embedded_stack_with_su(
            &m,
            StackPlanConfig {
                arch: EmbeddedArch::ArmCortexM4,
                max_irq_nesting: 1,
                preemption_levels: 1,
                reservation_bytes: 1024,
            },
            Some(su),
        )
        .expect("su plan");
        assert_eq!(rep.source, StackUsageSource::SuSidecar);
        assert!(rep.worst_case_bytes >= 256 + 128 + 64);

        let dyn_su = "mcu.embedded.c:10:5:prpl_fn_step\t64\tdynamic\n";
        assert!(matches!(
            plan_embedded_stack_with_su(
                &m,
                StackPlanConfig {
                    arch: EmbeddedArch::ArmCortexM4,
                    max_irq_nesting: 1,
                    preemption_levels: 1,
                    reservation_bytes: 1024,
                },
                Some(dyn_su),
            ),
            Err(StackPlanError::DynamicStack(sym)) if sym == "prpl_fn_step"
        ));
    }
}
