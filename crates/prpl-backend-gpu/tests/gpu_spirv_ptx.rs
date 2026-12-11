//! E2E tests for `prpl-backend-gpu` SPIR-V & PTX emission and `prpl-vm` numerical parity (`Task 11.5`).

use prpl_backend::BackendAdapter;
use prpl_backend_gpu::{
    GpuBackend, GpuKernelSpec, PinnedHostDeviceBuffer, SPIRV_MAGIC, emit_ptx, emit_spirv_words,
    execute_kernel_software, validate_spirv_words,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};

#[test]
fn spirv_ptx_and_software_kernel_match_vm_numerically() {
    let kernel = GpuKernelSpec {
        name: "affine_step".to_owned(),
        scale: 3,
        bias: 5,
        local_size_x: 64,
    };
    let spirv = emit_spirv_words(&kernel).expect("emit spirv");
    assert_eq!(spirv[0], SPIRV_MAGIC);
    validate_spirv_words(&spirv).expect("spirv valid");

    let ptx = emit_ptx(&kernel).expect("emit ptx");
    assert!(ptx.contains(".version 8.0"));
    assert!(ptx.contains(".visible .entry affine_step"));
    assert!(ptx.contains("mul.lo.s64 %res, %val, 3;"));
    assert!(ptx.contains("add.s64 %res, %res, 5;"));

    let host_in = PinnedHostDeviceBuffer::from_vec(vec![1, 2, 3, 4]);
    assert!(host_in.is_pinned());
    let gpu_out = execute_kernel_software(&kernel, &host_in).expect("run kernel");
    assert_eq!(gpu_out.as_slice(), &[8, 11, 14, 17]);

    // Compare numerically against PRPL Tier-0 VM
    let src = r"
fn affine_step(x: int): int {
    return x * 3 + 5
}
for i in 1..5 {
    print(affine_step(i))
}
";
    let parsed = parse(src, "gpu_parity.prpl");
    let checked = check_program(&parsed.program, "gpu_parity.prpl");
    let pir = lower_program(&parsed.program, &checked);
    assert!(
        GpuBackend
            .emit(&pir)
            .expect("backend emit")
            .contains(".visible .entry affine_step")
    );

    let vm = run_program(&parsed.program, &VmConfig::default());
    let mut expected = String::new();
    for v in gpu_out.as_slice() {
        use std::fmt::Write as _;
        let _ = writeln!(expected, "{v}");
    }
    assert_eq!(vm.stdout, expected);
}
