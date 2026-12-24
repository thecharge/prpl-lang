//! E2E tests for `prpl-backend-gpu` (`rspirv` SPIR-V 1.3 + PTX 8.0 + `@gpu fn` lowering +
//! `spirv-val` + Mesa Lavapipe Vulkan parity against `prpl-vm`, `Task 11.5`, `Task 15.7`, `Task 15.8`).

use prpl_backend::BackendAdapter;
use prpl_backend_gpu::{
    GpuBackend, GpuKernelKind, GpuKernelSpec, HostStagingBuffer, SPIRV_MAGIC, emit_ptx,
    emit_spirv_bytes, emit_spirv_words, execute_affine_software, execute_saxpy_f32_software,
    extract_gpu_kernels, validate_spirv_words,
};
use prpl_check::{
    ClusterConfig, WaitKind, check_compliance_and_security_at_level, check_memory_boundaries,
    check_program, check_soundness_passes,
};
use prpl_pir::lower_program;
use prpl_pkg::{ComplianceConfig, check_package_graph};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::collections::BTreeMap;
use std::fs;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn spirv_ptx_and_lavapipe_vulkan_affine_and_saxpy_match_vm() {
    let (affine_kernel, expected_affine) = build_and_verify_affine_kernel();
    let (saxpy_kernel, expected_saxpy) = build_and_verify_saxpy_kernel();
    run_lavapipe_vulkan_e2e(
        &affine_kernel,
        &saxpy_kernel,
        &expected_affine,
        &expected_saxpy,
    );
}

fn assert_affine_ptx(ptx: &str) {
    for needle in [
        ".version 7.0",
        ".target sm_52",
        ".reqntid 64, 1, 1",
        "mov.u32 %block, %ctaid.x;",
        "mov.u32 %width, %ntid.x;",
        "mov.u32 %thread, %tid.x;",
        "mad.lo.u32 %gid, %block, %width, %thread;",
        ".visible .entry affine_step",
        "mul.lo.s64 %res, %val, 3;",
        "add.s64 %res, %res, 5;",
    ] {
        assert!(ptx.contains(needle), "missing `{needle}` in PTX");
    }
}

