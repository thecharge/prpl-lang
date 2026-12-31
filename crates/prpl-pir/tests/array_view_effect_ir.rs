//! Integration tests for Task 16.1: canonical typed buffer/view & effect SSA substrate
//! (`P1-P3`, `SYS-PIR-02`, `SYS-OWN-04`).

use prpl_pir::array::MemorySpace;
use prpl_pir::array_view::{
    ArrayViewError, ArrayViewModule, BufferId, BufferView, DestinationBuffer, ElemDType,
    OwnershipProvenance, RegionQuota, RegionQuotaId, ViewEffectOp, verify_array_view_module,
};

#[derive(Clone, Copy)]
struct ViewSpec {
    id: u32,
    alloc_id: u32,
    dtype: ElemDType,
    alloc_bytes: usize,
    base_offset_bytes: usize,
    extent: usize,
    stride_bytes: isize,
    provenance: OwnershipProvenance,
    region: Option<RegionQuotaId>,
}

fn make_view(s: ViewSpec) -> BufferView {
    BufferView {
        id: BufferId(s.id),
        alloc_id: s.alloc_id,
        dtype: s.dtype,
        alloc_bytes: s.alloc_bytes,
        base_offset_bytes: s.base_offset_bytes,
        extent: s.extent,
        stride_bytes: s.stride_bytes,
        align_bytes: s.dtype.natural_align(),
        space: MemorySpace::Host,
        provenance: s.provenance,
        region: s.region,
    }
}

#[test]
fn positive_disjoint_views_reverse_stride_and_destination_quota_verify() {
    let region_id = RegionQuotaId(1);
    let mut quota = RegionQuota::new(region_id, 4096, 16);
    let off = quota.reserve(512, 64).expect("reserve within cap");
    assert_eq!(off, 0);
    quota.acquire_credits(4).expect("acquire credits");
    quota.release_credits(4).expect("release credits");

    let mut module = ArrayViewModule::default();
    module.regions.insert(region_id, quota);

    // Split two disjoint views over the same 1024-byte allocation: [0..512) read, [512..1024) write.
    let v_read = make_view(ViewSpec {
        id: 1,
        alloc_id: 10,
        dtype: ElemDType::F32,
        alloc_bytes: 1024,
        base_offset_bytes: 0,
        extent: 128,
        stride_bytes: 4,
        provenance: OwnershipProvenance::SharedLease {
            readers: 2,
            generation: 1,
        },
        region: None,
    });
    let v_write = make_view(ViewSpec {
        id: 2,
        alloc_id: 10,
        dtype: ElemDType::F32,
        alloc_bytes: 1024,
        base_offset_bytes: 512,
        extent: 128,
        stride_bytes: 4,
        provenance: OwnershipProvenance::ExclusiveLease { generation: 1 },
        region: None,
    });
    // Reverse-strided i64 view over separate owned allocation.
    let v_rev = make_view(ViewSpec {
        id: 3,
        alloc_id: 11,
        dtype: ElemDType::I64,
        alloc_bytes: 64,
        base_offset_bytes: 56,
        extent: 8,
        stride_bytes: -8,
        provenance: OwnershipProvenance::Owned { generation: 2 },
        region: Some(region_id),
    });

    module.views.insert(v_read.id, v_read);
    module.views.insert(v_write.id, v_write);
    module.views.insert(v_rev.id, v_rev);
    module.ops = vec![
        ViewEffectOp::Read {
            buffer: BufferId(1),
        },
        ViewEffectOp::Write {
            buffer: BufferId(2),
        },
        ViewEffectOp::WriteDest {
            dest: DestinationBuffer {
                view_id: BufferId(3),
                region_id,
                capacity_bytes: 64,
                written_bytes: 64,
            },
        },
        ViewEffectOp::Reclaim {
            buffer: BufferId(3),
        },
        ViewEffectOp::RetireRegion { region: region_id },
    ];

    let report = verify_array_view_module(&module).expect("valid module must verify");
    assert_eq!(report.views_checked, 3);
    assert_eq!(report.ops_checked, 5);
    assert_eq!(report.regions_checked, 1);
    assert_eq!(
        OwnershipProvenance::next_generation(1),
        Ok(2),
        "generation increments monotonically"
    );
}

