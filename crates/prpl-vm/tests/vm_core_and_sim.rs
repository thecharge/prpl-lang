//! Core evaluator (`Task 5.4`) and simulated memory/cluster (`Task 5.5`) tests for `prpl-vm`.

use prpl_syntax::parse;
use prpl_vm::{
    ClusterSimulator, NodeError, RegionStatus, SimulatedAllocator, SlotState, VmConfig, run_program,
};

fn run_src(src: &str) -> prpl_vm::VmOutcome {
    let parsed = parse(src, "test.prpl");
    assert!(parsed.diags.is_empty(), "parse failed: {:?}", parsed.diags);
    run_program(&parsed.program, &VmConfig::default())
}

#[test]
fn defer_unwinds_in_lifo_order_on_early_return() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_core_and_sim_defer_unwinds_in_lifo_order_on_early_return.prpl"
    ));
    let out = run_src(src);
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "body\nsecond\nfirst\n42\n");
}

#[test]
fn or_and_enum_is_destructuring_work() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_core_and_sim_or_and_enum_is_destructuring_work.prpl"
    ));
    let out = run_src(src);
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "12\nbad:nope\n");
}

#[test]
fn cap_loop_preserves_input_order_and_ring_board_work() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_core_and_sim_cap_loop_preserves_input_order_and_ring_board_wo.prpl"
    ));
    let out = run_src(src);
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "[10, 20, 30, 40]\n2\n7\nv\n");
}

#[test]
fn lazy_generator_stops_after_take_and_unwinds_defer() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_core_and_sim_lazy_generator_stops_after_take_and_unwinds_defe.prpl"
    ));
    let out = run_src(src);
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "closed\n[6, 12, 18]\n");
}

#[test]
fn as_validation_reports_field_paths_and_applies_defaults() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_core_and_sim_as_validation_reports_field_paths_and_applies_de.prpl"
    ));
    let out = run_src(src);
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "Ada:36:unknown\nfalse\nage\n1\n");
}

#[test]
fn mem_limit_catches_memory_error_and_probe_counts_steps_and_bytes() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_core_and_sim_mem_limit_catches_memory_error_and_probe_counts_.prpl"
    ));
    let out = run_src(src);
    assert_eq!(out.exit_code, 0);
    // Two budget strings and one successfully allocated 40-byte string.
    assert_eq!(out.stdout, "false\ntrue\n19\ntrue\ntrue\n94\n");
}

#[test]
fn runtime_fault_codes_f001_through_f008() {
    // F001: assert failure
    let f1 = run_src("assert(false, `boom`)");
    assert_eq!(f1.exit_code, 2);
    assert_eq!(f1.fault.as_ref().map(|f| f.code), Some("F001"));

    // F002: integer overflow
    let f2 = run_src("let x = 9223372036854775807 + 1");
    assert_eq!(f2.exit_code, 2);
    assert_eq!(f2.fault.as_ref().map(|f| f.code), Some("F002"));

    // F003: index out of bounds
    let f3 = run_src("let xs = [1, 2]\nlet y = xs[5]");
    assert_eq!(f3.exit_code, 2);
    assert_eq!(f3.fault.as_ref().map(|f| f.code), Some("F003"));

    // F004: division by zero
    let f4 = run_src("let z = div(10, 0)");
    assert_eq!(f4.exit_code, 2);
    assert_eq!(f4.fault.as_ref().map(|f| f.code), Some("F004"));

    // F006: step limit exceeded
    let prog6 = parse("for {}", "inf.prpl").program;
    let f6 = run_program(
        &prog6,
        &VmConfig {
            max_steps: 20,
            ..VmConfig::default()
        },
    );
    assert_eq!(f6.exit_code, 2);
    assert_eq!(f6.fault.as_ref().map(|f| f.code), Some("F006"));

    // F007: IO forbidden inside @unit
    let prog7 = parse("let _ = read(`x.csv`)", "io.prpl").program;
    let f7 = run_program(
        &prog7,
        &VmConfig {
            forbid_io: true,
            ..VmConfig::default()
        },
    );
    assert_eq!(f7.exit_code, 2);
    assert_eq!(f7.fault.as_ref().map(|f| f.code), Some("F007"));

    // F008: global memory budget exceeded outside mem.limit
    let prog8 = parse("let s = `0123456789abcdef`", "oom.prpl").program;
    let f8 = run_program(
        &prog8,
        &VmConfig {
            global_mem_budget: Some(4),
            ..VmConfig::default()
        },
    );
    assert_eq!(f8.exit_code, 2);
    assert_eq!(f8.fault.as_ref().map(|f| f.code), Some("F008"));
}