fn build_and_verify_affine_kernel() -> (GpuKernelSpec, String) {
    let affine_src = r"
@gpu
fn affine_step(x: int): int {
    return x * 3 + 5
}
for i in 1..17 {
    print(affine_step(i))
}
";
    let parsed = parse(affine_src, "gpu_parity.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "gpu_parity.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let extracted = extract_gpu_kernels(&pir).expect("extract affine @gpu kernel");
    assert_eq!(extracted.len(), 1);
    let kernel = extracted[0].clone();
    assert_eq!(kernel.name, "affine_step");
    assert_eq!(kernel.kind, GpuKernelKind::AffineI64 { scale: 3, bias: 5 });
    assert_eq!(kernel.local_size_x, 64);

    let spirv = emit_spirv_words(&kernel).expect("emit spirv");
    assert_eq!(spirv[0], SPIRV_MAGIC);
    validate_spirv_words(&spirv).expect("spirv valid");

    assert_affine_ptx(&emit_ptx(&kernel).expect("emit ptx"));
    assert_eq!(GpuBackend.emit(&pir).unwrap(), emit_ptx(&kernel).unwrap());
    assert!(
        GpuBackend
            .emit(&pir)
            .expect("backend emit")
            .contains(".visible .entry affine_step")
    );

    let host_in = HostStagingBuffer::from_vec((1..17).collect());
    let gpu_out = execute_affine_software(&kernel, &host_in).expect("run kernel");
    let vm = run_program(&parsed.program, &VmConfig::default());
    let mut expected_affine = String::new();
    for v in gpu_out.as_slice() {
        use std::fmt::Write as _;
        let _ = writeln!(expected_affine, "{v}");
    }
    assert_eq!(vm.stdout, expected_affine);
    (kernel, expected_affine)
}

fn build_and_verify_saxpy_kernel() -> (GpuKernelSpec, String) {
    let saxpy_src = r"
use `std/gpu`
@gpu
@allow_mutation(`the kernel writes its output buffer`)
export fn saxpy(i: u32, a: f32, x: f32[], mut y: f32[]) {
    y[i] = a * x[i] + y[i]
}
@allow_mutation(`the output buffer`)
let mut y = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]
let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0]
gpu.run(saxpy, 16, 2.0, x, y)
for v in y {
    print(v)
}
";
    let saxpy_parsed = parse(saxpy_src, "saxpy.prpl");
    assert!(saxpy_parsed.diags.is_empty(), "{:?}", saxpy_parsed.diags);
    let (_, saxpy_comp_diags) = check_compliance_and_security_at_level(
        &saxpy_parsed.program,
        &ComplianceConfig::default(),
        3,
        "saxpy.prpl",
    );
    assert!(saxpy_comp_diags.is_empty(), "{saxpy_comp_diags:?}");
    let saxpy_checked = check_program(&saxpy_parsed.program, "saxpy.prpl");
    let saxpy_pir = lower_program(&saxpy_parsed.program, &saxpy_checked);
    assert!(
        saxpy_pir.functions[0].is_gpu,
        "@gpu export fn must set is_gpu"
    );

    let saxpy_kernels = extract_gpu_kernels(&saxpy_pir).expect("extract saxpy");
    assert_eq!(saxpy_kernels.len(), 1);
    let saxpy_kernel = saxpy_kernels[0].clone();
    assert_eq!(saxpy_kernel.name, "saxpy");
    assert_eq!(saxpy_kernel.kind, GpuKernelKind::SaxpyF32);

    let saxpy_spv = emit_spirv_words(&saxpy_kernel).expect("emit saxpy spirv");
    validate_spirv_words(&saxpy_spv).expect("saxpy spirv valid");
    let saxpy_ptx = emit_ptx(&saxpy_kernel).expect("emit saxpy ptx");
    assert!(saxpy_ptx.contains(".reqntid 64, 1, 1"));
    assert!(saxpy_ptx.contains("mad.lo.u32 %gid, %block, %width, %thread;"));
    assert!(saxpy_ptx.contains("mul.f32 %res, %a, %xv;"));
    assert!(saxpy_ptx.contains("add.f32 %res, %res, %yv;"));

    let mut y_stage = HostStagingBuffer::from_vec(vec![1.0_f32; 16]);
    let x_stage = HostStagingBuffer::from_vec((1_u16..=16).map(f32::from).collect());
    execute_saxpy_f32_software(2.0, &x_stage, &mut y_stage).expect("saxpy software");
    let saxpy_vm = run_program(&saxpy_parsed.program, &VmConfig::default());
    let mut expected_saxpy = String::new();
    for v in y_stage.as_slice() {
        use std::fmt::Write as _;
        let _ = writeln!(expected_saxpy, "{v:.1}");
    }
    assert_eq!(saxpy_vm.stdout, expected_saxpy);
    (saxpy_kernel, expected_saxpy)
}

#[test]
fn rejects_missing_or_unsupported_gpu_kernels_and_bad_spirv() {
    let no_gpu = parse("fn plain(x: int): int { return x * 3 + 5 }\n", "plain.prpl");
    let checked = check_program(&no_gpu.program, "plain.prpl");
    let pir = lower_program(&no_gpu.program, &checked);
    assert!(
        GpuBackend.emit(&pir).is_err(),
        "must reject module with no @gpu functions instead of emitting fake 2*x+1 fallback"
    );

    let unsupported = parse(
        "@gpu\nfn branchy(x: int): int {\n    if x > 0 {\n        return 1\n    }\n    return 2\n}\n",
        "branchy.prpl",
    );
    let checked2 = check_program(&unsupported.program, "branchy.prpl");
    let pir2 = lower_program(&unsupported.program, &checked2);
    let err = GpuBackend
        .emit(&pir2)
        .expect_err("must reject unsupported @gpu kernel body");
    assert!(err.contains("unsupported @gpu kernel"), "{err}");

    assert!(validate_spirv_words(&[SPIRV_MAGIC, 0x0001_0300, 0, 0, 0]).is_err());
    assert!(validate_spirv_words(&[SPIRV_MAGIC, 0x0001_0300, 0, 10, 1]).is_err());
    assert!(validate_spirv_words(&[SPIRV_MAGIC, 0x0001_0300, 0, 10, 0]).is_err());
    assert!(emit_spirv_words(&GpuKernelSpec::affine_i64("", 1, 0, 0)).is_err());
}

