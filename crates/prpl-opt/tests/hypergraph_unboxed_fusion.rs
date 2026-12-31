//! Integration tests for Task 16.12: hypergraph-fed unboxed loop fusion & bounds elision
//! (`HGRAPH-04`) on the matched Annex H kernel benchmark (`benchmarks/hypergraph_compiler/prpl/kernels.prpl`).

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_opt::facts::ExternalSummaries;
use prpl_opt::hypergraph_fusion::optimize_with_hypergraph_fusion;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;

const KERNELS_PRPL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../benchmarks/hypergraph_compiler/prpl/kernels.prpl"
));

#[test]
fn annex_h_kernels_elide_all_21_bounds_checks_with_zero_fallbacks_and_bit_exact_parity() {
    let driver_src = format!(
        "{KERNELS_PRPL}\n\
         print(stream_eager(256, 17, 1))\n\
         print(stream_fused(256, 17, 1))\n\
         print(graph_scan(128, 17, 8))\n\
         print(graph_csr(128, 17, 8))\n"
    );
    let parsed = parse(&driver_src, "kernels.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "kernels.prpl");
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    let (fused_pir, report) = optimize_with_hypergraph_fusion(&pir, &ExternalSummaries::new())
        .expect("hypergraph fusion");

    assert_eq!(
        report.eager_pipelines_fused, 1,
        "stream_eager pipeline must fuse into unboxed loop"
    );
    assert_eq!(
        report.bounds_sites_total, 21,
        "expected all 21 BoundsCheckElision sites on Annex H kernels"
    );
    assert_eq!(
        report.bounds_sites_elided, 21,
        "all 21 BoundsCheckElision sites must elide"
    );
    assert_eq!(
        report.bounds_sites_fallback, 0,
        "must have 0 BoundsCheckElision fallbacks"
    );

    // Bit-exact VM oracle parity against both unoptimized C11 and hypergraph-fused C11.
    let vm_out = run_program(&parsed.program, &VmConfig::default());
    assert!(vm_out.fault.is_none(), "vm fault: {:?}", vm_out.fault);
    let vm_lines: Vec<String> = vm_out.stdout.lines().map(str::to_owned).collect();
    assert_eq!(vm_lines.len(), 4);
    assert_eq!(vm_lines[0], vm_lines[1], "stream_eager == stream_fused");
    assert_eq!(vm_lines[2], vm_lines[3], "graph_scan == graph_csr");

    // Bit-exact C11 native parity (both unoptimized and hypergraph-fused PIR).
    let dir = tempfile::tempdir().expect("tempdir");
    for (label, module) in [("orig", &pir), ("fused", &fused_pir)] {
        let c_code = emit_c11(module, None).expect("emit_c11");
        let bin = dir.path().join(format!("kernels_{label}"));
        compile_c11_to_binary(&c_code, &bin).expect("compile_c11");
        let output = Command::new(&bin).output().expect("run c11 binary");
        assert!(output.status.success(), "c11 {label} failed: {output:?}");
        let c11_lines: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            c11_lines, vm_lines,
            "C11 ({label}) output must match VM bit-for-bit"
        );
    }
}

#[test]
fn unproven_index_or_mutated_length_array_fails_closed() {
    let src = "fn unsafe_idx(n: int, k: int): int {\n\
               let mut xs = for i in 0..n { yield i }\n\
               xs.push(1)\n\
               return xs[k]\n\
               }\n";
    let parsed = parse(src, "unsafe_idx.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "unsafe_idx.prpl");
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    let (_, report) =
        optimize_with_hypergraph_fusion(&pir, &ExternalSummaries::new()).expect("analyze");
    assert_eq!(report.bounds_sites_total, 1);
    assert_eq!(report.bounds_sites_elided, 0);
    assert_eq!(report.bounds_sites_fallback, 1);
}
