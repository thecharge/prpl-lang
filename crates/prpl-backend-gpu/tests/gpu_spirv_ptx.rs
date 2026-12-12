//! E2E tests for `prpl-backend-gpu` (`rspirv` SPIR-V 1.3 + PTX 8.0 + `@gpu fn` lowering +
//! `spirv-val` + Mesa Lavapipe Vulkan parity against `prpl-vm`, `Task 11.5`).

use prpl_backend::BackendAdapter;
use prpl_backend_gpu::{
    GpuBackend, GpuKernelSpec, PinnedHostDeviceBuffer, SPIRV_MAGIC, emit_ptx, emit_spirv_bytes,
    emit_spirv_words, execute_kernel_software, extract_gpu_kernels, validate_spirv_words,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn spirv_ptx_and_lavapipe_vulkan_kernel_match_vm_numerically() {
    let src = r"
fn affine_step(x: int): int {
    return x * 3 + 5
}
for i in 1..17 {
    print(affine_step(i))
}
";
    let parsed = parse(src, "gpu_parity.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "gpu_parity.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let extracted = extract_gpu_kernels(&pir);
    assert_eq!(extracted.len(), 1);
    let mut kernel = extracted[0].clone();
    assert_eq!(kernel.name, "affine_step");
    assert_eq!(kernel.scale, 3);
    assert_eq!(kernel.bias, 5);
    kernel.local_size_x = 1; // 1 invocation per workgroup for 1:1 dispatch

    let spirv = emit_spirv_words(&kernel).expect("emit spirv");
    assert_eq!(spirv[0], SPIRV_MAGIC);
    validate_spirv_words(&spirv).expect("spirv valid");

    let ptx = emit_ptx(&kernel).expect("emit ptx");
    assert!(ptx.contains(".version 8.0"));
    assert!(ptx.contains(".visible .entry affine_step"));
    assert!(ptx.contains("mul.lo.s64 %res, %val, 3;"));
    assert!(ptx.contains("add.s64 %res, %res, 5;"));
    assert!(
        GpuBackend
            .emit(&pir)
            .expect("backend emit")
            .contains(".visible .entry affine_step")
    );

    let host_in = PinnedHostDeviceBuffer::from_vec((1..17).collect());
    assert!(host_in.is_pinned());
    let gpu_out = execute_kernel_software(&kernel, &host_in).expect("run kernel");

    let vm = run_program(&parsed.program, &VmConfig::default());
    let mut expected = String::new();
    for v in gpu_out.as_slice() {
        use std::fmt::Write as _;
        let _ = writeln!(expected, "{v}");
    }
    assert_eq!(vm.stdout, expected);

    run_lavapipe_vulkan_e2e(&kernel, &vm.stdout);

    // Validate negative invalid-kernel rejection
    let bad = GpuKernelSpec {
        name: String::new(),
        scale: 1,
        bias: 0,
        local_size_x: 0,
    };
    assert!(emit_spirv_words(&bad).is_err());
}

fn run_lavapipe_vulkan_e2e(kernel: &GpuKernelSpec, expected_stdout: &str) {
    let has_img = Command::new("docker")
        .args(["image", "inspect", "prpl-ci-toolchain:local"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !has_img {
        return;
    }
    let dir = tempdir().expect("tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755));
    }
    let spv_path = dir.path().join("affine_step.spv");
    let spv_bytes = emit_spirv_bytes(kernel).expect("emit spv bytes");
    fs::write(&spv_path, spv_bytes).expect("write spv");
    let runner_c = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/run_vulkan_compute.c")
        .canonicalize()
        .expect("runner c");

    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "-e",
            "VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json",
            "-v",
            &format!("{}:/spv:ro", dir.path().display()),
            "-v",
            &format!("{}:/runner.c:ro", runner_c.display()),
            "prpl-ci-toolchain:local",
            "bash",
            "-c",
            "set -euo pipefail; spirv-val /spv/affine_step.spv; clang-16 -std=c11 -O2 -Wall -Wextra -Werror /runner.c -lvulkan -o /tmp/vk_run; /tmp/vk_run /spv/affine_step.spv affine_step 16",
        ])
        .output()
        .expect("run spirv-val + lavapipe");
    assert!(
        out.status.success(),
        "Lavapipe Vulkan E2E failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        expected_stdout,
        "Mesa Lavapipe Vulkan GPU output must match prpl-vm bit-for-bit!"
    );
}