#[test]
fn gpu_frontend_purity_mutual_recursion_wait_and_capabilities() {
    let cases = [
        (
            "@gpu\nexport fn bad_str(i: u32) {\n    let s = `hi`\n}\n",
            "heap string",
        ),
        (
            "@gpu\nfn bad_defer(i: u32) {\n    defer abs(-1)\n}\n",
            "defer",
        ),
        ("@gpu\nfn bad_exit(i: u32) {\n    exit `boom`\n}\n", "exit"),
        (
            "@gpu\nfn bad_lambda(i: u32) {\n    let f = (x: int) => x + 1\n}\n",
            "closure",
        ),
        (
            "@gpu\nfn bad_slice(i: u32, xs: int[]) {\n    let sub = xs[0:2]\n}\n",
            "slice",
        ),
        (
            "@allow_unsafe(`ffi`)\nextern fn c_ext(x: int): int\n@gpu\nfn bad_ext(i: int): int {\n    return c_ext(i)\n}\n",
            "extern fn",
        ),
        (
            "fn helper(x: int) {\n    print(x)\n}\n@gpu\nfn bad_trans(i: int) {\n    helper(i)\n}\n",
            "IO, wait, or heap",
        ),
        (
            "fn ping(x: int): int {\n    return pong(x)\n}\nfn pong(x: int): int {\n    return ping(x)\n}\n@gpu\nfn bad_mutrec(i: int): int {\n    return ping(i)\n}\n",
            "recursion",
        ),
        (
            "use `std/gpu`\nfn host_only(i: int) {\n    let a = i + 1\n}\ngpu.run(host_only, 2)\n",
            "marked @gpu",
        ),
    ];
    for (src, needle) in cases {
        let parsed = parse(src, "neg.prpl");
        assert!(
            parsed.diags.is_empty(),
            "parse failed for {src}: {:?}",
            parsed.diags
        );
        let (_, diags) = check_compliance_and_security_at_level(
            &parsed.program,
            &ComplianceConfig::default(),
            2,
            "neg.prpl",
        );
        assert!(
            diags
                .iter()
                .any(|d| d.code == "E022" && d.message.contains(needle)),
            "expected E022 containing '{needle}' for:\n{src}\ngot: {diags:?}"
        );
    }

    // gpu.run marks caller as WaitKind::MayWait (S-L3-6)
    verify_gpu_wait_soundness_and_capabilities();
}

fn verify_gpu_wait_soundness_and_capabilities() {
    let wait_src = r"
use `std/gpu`
@gpu
fn k(i: int) {
    let a = i + 1
}
fn driver() {
    gpu.run(k, 4)
}
";
    let wp = parse(wait_src, "wait.prpl");
    let mem = check_memory_boundaries(
        &wp.program,
        &ClusterConfig::default(),
        &BTreeMap::new(),
        "wait.prpl",
    );
    assert_eq!(mem.wait_effects.get("driver"), Some(&WaitKind::MayWait));
    let wc = check_program(&wp.program, "wait.prpl");
    let wpir = lower_program(&wp.program, &wc);
    let drv = wpir.functions.iter().find(|f| f.name == "driver").unwrap();
    assert_eq!(drv.wait_kind, WaitKind::MayWait);

    // Ghost gpu.map rejected by soundness
    let map_src = "use `std/gpu`\ngpu.map(1)\n";
    let mp = parse(map_src, "map.prpl");
    let sdiags = check_soundness_passes(&mp.program, "map.prpl");
    assert!(
        sdiags.iter().any(|d| d.code == "E002"),
        "expected E002 for removed gpu.map, got {sdiags:?}"
    );

    // std/gpu without capabilities.gpu = true in pkg.toml emits E015
    let tmp = tempdir().expect("tmp");
    fs::write(
        tmp.path().join("pkg.toml"),
        include_str!("fixtures/manifests/empty-capabilities.toml"),
    )
    .expect("pkg.toml");
    let entry = tmp.path().join("main.prpl");
    fs::write(&entry, "use `std/gpu`\n").expect("main.prpl");
    let ep = parse("use `std/gpu`\n", &entry.display().to_string());
    let gdiags = check_package_graph(&entry, &ep.program);
    assert!(
        gdiags
            .iter()
            .any(|d| d.code == "E015" && d.message.contains("gpu")),
        "expected E015 for std/gpu without capabilities.gpu, got {gdiags:?}"
    );

    // VM faults cleanly on negative count or non-@gpu kernel
    let neg_cnt = parse(
        "use `std/gpu`\n@gpu\nfn k(i: int) { let a = i }\ngpu.run(k, -1)\n",
        "neg_cnt.prpl",
    );
    let vm_out = run_program(&neg_cnt.program, &VmConfig::default());
    assert_ne!(vm_out.exit_code, 0, "negative gpu.run count must fault");
}

