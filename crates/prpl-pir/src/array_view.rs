//! Canonical typed buffer/view & effect SSA substrate (`P1-P3`, `SYS-PIR-02`, `SYS-OWN-04`).
//!
//! Unifies ordinary and shaped arrays onto one typed buffer/view representation carrying
//! element dtype (`I8`/`U32`/`I32`/`F32`/`I64`), extent, stride, alignment, inferred
//! ownership/lease/pin provenance, region/destination-passing output buffers, and strict
//! byte/credit quotas. The verifier enforces alias, lifetime, bounds, and quota invariants
//! fail-closed.

use crate::array::MemorySpace;
use std::collections::BTreeMap;
use std::fmt;

/// Unique identifier for a typed buffer or view in the effect SSA substrate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BufferId(pub u32);

/// Unique identifier for a bounded memory region quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionQuotaId(pub u32);

/// Canonical scalar element dtype supported across host, SIMD, and GPU views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ElemDType {
    /// Signed 8-bit integer (`i8`).
    I8,
    /// Unsigned 32-bit integer (`u32`).
    U32,
    /// Signed 32-bit integer (`i32`).
    I32,
    /// IEEE-754 binary32 float (`f32`).
    F32,
    /// Signed 64-bit integer (`i64`).
    I64,
}

impl ElemDType {
    /// Element storage width in bytes.
    #[must_use]
    pub const fn byte_width(self) -> usize {
        match self {
            Self::I8 => 1,
            Self::U32 | Self::I32 | Self::F32 => 4,
            Self::I64 => 8,
        }
    }

    /// Natural alignment in bytes for this element dtype.
    #[must_use]
    pub const fn natural_align(self) -> usize {
        self.byte_width()
    }
}

/// Ownership, lease, and pin provenance tracked for every buffer/view (`B01..B07`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipProvenance {
    /// Uniquely owned buffer with no active leases or device/async pins.
    Owned {
        /// Monotonic generation counter (exhaustion refuses wrap).
        generation: u64,
    },
    /// Shared read-only lease (`readers >= 1`, excludes exclusive writers).
    SharedLease {
        /// Active reader count.
        readers: u32,
        /// Generation at lease acquisition.
        generation: u64,
    },
    /// Exclusive read/write lease (excludes all other readers, writers, and pins).
    ExclusiveLease {
        /// Generation at lease acquisition.
        generation: u64,
    },
    /// Pinned for in-flight device or async I/O (blocks reclaim even if cancelled).
    Pinned {
        /// Outstanding pin count (`>= 1`).
        pin_count: u32,
        /// Target address space holding the pin.
        space: MemorySpace,
        /// True if cancellation was requested (completion still required before reclaim).
        cancel_requested: bool,
        /// Generation at pin acquisition.
        generation: u64,
    },
}

impl OwnershipProvenance {
    /// True when the buffer has no active borrows or in-flight pins and may be reclaimed.
    #[must_use]
    pub const fn is_reclaimable(self) -> bool {
        matches!(self, Self::Owned { .. })
    }

    /// True when the provenance permits exclusive mutation.
    #[must_use]
    pub const fn permits_write(self) -> bool {
        matches!(self, Self::Owned { .. } | Self::ExclusiveLease { .. })
    }

    /// Return the checked next generation without wrapping (`B05`).
    pub const fn next_generation(generation: u64) -> Result<u64, ArrayViewError> {
        match generation.checked_add(1) {
            Some(next) => Ok(next),
            None => Err(ArrayViewError::GenerationExhausted),
        }
    }
}

/// Canonical typed buffer/view descriptor unifying ordinary and shaped arrays (`A01..A07`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BufferView {
    /// Stable view identifier.
    pub id: BufferId,
    /// Underlying allocation identifier (views with the same allocation may alias).
    pub alloc_id: u32,
    /// Element scalar dtype.
    pub dtype: ElemDType,
    /// Total backing allocation size in bytes.
    pub alloc_bytes: usize,
    /// Starting byte offset within the backing allocation.
    pub base_offset_bytes: usize,
    /// Number of logical elements in this view.
    pub extent: usize,
    /// Signed element stride in bytes (negative strides allowed for reversed views).
    pub stride_bytes: isize,
    /// Required byte alignment (must be power of two and `>= dtype.natural_align()`).
    pub align_bytes: usize,
    /// Address space (`Host` or `Device`).
    pub space: MemorySpace,
    /// Inferred ownership/lease/pin provenance.
    pub provenance: OwnershipProvenance,
    /// Optional owning memory region quota.
    pub region: Option<RegionQuotaId>,
}

