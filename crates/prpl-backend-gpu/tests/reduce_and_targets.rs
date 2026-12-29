//! Tests for Tasks 19.1 & 19.2:
//! - PTX `sm_89` (PTX 8.1) & `sm_90` (PTX 8.3) target selection & headers
//! - `GpuKernelKind::ReduceSumF32` shared memory + barriers across PTX, HIP, SPIR-V, WGSL
//! - `GpuKernelKind::WarpReduceSumF32` butterfly shuffles across PTX (`sm_80+`, fail-closed on `sm_52`),
//!   HIP (`__builtin_amdgcn_ds_bpermute` / `__shfl_xor` for wave32 & wave64), and SPIR-V 1.3
//!   (`OpGroupNonUniformShuffleXor`)
//! - SPIR-V `AffineI64` signed-overflow detection parity (`OpSMulExtended`)
//! - `spirv-val` verification in the toolchain container for all new SPIR-V shaders.

use prpl_backend_gpu::{
    GpuKernelSpec, HostStagingBuffer, PtxTarget, emit_hip, emit_ptx, emit_spirv_bytes,
    emit_spirv_words, emit_wgsl, execute_reduce_sum_f32_software, validate_spirv_words,
};
use rspirv::spirv::{Capability, Op, StorageClass};
use std::fs;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn ptx_targets_include_sm89_and_sm90_with_exact_versions() {
    let cases = [
        (None, PtxTarget::Sm52, "sm_52", "7.0", false),
        (Some("sm_52"), PtxTarget::Sm52, "sm_52", "7.0", false),
        (Some("sm_80"), PtxTarget::Sm80, "sm_80", "8.0", true),
        (Some("sm_89"), PtxTarget::Sm89, "sm_89", "8.1", true),
        (Some("sm_90"), PtxTarget::Sm90, "sm_90", "8.3", true),
    ];
    let saxpy = GpuKernelSpec::saxpy_f32("saxpy", 64);
    for (name, expected, arch, ver, shfl) in cases {
        let target = PtxTarget::select(name).expect("valid PTX arch");
        assert_eq!(target, expected);
        assert_eq!(target.arch(), arch);
        assert_eq!(target.version(), ver);
        assert_eq!(target.supports_warp_shuffle(), shfl);
        let ptx = target.emit(std::slice::from_ref(&saxpy)).expect("emit ptx");
        assert!(ptx.starts_with(&format!(
            ".version {ver}\n.target {arch}\n.address_size 64\n"
        )));
    }
    assert!(PtxTarget::select(Some("sm_75")).is_err());
    assert!(PtxTarget::select(Some("sm_100")).is_err());
}

#[test]
fn reduce_sum_f32_emits_shared_memory_and_barriers_across_all_four_backends() {
    let spec = GpuKernelSpec::reduce_sum_f32("sum_block", 64);

    // PTX: .shared + bar.sync 0 on all targets including sm_52, sm_89, sm_90
    for target in [
        PtxTarget::Sm52,
        PtxTarget::Sm80,
        PtxTarget::Sm89,
        PtxTarget::Sm90,
    ] {
        let ptx = target
            .emit(std::slice::from_ref(&spec))
            .expect("ptx reduce");
        assert!(ptx.contains(".shared .align 4 .f32 smem[64];"), "{ptx}");
        assert!(ptx.contains("bar.sync 0;"), "{ptx}");
        assert!(ptx.contains("st.shared.f32"), "{ptx}");
        assert!(ptx.contains("ld.shared.f32"), "{ptx}");
    }

    // HIP: __shared__ + __syncthreads()
    let hip = emit_hip(&spec).expect("hip reduce");
    assert!(hip.contains("__shared__ float smem[64];"), "{hip}");
    assert!(hip.contains("__syncthreads();"), "{hip}");
    assert!(hip.contains("__builtin_amdgcn_s_barrier();"), "{hip}");

    // WGSL: var<workgroup> + workgroupBarrier()
    let wgsl = emit_wgsl(&spec).expect("wgsl reduce");
    assert!(
        wgsl.contains("var<workgroup> smem: array<f32, 64>;"),
        "{wgsl}"
    );
    assert!(wgsl.contains("workgroupBarrier();"), "{wgsl}");

    // SPIR-V: StorageClass::Workgroup + OpControlBarrier
    let words = emit_spirv_words(&spec).expect("spirv reduce");
    validate_spirv_words(&words).expect("valid spirv");
    let module = rspirv::dr::load_words(words).expect("load spirv");
    assert!(module.all_inst_iter().any(|i| {
        i.class.opcode == Op::Variable
            && i.operands
                .first()
                .is_some_and(|op| *op == rspirv::dr::Operand::StorageClass(StorageClass::Workgroup))
    }));
    assert!(
        module
            .all_inst_iter()
            .any(|i| i.class.opcode == Op::ControlBarrier)
    );
}

#[test]
fn reduce_sum_f32_validation_and_software_fallback() {
    // Non-power-of-two workgroup sizes must fail closed across all backends.
    let bad = GpuKernelSpec::reduce_sum_f32("bad_reduce", 48);
    assert!(emit_ptx(&bad).is_err());
    assert!(emit_hip(&bad).is_err());
    assert!(emit_wgsl(&bad).is_err());
    assert!(emit_spirv_words(&bad).is_err());

    // Software fallback parity
    let input = HostStagingBuffer::from_vec((1u16..=130).map(f32::from).collect());
    let sums = execute_reduce_sum_f32_software(&input, 64).expect("software reduce");
    assert_eq!(sums.as_slice().len(), 3);
    assert_eq!(
        sums.as_slice()[0].to_bits(),
        f32::from((1u16..=64).sum::<u16>()).to_bits()
    );
    assert_eq!(
        sums.as_slice()[1].to_bits(),
        f32::from((65u16..=128).sum::<u16>()).to_bits()
    );
    assert_eq!(sums.as_slice()[2].to_bits(), (129.0_f32 + 130.0).to_bits());
}