#[test]
fn simulated_allocator_clock_spill_reload_no_spill_wipe_and_p99() {
    let mut alloc = SimulatedAllocator::new(8, 8192, true);
    let r_spillable = alloc.open_region("app", false);
    let r_secret = alloc.open_region("auth", true);

    let s1 = alloc.alloc_slot(r_spillable, 4096, false).unwrap();
    let s2 = alloc.alloc_slot(r_secret, 2048, true).unwrap();
    assert_eq!(alloc.slots[s2].state, SlotState::Pinned);

    // Pause spillable region so CLOCK sweep can evict it when budget fills.
    alloc.pause_region(r_spillable);
    let r_active = alloc.open_region("worker", false);
    let _s3 = alloc.alloc_slot(r_active, 4096, false).unwrap();

    assert_eq!(alloc.slots[s1].state, SlotState::Spilled);
    assert_eq!(alloc.regions[&r_spillable].status, RegionStatus::Spilled);

    // Touching spilled slot reloads whole region.
    alloc.touch_slot(s1).unwrap();
    assert_eq!(alloc.slots[s1].state, SlotState::Live);

    // Freeing NO_SPILL region sets zero_wiped.
    alloc.free_region(r_secret);
    assert!(alloc.regions[&r_secret].zero_wiped);

    let prof = alloc.slot_profile();
    assert_eq!(prof.spill_events, 1);
    assert_eq!(prof.reload_events, 1);
    assert!(prof.p99_pause_us >= 40);
    assert!(prof.p999_pause_us >= prof.p99_pause_us);
}

#[test]
fn cluster_simulator_is_deterministic_and_models_partition_and_timeout() {
    let mut sim_a = ClusterSimulator::new(42, 10, 50);
    let mut sim_b = ClusterSimulator::new(42, 10, 50);

    let seq_a: Vec<_> = (0..10)
        .map(|_| sim_a.send_stage("rank", "node-2"))
        .collect();
    let seq_b: Vec<_> = (0..10)
        .map(|_| sim_b.send_stage("rank", "node-2"))
        .collect();
    assert_eq!(seq_a, seq_b);
    assert!(
        seq_a
            .iter()
            .any(|r| matches!(r, Err(NodeError::Timeout(_))))
    );
    assert!(seq_a.iter().any(Result::is_ok));
    assert_eq!(sim_a.clock_ms, sim_b.clock_ms);

    sim_a.partition_node("node-3");
    assert!(matches!(
        sim_a.send_stage("rank", "node-3"),
        Err(NodeError::Partitioned(_))
    ));
    sim_a.heal_node("node-3");
    let mut no_drop = ClusterSimulator::new(7, 5, 0);
    no_drop.partition_node("node-3");
    no_drop.heal_node("node-3");
    assert!(no_drop.send_stage("rank", "node-3").is_ok());
}

#[test]
fn fixed_server_in_the_vm_is_a_recoverable_native_only_error() {
    let raw = prpl_syntax::parse(
        "use `std/http`\nprint(http.serve_fixed(8080, `/ping`, `pong`))",
        "no_socket.prpl",
    );
    assert!(raw.diags.is_empty());
    let fault = run_program(&raw.program, &VmConfig::default());
    assert_eq!(
        fault.stdout,
        "HttpError(http.serve_fixed requires native Linux)\n"
    );
    let parsed = prpl_syntax::parse(
        "use `std/http`\nlet rc = http.serve_fixed(8080, `/ping`, `pong`) or 42\nprint(rc)",
        "no_socket.prpl",
    );
    assert!(parsed.diags.is_empty());
    let out = prpl_vm::run_program(&parsed.program, &prpl_vm::VmConfig::default());
    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, "42\n");
}

#[test]
fn document_validation_distinguishes_empty_missing_null_and_union_members() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_core_and_sim_document_validation_distinguishes_empty_missing_.prpl"
    ));
    let out = run_src(src);
    assert_eq!(out.exit_code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "hello\nno matching union member\n//42\nnull\nremoved\n"
    );
}

#[test]
fn allocation_cannot_wrap_the_largest_budget() {
    let mut allocator = SimulatedAllocator::new(2, u64::MAX, false);
    let id = allocator.open_region("full", false);
    allocator.alloc_slot(id, u64::MAX, true).unwrap();
    assert_eq!(allocator.alloc_slot(id, 1, false), Err("F008"));
    assert_eq!(allocator.live_ram_bytes(), u64::MAX);
    allocator.free_region(id);
    let next = allocator.open_region("next", false);
    assert!(allocator.alloc_slot(next, 1, false).is_ok());
}

#[test]
fn impossible_request_leaves_spill_candidates_untouched() {
    let mut allocator = SimulatedAllocator::new(2, 100, true);
    let id = allocator.open_region("paused", false);
    let slot = allocator.alloc_slot(id, 95, false).unwrap();
    allocator.pause_region(id);
    let next = allocator.open_region("next", false);
    assert_eq!(allocator.alloc_slot(next, 101, false), Err("F008"));
    assert_eq!(allocator.slots[slot].state, SlotState::Live);
    assert!(allocator.alloc_slot(next, 5, false).is_ok());
}
#[test]
fn disabled_spill_keeps_a_paused_region_live() {
    let mut allocator = SimulatedAllocator::new(2, 100, false);
    let first = allocator.open_region("first", false);
    allocator.alloc_slot(first, 90, false).unwrap();
    allocator.pause_region(first);
    let second = allocator.open_region("second", false);
    assert_eq!(allocator.alloc_slot(second, 20, false), Err("F008"));
    assert_eq!(allocator.slots[0].state, prpl_vm::SlotState::Live);
    allocator.free_region(first);
    assert!(allocator.alloc_slot(second, 20, false).is_ok());
}