impl BufferView {
    /// Compute the inclusive-exclusive live byte span `[lo, hi)` covered by this view,
    /// or `None` when the view is empty (`A07`).
    pub fn live_byte_interval(&self) -> Result<Option<(usize, usize)>, ArrayViewError> {
        let width = self.dtype.byte_width();
        if !self.align_bytes.is_power_of_two() || self.align_bytes < self.dtype.natural_align() {
            return Err(ArrayViewError::InvalidAlignment {
                buffer: self.id,
                align: self.align_bytes,
                required: self.dtype.natural_align(),
            });
        }
        if self.extent == 0 {
            return Ok(None);
        }
        if !self.base_offset_bytes.is_multiple_of(self.align_bytes) {
            return Err(ArrayViewError::UnalignedOffset {
                buffer: self.id,
                offset: self.base_offset_bytes,
                align: self.align_bytes,
            });
        }
        let step_abs = self.stride_bytes.unsigned_abs();
        if step_abs < width || !step_abs.is_multiple_of(self.align_bytes) {
            return Err(ArrayViewError::InvalidStride {
                buffer: self.id,
                stride: self.stride_bytes,
                width,
            });
        }
        let steps = self.extent - 1;
        let span_steps = steps
            .checked_mul(step_abs)
            .ok_or(ArrayViewError::OffsetOverflow { buffer: self.id })?;
        let (lo, hi) = if self.stride_bytes >= 0 {
            let last_start = self
                .base_offset_bytes
                .checked_add(span_steps)
                .ok_or(ArrayViewError::OffsetOverflow { buffer: self.id })?;
            let end = last_start
                .checked_add(width)
                .ok_or(ArrayViewError::OffsetOverflow { buffer: self.id })?;
            (self.base_offset_bytes, end)
        } else {
            let first_start = self.base_offset_bytes.checked_sub(span_steps).ok_or(
                ArrayViewError::OutOfBounds {
                    buffer: self.id,
                    alloc_bytes: self.alloc_bytes,
                },
            )?;
            let end = self
                .base_offset_bytes
                .checked_add(width)
                .ok_or(ArrayViewError::OffsetOverflow { buffer: self.id })?;
            (first_start, end)
        };
        if hi > self.alloc_bytes {
            return Err(ArrayViewError::OutOfBounds {
                buffer: self.id,
                alloc_bytes: self.alloc_bytes,
            });
        }
        Ok(Some((lo, hi)))
    }
}

/// Destination-passing output buffer bound to a bounded region quota (`P2`, `C01..C03`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationBuffer {
    /// Target buffer view receiving output writes.
    pub view_id: BufferId,
    /// Owning region quota.
    pub region_id: RegionQuotaId,
    /// Reserved capacity in bytes.
    pub capacity_bytes: usize,
    /// Bytes written so far (`<= capacity_bytes`).
    pub written_bytes: usize,
}

/// Strict byte and credit quota for a bounded memory region (`C01..C03`, `C11`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionQuota {
    /// Region identifier.
    pub id: RegionQuotaId,
    /// Hard byte cap.
    pub cap_bytes: usize,
    /// Currently charged bytes (`<= cap_bytes`).
    pub used_bytes: usize,
    /// Hard admission credit cap.
    pub max_credits: u64,
    /// Available admission credits (`<= max_credits`).
    pub available_credits: u64,
    /// True if region retirement has been requested.
    pub retired: bool,
}

impl RegionQuota {
    /// Create a fresh region quota with `cap_bytes` and `max_credits`.
    #[must_use]
    pub const fn new(id: RegionQuotaId, cap_bytes: usize, max_credits: u64) -> Self {
        Self {
            id,
            cap_bytes,
            used_bytes: 0,
            max_credits,
            available_credits: max_credits,
            retired: false,
        }
    }

