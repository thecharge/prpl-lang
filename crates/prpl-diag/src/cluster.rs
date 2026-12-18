//! Diagnostics for cluster settings.

use crate::Diagnostic;

/// Unknown backend.
pub fn unknown_backend(source: &str, backend: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("unknown memory backend '{backend}'"),
        "Valid memory backends are tree, slab, auto, and fixed_slab.",
        "Set memory.backend to tree, slab, auto, or fixed_slab.",
    )
}

/// Package backend.
pub fn package_backend(source: &str, b: &str, pkg: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("unknown memory backend '{b}' for package '{pkg}'"),
        "Per-package overrides must use tree, slab, auto, or fixed_slab.",
        format!("Fix [memory.packages] {pkg} in cluster.toml."),
    )
}

/// Spill mode.
pub fn spill_mode(source: &str, mode: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("invalid spill mode '{mode}'"),
        "Memory spill must be disk or none.",
        "Set memory.spill to \"disk\" or \"none\".",
    )
}

/// Zero storage budget.
pub fn zero_storage_budget(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        "zero-storage mode requires a memory budget",
        "When spill is none, cluster.toml must declare memory.budget.",
        "Add budget = \"512MB\" under [memory] in cluster.toml.",
    )
}

/// Invalid budget.
pub fn invalid_budget(source: &str, budget: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("invalid memory budget '{budget}'"),
        "Budget must be a positive number with B, KB, MB, or GB unit.",
        "Write a budget like \"512MB\" or \"4GB\".",
    )
}

/// Pointer width.
pub fn pointer_width(source: &str, bits: u8) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("invalid pointer_bits {bits}"),
        "Pointer width must be 32 or 64.",
        "Set memory.pointer_bits to 32 or 64.",
    )
}

/// Scheduler mode.
pub fn scheduler_mode(source: &str, mode: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("invalid scheduler mode '{mode}'"),
        "Scheduler mode must be work_stealing or pinned.",
        "Set scheduler.mode to work_stealing or pinned.",
    )
}

/// Scheduler cores.
pub fn scheduler_cores(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        "scheduler.cores cannot be 0",
        "At least one worker core is required.",
        "Set scheduler.cores to 1 or greater.",
    )
}

/// Otel mode.
pub fn otel_mode(source: &str, mode: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("invalid otel mode '{mode}'"),
        "OpenTelemetry mode must be off, file, or stream.",
        "Set otel.mode to off, file, or stream.",
    )
}

/// Missing stage nodes.
pub fn missing_stage_nodes(source: &str, stage_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("stage '{stage_name}' has no nodes"),
        "Every configured @stage requires at least one target node.",
        format!("Add nodes = [\"host:port\"] under [stages.{stage_name}]."),
    )
}

/// Stage transport.
pub fn stage_transport(source: &str, transport: &str, stage_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E045,
        source,
        1,
        format!("invalid transport '{transport}' for stage '{stage_name}'"),
        "Valid transports are auto, shm, gpu, rdma, quic, and tcp.",
        "Set stage transport to auto or a supported protocol.",
    )
}
