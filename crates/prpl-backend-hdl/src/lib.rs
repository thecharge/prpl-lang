#![forbid(unsafe_code)]
//! Isolated `ts2v`-aligned FPGA/ASIC `SystemVerilog` backend (`Task 9.8`).
//!
//! Accepts pluggable hardware manifests (`hw/boards/*.toml`, `ts2v` `*.board.json`,
//! `hw/ips/*.toml`, `hw/pdks/*.toml`) and emits deterministic IEEE 1800-2017 `SystemVerilog`
//! plus SVA / `SymbiYosys` `.sby` formal verification scripts.
//!
//! Static fail-closed safety passes run before code emission:
//! - Latch-free `always_comb` completeness check (`HDL001`)
//! - Tarjan SCC combinational-loop detection (`HDL002`)
//! - `Clock<D>` clock-domain crossing (CDC) verification (`HDL003`)
//!
//! Zero EDA tools are bundled; external verification uses open-source `oss-cad-suite`.

pub mod checks;
pub mod emit_sv;
pub mod ir;
mod lower_expr;
mod lower_prove;
pub mod lower_prpl;
mod lower_stmt;
pub mod manifests;

pub use checks::{
    check_clock_domain_crossings, check_comb_loops_tarjan, check_latch_free, verify_hdl_module,
};
pub use emit_sv::{HdlArtifactBundle, emit_symbiyosys_sby, emit_systemverilog};
pub use ir::{
    CdcSyncKind, ClockDomain, HdlAlwaysComb, HdlAlwaysFf, HdlCdcSynchronizer, HdlCombBranch,
    HdlDiagnostic, HdlModule, HdlPort, HdlSignal, HdlSvaProperty, PortDir,
};
pub use lower_prpl::{
    FsmEncoding, MemoryResource, infer_fsm_encoding, infer_memory_resource, infer_range_bit_width,
    lower_prpl_program, lower_prpl_source,
};
pub use manifests::{
    HwBoardManifest, HwIpManifest, HwPdkManifest, load_hw_board_toml, load_hw_ip_toml,
    load_hw_pdk_toml, load_ts2v_board_json,
};

use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Parse natural decorator-free PRPL source, lower to [`HdlModule`], run all static
/// HDL safety checks (latch-free, Tarjan comb-loop, `Clock<D>` CDC), and emit deterministic
/// IEEE 1800-2017 `SystemVerilog` + SVA + `SymbiYosys` `.sby`.
pub fn emit_from_prpl_source(
    module_name: &str,
    source: &str,
    board: Option<&HwBoardManifest>,
    bmc_depth: u32,
) -> Result<HdlArtifactBundle, Vec<HdlDiagnostic>> {
    let module = lower_prpl_source(module_name, source)?;
    compile_hdl_module(&module, board, bmc_depth)
}

/// Verify `module` with all static HDL safety passes and emit deterministic `SystemVerilog`
/// and a `SymbiYosys` `.sby` verification script.
pub fn compile_hdl_module(
    module: &HdlModule,
    board: Option<&HwBoardManifest>,
    bmc_depth: u32,
) -> Result<HdlArtifactBundle, Vec<HdlDiagnostic>> {
    verify_hdl_module(module)?;
    let sv_source = emit_systemverilog(module, board);
    let sv_sha256 = sha256_hex(sv_source.as_bytes());
    let sv_filename = format!("{}.sv", module.name);
    let sby_script = emit_symbiyosys_sby(module, &sv_filename, bmc_depth);
    let clock_domains: BTreeSet<String> = module.clocks.iter().map(|c| c.0.clone()).collect();
    Ok(HdlArtifactBundle {
        module_name: module.name.clone(),
        sv_source,
        sv_sha256,
        sby_script,
        clock_domains,
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}