    /// Subtraction-first checked reservation with alignment padding (`C01`, `C02`).
    pub fn reserve(&mut self, bytes: usize, align: usize) -> Result<usize, ArrayViewError> {
        if self.retired {
            return Err(ArrayViewError::RegionRetired { region: self.id });
        }
        if !align.is_power_of_two() {
            return Err(ArrayViewError::QuotaAlignmentInvalid {
                region: self.id,
                align,
            });
        }
        let rem = self.used_bytes % align;
        let pad = if rem == 0 { 0 } else { align - rem };
        let needed = bytes
            .checked_add(pad)
            .ok_or(ArrayViewError::QuotaExceeded {
                region: self.id,
                requested: bytes,
                remaining: self.cap_bytes.saturating_sub(self.used_bytes),
            })?;
        let remaining = self.cap_bytes.saturating_sub(self.used_bytes);
        if needed > remaining {
            return Err(ArrayViewError::QuotaExceeded {
                region: self.id,
                requested: needed,
                remaining,
            });
        }
        let offset = self.used_bytes + pad;
        self.used_bytes += needed;
        Ok(offset)
    }

    /// Consume `credits` from this region without underflow (`C03`).
    pub fn acquire_credits(&mut self, credits: u64) -> Result<(), ArrayViewError> {
        if self.retired {
            return Err(ArrayViewError::RegionRetired { region: self.id });
        }
        if credits > self.available_credits {
            return Err(ArrayViewError::CreditExhausted {
                region: self.id,
                requested: credits,
                available: self.available_credits,
            });
        }
        self.available_credits -= credits;
        Ok(())
    }

    /// Return `credits` bounded by `max_credits` (`C03`).
    pub fn release_credits(&mut self, credits: u64) -> Result<(), ArrayViewError> {
        let next = self
            .available_credits
            .checked_add(credits)
            .ok_or(ArrayViewError::CreditOverflow { region: self.id })?;
        if next > self.max_credits {
            return Err(ArrayViewError::CreditOverflow { region: self.id });
        }
        self.available_credits = next;
        Ok(())
    }
}

/// SSA effect instruction operating over canonical [`BufferView`] handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewEffectOp {
    /// Read elements from `buffer` (requires live view and non-empty extent when indexing).
    Read {
        /// Target buffer view.
        buffer: BufferId,
    },
    /// Write elements to `buffer` (requires exclusive provenance and non-overlapping aliases).
    Write {
        /// Target buffer view.
        buffer: BufferId,
    },
    /// Write through a destination-passing buffer bounded by its region quota.
    WriteDest {
        /// Destination descriptor.
        dest: DestinationBuffer,
    },
    /// Reclaim `buffer` storage (forbids outstanding borrows or device/async pins).
    Reclaim {
        /// Buffer to reclaim.
        buffer: BufferId,
    },
    /// Retire a region (forbids any non-reclaimable view attached to that region).
    RetireRegion {
        /// Region to retire.
        region: RegionQuotaId,
    },
}

/// Self-contained effect SSA module verified by [`verify_array_view_module`].
#[derive(Debug, Clone, Default)]
pub struct ArrayViewModule {
    /// Region quotas keyed by identifier.
    pub regions: BTreeMap<RegionQuotaId, RegionQuota>,
    /// Canonical typed buffer views keyed by identifier.
    pub views: BTreeMap<BufferId, BufferView>,
    /// Ordered effect SSA operations.
    pub ops: Vec<ViewEffectOp>,
}

/// Verification summary returned when [`verify_array_view_module`] succeeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedViewReport {
    /// Number of verified buffer views.
    pub views_checked: usize,
    /// Number of verified effect operations.
    pub ops_checked: usize,
    /// Number of verified region quotas.
    pub regions_checked: usize,
}

