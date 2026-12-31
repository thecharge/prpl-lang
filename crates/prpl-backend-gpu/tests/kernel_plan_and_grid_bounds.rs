//! Integration tests for Task 16.4: portable GPU `KernelPlan`, widened 2D `u32` dispatch
//! bounds, and explicit dtype/profile matrix (`P6`, `SYS-GPU-05`, `SYS-GPU-06`, `D11`/`D12`).

use prpl_backend_gpu::kernel_plan::{
    DispatchGrid2D, GpuTargetProfile, KernelDType, KernelPlan, KernelPlanError, plan_2d_dispatch,
    validate_2d_dispatch_grid,
};

#[test]
fn wgsl_rejects_i64_and_f64_fail_closed_with_zero_silent_narrowing() {
    for unsupported in [KernelDType::I64, KernelDType::F64, KernelDType::I8] {
        assert!(!GpuTargetProfile::WgslWebGpu.supports_dtype(unsupported));
        assert_eq!(
            KernelPlan::build("k", GpuTargetProfile::WgslWebGpu, unsupported, 1024, 64),
            Err(KernelPlanError::UnsupportedDTypeForProfile {
                profile: GpuTargetProfile::WgslWebGpu,
                dtype: unsupported,
            })
        );
    }

    // Supported WGSL dtypes build cleanly.
    for supported in [KernelDType::U32, KernelDType::I32, KernelDType::F32] {
        let plan = KernelPlan::build("saxpy", GpuTargetProfile::WgslWebGpu, supported, 10_000, 64)
            .expect("supported WGSL dtype must build");
        assert_eq!(plan.dtype, supported);
        assert_eq!(plan.dispatch.groups_y, 1);
        assert!(plan.lane_cert.total_launched_lanes >= 10_000);
    }

    // SPIR-V 1.3 and PTX support i64 explicitly.
    assert!(
        KernelPlan::build(
            "aff",
            GpuTargetProfile::SpirvVulkan13,
            KernelDType::I64,
            4096,
            64
        )
        .is_ok()
    );
    assert!(
        KernelPlan::build("aff", GpuTargetProfile::PtxCuda, KernelDType::I64, 4096, 64).is_ok()
    );
}

#[test]
fn widened_2d_dispatch_handles_large_1d_and_rejects_u32_wraparound_d11_d12() {
    // 10 million elements with local_size_x = 64 requires > 65535 groups -> spills cleanly into 2D.
    let (grid, cert) = plan_2d_dispatch(GpuTargetProfile::WgslWebGpu, 10_000_000, 64)
        .expect("10M elements fits 2D u32 dispatch");
    assert_eq!(grid.groups_x, 65_535);
    assert!(grid.groups_y >= 3);
    assert!(cert.total_launched_lanes >= 10_000_000);
    assert!(cert.total_launched_lanes <= u64::from(u32::MAX) + 1);

    // D11 counterexample: groups_x=65535, local_size_x=256, groups_y=257 -> 4,311,678,720 > 2^32!
    // In naive u32 arithmetic this would wrap to an apparently in-range lane index.
    let wrapping_grid = DispatchGrid2D {
        groups_x: 65_535,
        groups_y: 257,
        local_size_x: 256,
        logical_len: 1_000_000,
    };
    let err = validate_2d_dispatch_grid(GpuTargetProfile::WgslWebGpu, wrapping_grid).unwrap_err();
    assert!(matches!(err, KernelPlanError::U32FlattenedIndexWrap { .. }));

    // D12 boundary: exact 2^32 lanes (groups_x=65536? no, max_groups=65535; test 65535 * 256 * 256 = 4,294,901,760 <= 2^32).
    let safe_boundary = DispatchGrid2D {
        groups_x: 65_535,
        groups_y: 256,
        local_size_x: 256,
        logical_len: 4_000_000_000,
    };
    let ok = validate_2d_dispatch_grid(GpuTargetProfile::WgslWebGpu, safe_boundary)
        .expect("valid D12 boundary must certify");
    assert_eq!(ok.total_launched_lanes, 65_535_u64 * 256 * 256);
    assert!(u64::from(ok.max_flat_lane_index) < ok.total_launched_lanes);
}

#[test]
fn workgroup_limit_and_insufficient_coverage_fail_closed() {
    // WGSL workgroup_size > 256 rejected.
    assert_eq!(
        KernelPlan::build(
            "bad_wg",
            GpuTargetProfile::WgslWebGpu,
            KernelDType::F32,
            1024,
            512
        ),
        Err(KernelPlanError::InvalidWorkgroupSize {
            local_size_x: 512,
            max_local_size_x: 256,
        })
    );

    // Insufficient launched lanes rejected.
    let short_grid = DispatchGrid2D {
        groups_x: 1,
        groups_y: 1,
        local_size_x: 64,
        logical_len: 100,
    };
    assert_eq!(
        validate_2d_dispatch_grid(GpuTargetProfile::WgslWebGpu, short_grid),
        Err(KernelPlanError::InsufficientCoverage {
            launched: 64,
            logical_len: 100,
        })
    );
}
