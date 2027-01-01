//! Mutation-killing tests for `prpl_pir::array_view`.

use prpl_pir::array::MemorySpace;
use prpl_pir::array_view::{
    ArrayViewError, ArrayViewModule, BufferId, BufferView, DestinationBuffer, ElemDType,
    OwnershipProvenance, RegionQuota, RegionQuotaId, ViewEffectOp, verify_array_view_module,
};

fn make_view(id: u32, base: usize, extent: usize, stride: isize) -> BufferView {
    BufferView {
        id: BufferId(id),
        alloc_id: 1,
        dtype: ElemDType::I64,
        alloc_bytes: 64,
        base_offset_bytes: base,
        extent,
        stride_bytes: stride,
        align_bytes: 8,
        space: MemorySpace::Host,
        provenance: OwnershipProvenance::Owned { generation: 1 },
        region: None,
    }
}

#[test]
fn live_byte_interval_checks_alignment_offset_and_stride() {
    let mut bad_pow2 = make_view(1, 0, 2, 8);
    bad_pow2.align_bytes = 12;
    assert!(matches!(
        bad_pow2.live_byte_interval(),
        Err(ArrayViewError::InvalidAlignment { align: 12, .. })
    ));

    let mut too_small_align = make_view(2, 0, 2, 8);
    too_small_align.align_bytes = 4;
    assert!(matches!(
        too_small_align.live_byte_interval(),
        Err(ArrayViewError::InvalidAlignment {
            align: 4,
            required: 8,
            ..
        })
    ));

    let unaligned_off = make_view(3, 4, 2, 8);
    assert!(matches!(
        unaligned_off.live_byte_interval(),
        Err(ArrayViewError::UnalignedOffset {
            offset: 4,
            align: 8,
            ..
        })
    ));

    let short_stride = make_view(4, 0, 2, 4);
    assert!(matches!(
        short_stride.live_byte_interval(),
        Err(ArrayViewError::InvalidStride { stride: 4, .. })
    ));

    let unaligned_stride = make_view(5, 0, 2, 12);
    assert!(matches!(
        unaligned_stride.live_byte_interval(),
        Err(ArrayViewError::InvalidStride { stride: 12, .. })
    ));
}

#[test]
fn live_byte_interval_checks_overflow_bounds_and_exact_spans() {
    let valid_pos = make_view(1, 8, 3, 8);
    assert_eq!(valid_pos.live_byte_interval(), Ok(Some((8, 32))));

    let exact_end = make_view(2, 48, 2, 8);
    assert_eq!(exact_end.live_byte_interval(), Ok(Some((48, 64))));

    let oob_pos = make_view(3, 56, 2, 8);
    assert!(matches!(
        oob_pos.live_byte_interval(),
        Err(ArrayViewError::OutOfBounds { .. })
    ));

    let valid_neg = make_view(4, 24, 3, -8);
    assert_eq!(valid_neg.live_byte_interval(), Ok(Some((8, 32))));

    let mul_ovf = make_view(5, 0, usize::MAX, 8);
    assert!(matches!(
        mul_ovf.live_byte_interval(),
        Err(ArrayViewError::OffsetOverflow { .. })
    ));

    let near_max = usize::MAX & !7usize;
    let add_span_ovf = make_view(6, near_max, 2, 8);
    assert!(matches!(
        add_span_ovf.live_byte_interval(),
        Err(ArrayViewError::OffsetOverflow { .. })
    ));

    let add_width_ovf = make_view(7, near_max, 1, 8);
    assert!(matches!(
        add_width_ovf.live_byte_interval(),
        Err(ArrayViewError::OffsetOverflow { .. })
    ));

    let neg_width_ovf = make_view(8, near_max, 2, -8);
    assert!(matches!(
        neg_width_ovf.live_byte_interval(),
        Err(ArrayViewError::OffsetOverflow { .. })
    ));
}