/// Fail-closed verification error for the canonical array view & effect SSA substrate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArrayViewError {
    /// Referenced buffer identifier does not exist.
    UnknownBuffer {
        /// Missing buffer identifier.
        buffer: BufferId,
    },
    /// Referenced region identifier does not exist.
    UnknownRegion {
        /// Missing region identifier.
        region: RegionQuotaId,
    },
    /// Alignment is not a power of two or smaller than element natural alignment.
    InvalidAlignment {
        /// Offending buffer.
        buffer: BufferId,
        /// Provided alignment.
        align: usize,
        /// Minimum required alignment.
        required: usize,
    },
    /// Base offset is not divisible by required alignment (`A06`).
    UnalignedOffset {
        /// Offending buffer.
        buffer: BufferId,
        /// Provided base offset.
        offset: usize,
        /// Required alignment.
        align: usize,
    },
    /// Stride magnitude is smaller than element width or not aligned.
    InvalidStride {
        /// Offending buffer.
        buffer: BufferId,
        /// Provided signed stride.
        stride: isize,
        /// Element width in bytes.
        width: usize,
    },
    /// Arithmetic overflow computing widened view bounds (`A05`).
    OffsetOverflow {
        /// Offending buffer.
        buffer: BufferId,
    },
    /// View extends outside backing allocation (`A01`, `A02`).
    OutOfBounds {
        /// Offending buffer.
        buffer: BufferId,
        /// Allocation size in bytes.
        alloc_bytes: usize,
    },
    /// Attempted to access an empty view (`A07`).
    EmptyViewAccess {
        /// Offending buffer.
        buffer: BufferId,
    },
    /// Overlapping live byte intervals where at least one view is writable (`A03`, `D13`).
    AliasConflict {
        /// First conflicting view.
        first: BufferId,
        /// Second conflicting view.
        second: BufferId,
    },
    /// Write attempted without exclusive provenance (`B01`, `B02`).
    WriteWithoutExclusiveLease {
        /// Offending buffer.
        buffer: BufferId,
    },
    /// Reclaim attempted while buffer still has active readers or in-flight pins (`B04`, `B06`).
    ReclaimWhileBorrowedOrPinned {
        /// Offending buffer.
        buffer: BufferId,
    },
    /// Region retirement attempted while views in that region remain borrowed or pinned (`C11`).
    RegionRetireWhilePinned {
        /// Region identifier.
        region: RegionQuotaId,
        /// Still-live buffer identifier.
        buffer: BufferId,
    },
    /// Generation counter exhausted; wraparound refused (`B05`).
    GenerationExhausted,
    /// Quota exceeded on reservation or destination write (`C01`, `C02`).
    QuotaExceeded {
        /// Region identifier.
        region: RegionQuotaId,
        /// Requested bytes.
        requested: usize,
        /// Remaining bytes.
        remaining: usize,
    },
    /// Invalid non-power-of-two alignment passed to region reservation.
    QuotaAlignmentInvalid {
        /// Region identifier.
        region: RegionQuotaId,
        /// Provided alignment.
        align: usize,
    },
    /// Region already retired.
    RegionRetired {
        /// Region identifier.
        region: RegionQuotaId,
    },
    /// Credit budget exhausted (`C03`).
    CreditExhausted {
        /// Region identifier.
        region: RegionQuotaId,
        /// Requested credits.
        requested: u64,
        /// Available credits.
        available: u64,
    },
    /// Credit release would exceed `max_credits` (`C03`).
    CreditOverflow {
        /// Region identifier.
        region: RegionQuotaId,
    },
    /// Destination write exceeds destination capacity.
    DestinationOverflow {
        /// Target view identifier.
        buffer: BufferId,
        /// Bytes written.
        written: usize,
        /// Buffer capacity.
        capacity: usize,
    },
}

impl fmt::Display for ArrayViewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ArrayViewError {}

/// Verify all bounds, alignment, alias, ownership/lease/pin, and quota invariants
/// of `module` fail-closed.
pub fn verify_array_view_module(
    module: &ArrayViewModule,
) -> Result<VerifiedViewReport, ArrayViewError> {
    verify_regions(&module.regions)?;
    let intervals = verify_views(module)?;
    verify_disjoint_aliases(module, &intervals)?;
    verify_ops(module, &intervals)?;
    Ok(VerifiedViewReport {
        views_checked: module.views.len(),
        ops_checked: module.ops.len(),
        regions_checked: module.regions.len(),
    })
}

fn verify_regions(regions: &BTreeMap<RegionQuotaId, RegionQuota>) -> Result<(), ArrayViewError> {
    for quota in regions.values() {
        if quota.used_bytes > quota.cap_bytes {
            return Err(ArrayViewError::QuotaExceeded {
                region: quota.id,
                requested: quota.used_bytes,
                remaining: quota.cap_bytes,
            });
        }
        if quota.available_credits > quota.max_credits {
            return Err(ArrayViewError::CreditOverflow { region: quota.id });
        }
    }
    Ok(())
}

fn verify_views(
    module: &ArrayViewModule,
) -> Result<BTreeMap<BufferId, Option<(usize, usize)>>, ArrayViewError> {
    let mut intervals = BTreeMap::new();
    for (&id, view) in &module.views {
        if let Some(region_id) = view.region
            && !module.regions.contains_key(&region_id)
        {
            return Err(ArrayViewError::UnknownRegion { region: region_id });
        }
        let span = view.live_byte_interval()?;
        intervals.insert(id, span);
    }
    Ok(intervals)
}