#[test]
fn warp_reduce_sum_f32_emits_shuffles_and_fails_closed_on_sm52_and_wgsl() {
    let spec32 = GpuKernelSpec::warp_reduce_sum_f32("warp_sum", 32);
    let spec64 = GpuKernelSpec::warp_reduce_sum_f32("warp_sum64", 64);

    // PTX sm_52 MUST fail closed!
    assert!(PtxTarget::Sm52.emit(std::slice::from_ref(&spec32)).is_err());
    assert!(PtxTarget::Sm52.emit(std::slice::from_ref(&spec64)).is_err());

    // PTX sm_80, sm_89, sm_90 MUST emit shfl.sync.bfly.b32
    for target in [PtxTarget::Sm80, PtxTarget::Sm89, PtxTarget::Sm90] {
        for spec in [&spec32, &spec64] {
            let ptx = target.emit(std::slice::from_ref(spec)).expect("ptx warp");
            assert!(ptx.contains("shfl.sync.bfly.b32"), "{ptx}");
            assert!(ptx.contains("0xffffffff;"), "{ptx}");
        }
    }

    // HIP emits __builtin_amdgcn_ds_bpermute + __shfl_xor + __AMDGCN_WAVEFRONT_SIZE
    let hip = emit_hip(&spec64).expect("hip warp");
    assert!(hip.contains("__builtin_amdgcn_ds_bpermute"), "{hip}");
    assert!(hip.contains("__shfl_xor("), "{hip}");
    assert!(hip.contains("__AMDGCN_WAVEFRONT_SIZE"), "{hip}");

    // WGSL 1.0 fails closed
    assert!(emit_wgsl(&spec64).is_err());

    // SPIR-V 1.3 emits Capability::GroupNonUniformShuffle + OpGroupNonUniformShuffleXor
    let words = emit_spirv_words(&spec64).expect("spirv warp");
    validate_spirv_words(&words).expect("valid spirv");
    let module = rspirv::dr::load_words(words).expect("load spirv");
    assert!(module.all_inst_iter().any(|i| {
        i.class.opcode == Op::Capability
            && i.operands.first().is_some_and(|op| {
                *op == rspirv::dr::Operand::Capability(Capability::GroupNonUniformShuffle)
            })
    }));
    assert!(
        module
            .all_inst_iter()
            .any(|i| i.class.opcode == Op::GroupNonUniformShuffleXor)
    );
}

#[test]
fn spirv_affine_i64_checks_signed_overflow_and_all_new_shaders_pass_spirv_val() {
    let affine_pos = GpuKernelSpec::affine_i64("aff_pos", 3, 5, 64);
    let affine_neg = GpuKernelSpec::affine_i64("aff_neg", -7, -9, 64);
    let affine_zero = GpuKernelSpec::affine_i64("aff_zero", 2, 0, 64);
    let reduce = GpuKernelSpec::reduce_sum_f32("reduce_sum", 64);
    let warp_reduce = GpuKernelSpec::warp_reduce_sum_f32("warp_reduce_sum", 64);

    // Check OpSMulExtended + overflow guards in SPIR-V IR
    for spec in [&affine_pos, &affine_neg, &affine_zero] {
        let words = emit_spirv_words(spec).expect("emit affine spirv");
        let module = rspirv::dr::load_words(words).expect("parse spirv");
        assert!(
            module
                .all_inst_iter()
                .any(|i| i.class.opcode == Op::SMulExtended),
            "AffineI64 SPIR-V must use OpSMulExtended for overflow detection"
        );
        assert!(
            module
                .all_inst_iter()
                .any(|i| i.class.opcode == Op::ShiftRightArithmetic)
        );
    }

    // Validate all emitted SPIR-V binaries with real `spirv-val` in the toolchain container.
    let cfg = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docker/toolchain-image");
    let out = Command::new(cfg).output().expect("toolchain image");
    assert!(out.status.success());
    let image = std::str::from_utf8(&out.stdout).expect("utf8").trim();
    let dir = tempdir().expect("tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755));
    }
    for (fname, spec) in [
        ("aff_pos.spv", &affine_pos),
        ("aff_neg.spv", &affine_neg),
        ("aff_zero.spv", &affine_zero),
        ("reduce.spv", &reduce),
        ("warp_reduce.spv", &warp_reduce),
    ] {
        fs::write(
            dir.path().join(fname),
            emit_spirv_bytes(spec).expect("emit bytes"),
        )
        .expect("write spv");
    }
    let val = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--pull=never",
            "-v",
            &format!("{}:/spv:ro", dir.path().display()),
            image,
            "bash",
            "-c",
            "set -euo pipefail; for f in /spv/*.spv; do spirv-val --target-env vulkan1.1 \"$f\"; done",
        ])
        .output()
        .expect("run spirv-val");
    assert!(
        val.status.success(),
        "spirv-val failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&val.stdout),
        String::from_utf8_lossy(&val.stderr)
    );
}