#[test]
fn region_quota_reserve_checks_padding_and_remaining_limits() {
    let mut q = RegionQuota::new(RegionQuotaId(1), 16, 4);
    assert_eq!(q.reserve(3, 1), Ok(0));
    assert_eq!(q.used_bytes, 3);

    // Next reservation at align=8 requires pad=5 -> offset=8, used=12.
    assert_eq!(q.reserve(4, 8), Ok(8));
    assert_eq!(q.used_bytes, 12);

    // Exceeding remaining (4) fails even though cap+used would be larger.
    assert!(matches!(
        q.reserve(8, 1),
        Err(ArrayViewError::QuotaExceeded {
            requested: 8,
            remaining: 4,
            ..
        })
    ));

    // Exact remaining fits.
    assert_eq!(q.reserve(4, 1), Ok(12));
    assert_eq!(q.used_bytes, 16);
}

#[test]
fn region_quota_reserve_rejects_bad_align_overflow_and_retired() {
    let mut q = RegionQuota::new(RegionQuotaId(2), 64, 4);
    assert!(matches!(
        q.reserve(1, 3),
        Err(ArrayViewError::QuotaAlignmentInvalid { align: 3, .. })
    ));

    // Padding addition overflow fails cleanly.
    assert_eq!(q.reserve(1, 1), Ok(0));
    assert!(matches!(
        q.reserve(usize::MAX, 8),
        Err(ArrayViewError::QuotaExceeded { .. })
    ));

    // Retired region rejects reservations.
    q.retired = true;
    assert!(matches!(
        q.reserve(1, 1),
        Err(ArrayViewError::RegionRetired { .. })
    ));
}

#[test]
fn region_quota_credits_check_exact_boundaries_and_overflow() {
    let mut q = RegionQuota::new(RegionQuotaId(3), 64, 5);
    assert_eq!(q.acquire_credits(5), Ok(()));
    assert_eq!(q.available_credits, 0);
    assert!(matches!(
        q.acquire_credits(1),
        Err(ArrayViewError::CreditExhausted {
            requested: 1,
            available: 0,
            ..
        })
    ));

    assert_eq!(q.release_credits(3), Ok(()));
    assert_eq!(q.available_credits, 3);
    assert!(matches!(
        q.release_credits(u64::MAX),
        Err(ArrayViewError::CreditOverflow { .. })
    ));
    assert!(matches!(
        q.release_credits(3),
        Err(ArrayViewError::CreditOverflow { .. })
    ));

    q.retired = true;
    assert!(matches!(
        q.acquire_credits(0),
        Err(ArrayViewError::RegionRetired { .. })
    ));
}

#[test]
fn verify_module_checks_regions_views_and_adjacent_non_overlapping_aliases() {
    let mut module = ArrayViewModule::default();
    let rid = RegionQuotaId(1);
    let mut quota = RegionQuota::new(rid, 32, 4);
    quota.used_bytes = 32;
    module.regions.insert(rid, quota);

    // Adjacent writable views [0, 8) and [8, 16) do not overlap.
    let v1 = make_view(1, 0, 1, 8);
    let v2 = make_view(2, 8, 1, 8);
    module.views.insert(v1.id, v1);
    module.views.insert(v2.id, v2);
    assert!(verify_array_view_module(&module).is_ok());

    // used_bytes > cap_bytes fails.
    module.regions.get_mut(&rid).expect("region").used_bytes = 33;
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::QuotaExceeded { .. })
    ));
    module.regions.get_mut(&rid).expect("region").used_bytes = 32;

    // available_credits > max_credits fails.
    module
        .regions
        .get_mut(&rid)
        .expect("region")
        .available_credits = 5;
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::CreditOverflow { .. })
    ));
    module
        .regions
        .get_mut(&rid)
        .expect("region")
        .available_credits = 4;

    // View referencing unknown region fails.
    module.views.get_mut(&BufferId(1)).expect("v1").region = Some(RegionQuotaId(99));
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::UnknownRegion {
            region: RegionQuotaId(99)
        })
    ));
}