fn verify_disjoint_aliases(
    module: &ArrayViewModule,
    intervals: &BTreeMap<BufferId, Option<(usize, usize)>>,
) -> Result<(), ArrayViewError> {
    let views: Vec<&BufferView> = module.views.values().collect();
    for (i, lhs) in views.iter().enumerate() {
        let Some((a_lo, a_hi)) = intervals.get(&lhs.id).copied().flatten() else {
            continue;
        };
        for rhs in &views[i + 1..] {
            if lhs.alloc_id != rhs.alloc_id {
                continue;
            }
            let Some((b_lo, b_hi)) = intervals.get(&rhs.id).copied().flatten() else {
                continue;
            };
            let overlaps = a_lo < b_hi && b_lo < a_hi;
            let any_write = lhs.provenance.permits_write() || rhs.provenance.permits_write();
            if overlaps && any_write {
                return Err(ArrayViewError::AliasConflict {
                    first: lhs.id,
                    second: rhs.id,
                });
            }
        }
    }
    Ok(())
}

fn verify_ops(
    module: &ArrayViewModule,
    intervals: &BTreeMap<BufferId, Option<(usize, usize)>>,
) -> Result<(), ArrayViewError> {
    for op in &module.ops {
        match op {
            ViewEffectOp::Read { buffer } => {
                let view = require_view(module, *buffer)?;
                if intervals.get(&view.id).copied().flatten().is_none() {
                    return Err(ArrayViewError::EmptyViewAccess { buffer: *buffer });
                }
            }
            ViewEffectOp::Write { buffer } => {
                let view = require_view(module, *buffer)?;
                if intervals.get(&view.id).copied().flatten().is_none() {
                    return Err(ArrayViewError::EmptyViewAccess { buffer: *buffer });
                }
                if !view.provenance.permits_write() {
                    return Err(ArrayViewError::WriteWithoutExclusiveLease { buffer: *buffer });
                }
            }
            ViewEffectOp::WriteDest { dest } => verify_dest_write(module, dest)?,
            ViewEffectOp::Reclaim { buffer } => {
                let view = require_view(module, *buffer)?;
                if !view.provenance.is_reclaimable() {
                    return Err(ArrayViewError::ReclaimWhileBorrowedOrPinned { buffer: *buffer });
                }
            }
            ViewEffectOp::RetireRegion { region } => verify_region_retire(module, *region)?,
        }
    }
    Ok(())
}

fn require_view(module: &ArrayViewModule, id: BufferId) -> Result<&BufferView, ArrayViewError> {
    module
        .views
        .get(&id)
        .ok_or(ArrayViewError::UnknownBuffer { buffer: id })
}

fn verify_dest_write(
    module: &ArrayViewModule,
    dest: &DestinationBuffer,
) -> Result<(), ArrayViewError> {
    let view = require_view(module, dest.view_id)?;
    if !view.provenance.permits_write() {
        return Err(ArrayViewError::WriteWithoutExclusiveLease {
            buffer: dest.view_id,
        });
    }
    let quota = module
        .regions
        .get(&dest.region_id)
        .ok_or(ArrayViewError::UnknownRegion {
            region: dest.region_id,
        })?;
    if quota.retired {
        return Err(ArrayViewError::RegionRetired {
            region: dest.region_id,
        });
    }
    if dest.written_bytes > dest.capacity_bytes {
        return Err(ArrayViewError::DestinationOverflow {
            buffer: dest.view_id,
            written: dest.written_bytes,
            capacity: dest.capacity_bytes,
        });
    }
    if dest.capacity_bytes > quota.cap_bytes {
        return Err(ArrayViewError::QuotaExceeded {
            region: dest.region_id,
            requested: dest.capacity_bytes,
            remaining: quota.cap_bytes,
        });
    }
    Ok(())
}

fn verify_region_retire(
    module: &ArrayViewModule,
    region: RegionQuotaId,
) -> Result<(), ArrayViewError> {
    if !module.regions.contains_key(&region) {
        return Err(ArrayViewError::UnknownRegion { region });
    }
    for view in module.views.values() {
        if view.region == Some(region) && !view.provenance.is_reclaimable() {
            return Err(ArrayViewError::RegionRetireWhilePinned {
                region,
                buffer: view.id,
            });
        }
    }
    Ok(())
}