fn lavapipe_image() -> String {
    let config =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docker/toolchain-image");
    let result = Command::new(config)
        .output()
        .expect("read toolchain configuration");
    assert!(result.status.success());
    let image = std::str::from_utf8(&result.stdout)
        .expect("image name")
        .trim();
    let has_img = Command::new("docker")
        .args(["image", "inspect", image])
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(
        has_img,
        "{image} Docker image is required for spirv-val + Mesa Lavapipe Vulkan E2E (no silent skip)"
    );
    image.to_owned()
}

fn run_lavapipe_vulkan_e2e(
    affine_kernel: &GpuKernelSpec,
    saxpy_kernel: &GpuKernelSpec,
    expected_affine: &str,
    expected_saxpy: &str,
) {
    let image = lavapipe_image();
    let dir = tempdir().expect("tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755));
    }
    fs::write(
        dir.path().join("affine_step.spv"),
        emit_spirv_bytes(affine_kernel).expect("emit affine spv"),
    )
    .expect("write affine spv");
    fs::write(
        dir.path().join("saxpy.spv"),
        emit_spirv_bytes(saxpy_kernel).expect("emit saxpy spv"),
    )
    .expect("write saxpy spv");
    let runner_c = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/run_vulkan_compute.c")
        .canonicalize()
        .expect("runner c");
    let adapter = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runtime/vulkan")
        .canonicalize()
        .expect("Vulkan adapter");
    let root = adapter.parent().unwrap().parent().unwrap();
    let check = root.join("scripts/verify_vulkan.sh");
    let lifecycle = root.join("tests/hooks/vulkan_lifecycle.c");

    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--pull=never",
            "-e",
            "VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json",
            "-v",
            &format!("{}:/spv:ro", dir.path().display()),
            "-v",
            &format!("{}:/runner.c:ro", runner_c.display()),
            "-v",
            &format!("{}:/vk:ro", adapter.display()),
            "-v",
            &format!("{}:/lifecycle.c:ro", lifecycle.display()),
            "-v",
            &format!("{}:/verify.sh:ro", check.display()),
            &image,
            "bash",
            "-c",
            "set -euo pipefail; \
             spirv-val /spv/affine_step.spv; \
             spirv-val /spv/saxpy.spv; \
             cd $(mktemp -d); \
             bash /verify.sh",
        ])
        .output()
        .expect("run spirv-val + lavapipe");
    assert!(
        out.status.success(),
        "Lavapipe Vulkan E2E failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let combined = String::from_utf8_lossy(&out.stdout);
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    let (got_affine, got_saxpy) = combined
        .split_once("---SAXPY---\n")
        .expect("expected ---SAXPY--- marker");
    assert_eq!(
        got_affine, expected_affine,
        "Lavapipe affine_step output must match prpl-vm bit-for-bit!"
    );
    assert_eq!(
        got_saxpy, expected_saxpy,
        "Lavapipe saxpy output must match prpl-vm bit-for-bit!"
    );
}