#[test]
fn verify_module_checks_effect_op_error_paths() {
    let mut module = ArrayViewModule::default();
    let empty_view = make_view(1, 0, 0, 8);
    let mut ro_view = make_view(2, 8, 1, 8);
    ro_view.provenance = OwnershipProvenance::SharedLease {
        readers: 1,
        generation: 1,
    };
    module.views.insert(empty_view.id, empty_view);
    module.views.insert(ro_view.id, ro_view);

    module.ops = vec![ViewEffectOp::Read {
        buffer: BufferId(99),
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::UnknownBuffer {
            buffer: BufferId(99)
        })
    ));

    module.ops = vec![ViewEffectOp::Write {
        buffer: BufferId(99),
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::UnknownBuffer { .. })
    ));

    module.ops = vec![ViewEffectOp::Write {
        buffer: BufferId(1),
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::EmptyViewAccess {
            buffer: BufferId(1)
        })
    ));

    module.ops = vec![ViewEffectOp::Write {
        buffer: BufferId(2),
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::WriteWithoutExclusiveLease {
            buffer: BufferId(2)
        })
    ));

    module.ops = vec![ViewEffectOp::Reclaim {
        buffer: BufferId(99),
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::UnknownBuffer { .. })
    ));

    module.ops = vec![ViewEffectOp::RetireRegion {
        region: RegionQuotaId(99),
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::UnknownRegion {
            region: RegionQuotaId(99)
        })
    ));
}

fn dest_module() -> (ArrayViewModule, RegionQuotaId) {
    let mut module = ArrayViewModule::default();
    let rid = RegionQuotaId(1);
    module.regions.insert(rid, RegionQuota::new(rid, 32, 2));
    let rw = make_view(1, 0, 2, 8);
    let mut ro = make_view(2, 16, 2, 8);
    ro.provenance = OwnershipProvenance::SharedLease {
        readers: 1,
        generation: 1,
    };
    module.views.insert(rw.id, rw);
    module.views.insert(ro.id, ro);
    (module, rid)
}

#[test]
fn verify_module_checks_write_dest_identity_and_lease_errors() {
    let (mut module, rid) = dest_module();

    // Exact capacity == cap_bytes succeeds.
    module.ops = vec![ViewEffectOp::WriteDest {
        dest: DestinationBuffer {
            view_id: BufferId(1),
            region_id: rid,
            capacity_bytes: 32,
            written_bytes: 32,
        },
    }];
    assert!(verify_array_view_module(&module).is_ok());

    // Unknown buffer fails.
    module.ops = vec![ViewEffectOp::WriteDest {
        dest: DestinationBuffer {
            view_id: BufferId(99),
            region_id: rid,
            capacity_bytes: 8,
            written_bytes: 0,
        },
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::UnknownBuffer { .. })
    ));

    // Read-only view fails.
    module.ops = vec![ViewEffectOp::WriteDest {
        dest: DestinationBuffer {
            view_id: BufferId(2),
            region_id: rid,
            capacity_bytes: 8,
            written_bytes: 0,
        },
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::WriteWithoutExclusiveLease { .. })
    ));

    // Unknown region fails.
    module.ops = vec![ViewEffectOp::WriteDest {
        dest: DestinationBuffer {
            view_id: BufferId(1),
            region_id: RegionQuotaId(99),
            capacity_bytes: 8,
            written_bytes: 0,
        },
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::UnknownRegion { .. })
    ));
}

#[test]
fn verify_module_checks_write_dest_bounds_and_retired_region() {
    let (mut module, rid) = dest_module();

    // Written > capacity fails.
    module.ops = vec![ViewEffectOp::WriteDest {
        dest: DestinationBuffer {
            view_id: BufferId(1),
            region_id: rid,
            capacity_bytes: 16,
            written_bytes: 17,
        },
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::DestinationOverflow { .. })
    ));

    // Capacity > cap_bytes fails.
    module.ops = vec![ViewEffectOp::WriteDest {
        dest: DestinationBuffer {
            view_id: BufferId(1),
            region_id: rid,
            capacity_bytes: 33,
            written_bytes: 0,
        },
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::QuotaExceeded { .. })
    ));

    // Retired region fails.
    module.regions.get_mut(&rid).expect("region").retired = true;
    module.ops = vec![ViewEffectOp::WriteDest {
        dest: DestinationBuffer {
            view_id: BufferId(1),
            region_id: rid,
            capacity_bytes: 8,
            written_bytes: 0,
        },
    }];
    assert!(matches!(
        verify_array_view_module(&module),
        Err(ArrayViewError::RegionRetired { .. })
    ));
}