#[test]
fn negative_alias_conflict_fails_closed() {
    let mut module = ArrayViewModule::default();
    let v1 = make_view(ViewSpec {
        id: 1,
        alloc_id: 42,
        dtype: ElemDType::I32,
        alloc_bytes: 128,
        base_offset_bytes: 0,
        extent: 16,
        stride_bytes: 4,
        provenance: OwnershipProvenance::SharedLease {
            readers: 1,
            generation: 1,
        },
        region: None,
    });
    // Overlaps [32..96) with v1 [0..64) while holding an exclusive lease.
    let v2 = make_view(ViewSpec {
        id: 2,
        alloc_id: 42,
        dtype: ElemDType::I32,
        alloc_bytes: 128,
        base_offset_bytes: 32,
        extent: 16,
        stride_bytes: 4,
        provenance: OwnershipProvenance::ExclusiveLease { generation: 1 },
        region: None,
    });
    module.views.insert(v1.id, v1);
    module.views.insert(v2.id, v2);

    assert_eq!(
        verify_array_view_module(&module),
        Err(ArrayViewError::AliasConflict {
            first: BufferId(1),
            second: BufferId(2),
        })
    );
}

#[test]
fn negative_lifetime_pin_cancel_and_generation_wrap_fail_closed() {
    let region_id = RegionQuotaId(7);
    let mut module = ArrayViewModule::default();
    module
        .regions
        .insert(region_id, RegionQuota::new(region_id, 1024, 8));

    // Even with cancel_requested = true, in-flight pin blocks reclaim and region retirement (B04/B06).
    let pinned = make_view(ViewSpec {
        id: 1,
        alloc_id: 99,
        dtype: ElemDType::I8,
        alloc_bytes: 256,
        base_offset_bytes: 0,
        extent: 256,
        stride_bytes: 1,
        provenance: OwnershipProvenance::Pinned {
            pin_count: 1,
            space: MemorySpace::Device,
            cancel_requested: true,
            generation: 5,
        },
        region: Some(region_id),
    });
    module.views.insert(pinned.id, pinned);
    module.ops.push(ViewEffectOp::Reclaim {
        buffer: BufferId(1),
    });

    assert_eq!(
        verify_array_view_module(&module),
        Err(ArrayViewError::ReclaimWhileBorrowedOrPinned {
            buffer: BufferId(1),
        })
    );

    module.ops = vec![ViewEffectOp::RetireRegion { region: region_id }];
    assert_eq!(
        verify_array_view_module(&module),
        Err(ArrayViewError::RegionRetireWhilePinned {
            region: region_id,
            buffer: BufferId(1),
        })
    );

    // Generation counter exhaustion refuses wraparound (B05).
    assert_eq!(
        OwnershipProvenance::next_generation(u64::MAX),
        Err(ArrayViewError::GenerationExhausted)
    );
}

#[test]
fn negative_bounds_alignment_empty_access_and_quota_fail_closed() {
    // Out-of-bounds reverse stride (A02).
    let mut oob = ArrayViewModule::default();
    oob.views.insert(
        BufferId(1),
        make_view(ViewSpec {
            id: 1,
            alloc_id: 1,
            dtype: ElemDType::U32,
            alloc_bytes: 16,
            base_offset_bytes: 4,
            extent: 4,
            stride_bytes: -4,
            provenance: OwnershipProvenance::Owned { generation: 1 },
            region: None,
        }),
    );
    assert_eq!(
        verify_array_view_module(&oob),
        Err(ArrayViewError::OutOfBounds {
            buffer: BufferId(1),
            alloc_bytes: 16,
        })
    );

    // Empty view access rejected (A07).
    let mut empty = ArrayViewModule::default();
    empty.views.insert(
        BufferId(1),
        make_view(ViewSpec {
            id: 1,
            alloc_id: 1,
            dtype: ElemDType::F32,
            alloc_bytes: 0,
            base_offset_bytes: 0,
            extent: 0,
            stride_bytes: 4,
            provenance: OwnershipProvenance::Owned { generation: 1 },
            region: None,
        }),
    );
    empty.ops.push(ViewEffectOp::Read {
        buffer: BufferId(1),
    });
    assert_eq!(
        verify_array_view_module(&empty),
        Err(ArrayViewError::EmptyViewAccess {
            buffer: BufferId(1),
        })
    );

    // Quota exhaustion and credit underflow fail closed (C01..C03).
    let mut quota = RegionQuota::new(RegionQuotaId(9), 128, 2);
    assert!(quota.reserve(96, 32).is_ok());
    assert!(matches!(
        quota.reserve(64, 16),
        Err(ArrayViewError::QuotaExceeded { .. })
    ));
    assert!(matches!(
        quota.acquire_credits(3),
        Err(ArrayViewError::CreditExhausted { .. })
    ));
}
