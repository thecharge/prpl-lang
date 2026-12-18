//! Simulated slab control bytes (`EMPTY|LIVE|PINNED|SPILLED`), whole-region CLOCK
//! cold spill (`T-R`/`S-R`) with p99/p99.9 compaction pause tracking, and
//! deterministic multi-node `@stage` latency/loss/partition simulator (`Task 5.5`).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Slab control byte state (`R-MEM-9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotState {
    /// Unallocated slot.
    Empty,
    /// Hot allocated slot in RAM.
    Live,
    /// Pinned slot (`@pin` / C / GPU) that can never spill or move.
    Pinned,
    /// Cold slot whose owning whole region spilled to disk (`T-R` / `S-R`).
    Spilled,
}

/// One simulated slab slot with control byte, 7-bit owner hash, and CLOCK ref bit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlabSlot {
    /// Control-byte state.
    pub state: SlotState,
    /// 7-bit owner hash (`0..128`).
    pub owner_hash: u8,
    /// CLOCK sweep reference bit.
    pub ref_bit: bool,
    /// Owning region ID.
    pub region_id: u32,
    /// Slot payload size in bytes.
    pub bytes: u64,
}

/// Lifecycle status of one simulated region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionStatus {
    /// Actively executing task region (ineligible for spill).
    Active,
    /// Paused task region (eligible for CLOCK spill unless `no_spill`).
    Paused,
    /// Whole region currently spilled to cold disk.
    Spilled,
}

/// Metadata for one whole region tracked by the simulated allocator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionMeta {
    /// Region ID.
    pub id: u32,
    /// Package owner name.
    pub package: String,
    /// True when `spill_policy = "forbid"` (`NO_SPILL` + zero-wipe on free).
    pub no_spill: bool,
    /// Current region lifecycle status.
    pub status: RegionStatus,
    /// Total bytes held in this region.
    pub bytes: u64,
    /// True after volatile zero-wipe on scope free (`spill_policy = "forbid"`).
    pub zero_wiped: bool,
}

/// Slot state summary emitted by `prpl profile --slots`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotProfile {
    /// Count of `EMPTY` slots.
    pub empty: usize,
    /// Count of `LIVE` slots.
    pub live: usize,
    /// Count of `PINNED` slots.
    pub pinned: usize,
    /// Count of `SPILLED` slots.
    pub spilled: usize,
    /// Total cold spill events executed.
    pub spill_events: u64,
    /// Total cold reload events executed.
    pub reload_events: u64,
    /// Recorded p99 incremental compaction/spill pause in microseconds.
    pub p99_pause_us: u64,
    /// Recorded p99.9 incremental compaction/spill pause in microseconds.
    pub p999_pause_us: u64,
}

/// Simulated PRPL allocator supporting `tree`/`slab`, whole-region CLOCK spill (`T-R`/`S-R`),
/// `NO_SPILL` volatile zero-wipe, and simulated-clock pause histograms.
#[derive(Debug, Clone)]
pub struct SimulatedAllocator {
    /// Global RAM budget in bytes before triggering CLOCK eviction.
    pub ram_budget_bytes: u64,
    /// Whether disk spill is enabled (`spill = "disk"` vs `"none"`).
    pub allow_spill: bool,
    /// All slab slots.
    pub slots: Vec<SlabSlot>,
    /// Regions keyed deterministically by region ID.
    pub regions: BTreeMap<u32, RegionMeta>,
    clock_hand: usize,
    next_region_id: u32,
    spill_events: u64,
    reload_events: u64,
    pause_samples_us: Vec<u64>,
}

impl SimulatedAllocator {
    /// Create a simulated allocator with `slot_count` slab slots and `ram_budget_bytes`.
    pub fn new(slot_count: usize, ram_budget_bytes: u64, allow_spill: bool) -> Self {
        let slots = (0..slot_count)
            .map(|_| SlabSlot {
                state: SlotState::Empty,
                owner_hash: 0,
                ref_bit: false,
                region_id: 0,
                bytes: 0,
            })
            .collect();
        Self {
            ram_budget_bytes,
            allow_spill,
            slots,
            regions: BTreeMap::new(),
            clock_hand: 0,
            next_region_id: 1,
            spill_events: 0,
            reload_events: 0,
            pause_samples_us: Vec::new(),
        }
    }

    /// Open a new task/scope region.
    pub fn open_region(&mut self, package: &str, no_spill: bool) -> u32 {
        let id = self.next_region_id;
        self.next_region_id += 1;
        self.regions.insert(
            id,
            RegionMeta {
                id,
                package: package.to_owned(),
                no_spill,
                status: RegionStatus::Active,
                bytes: 0,
                zero_wiped: false,
            },
        );
        id
    }

    /// Pause a region (making it eligible for whole-region CLOCK spill unless `no_spill`).
    pub fn pause_region(&mut self, region_id: u32) {
        if let Some(reg) = self.regions.get_mut(&region_id) {
            reg.status = RegionStatus::Paused;
        }
    }

    /// Allocate one slot in `region_id`, triggering whole-region CLOCK spill if RAM budget exceeded.
    pub fn alloc_slot(
        &mut self,
        region_id: u32,
        bytes: u64,
        pinned: bool,
    ) -> Result<usize, &'static str> {
        let remaining = self
            .ram_budget_bytes
            .checked_sub(bytes)
            .ok_or(prpl_diag::code::F008)?;
        while self.live_ram_bytes() > remaining {
            if !self.allow_spill {
                return Err(prpl_diag::code::F008);
            }
            if !self.clock_evict_one_region() {
                return Err(prpl_diag::code::F008);
            }
        }
        let idx = self
            .slots
            .iter()
            .position(|s| s.state == SlotState::Empty)
            .ok_or(prpl_diag::code::F008)?;
        #[allow(clippy::cast_possible_truncation)]
        let owner_hash = (region_id as u8) & 0x7F;
        self.slots[idx] = SlabSlot {
            state: if pinned {
                SlotState::Pinned
            } else {
                SlotState::Live
            },
            owner_hash,
            ref_bit: true,
            region_id,
            bytes,
        };
        if let Some(reg) = self.regions.get_mut(&region_id) {
            reg.bytes = reg.bytes.saturating_add(bytes);
        }
        Ok(idx)
    }

    /// Touch a slot, reloading its whole region if currently `SPILLED` (`T-R` / `S-R`).
    pub fn touch_slot(&mut self, idx: usize) -> Result<(), &'static str> {
        let Some(slot) = self.slots.get(idx) else {
            return Err(prpl_diag::code::F003);
        };
        let region_id = slot.region_id;
        if slot.state == SlotState::Spilled {
            self.reload_region(region_id);
        }
        if let Some(s) = self.slots.get_mut(idx) {
            s.ref_bit = true;
        }
        Ok(())
    }

    /// Free an entire region in O(1) logical step, zero-wiping if `no_spill` (`spill_policy = "forbid"`).
    pub fn free_region(&mut self, region_id: u32) {
        for slot in &mut self.slots {
            if slot.region_id == region_id {
                slot.state = SlotState::Empty;
                slot.ref_bit = false;
                slot.bytes = 0;
                slot.region_id = 0;
            }
        }
        if let Some(reg) = self.regions.get_mut(&region_id) {
            reg.bytes = 0;
            reg.status = RegionStatus::Paused;
            if reg.no_spill {
                reg.zero_wiped = true;
            }
        }
    }

    /// Current live + pinned RAM bytes resident in memory.
    pub fn live_ram_bytes(&self) -> u64 {
        self.slots
            .iter()
            .filter(|s| matches!(s.state, SlotState::Live | SlotState::Pinned))
            .map(|s| s.bytes)
            .sum()
    }

    /// Whole-region CLOCK sweep: clears ref bits on first pass and spills the first
    /// cold, paused, non-pinned, spill-allowed region (`T-R` / `S-R`).
    fn clock_evict_one_region(&mut self) -> bool {
        let n = self.slots.len();
        if n == 0 {
            return false;
        }
        for _ in 0..(n * 2) {
            let idx = self.clock_hand % n;
            self.clock_hand = (self.clock_hand + 1) % n;
            let slot = &mut self.slots[idx];
            if slot.state != SlotState::Live {
                continue;
            }
            let rid = slot.region_id;
            let eligible = self
                .regions
                .get(&rid)
                .is_some_and(|r| r.status == RegionStatus::Paused && !r.no_spill);
            if !eligible {
                continue;
            }
            if slot.ref_bit {
                slot.ref_bit = false;
                continue;
            }
            self.spill_region(rid);
            return true;
        }
        false
    }

    fn spill_region(&mut self, region_id: u32) {
        let mut spilled_bytes = 0u64;
        for slot in &mut self.slots {
            if slot.region_id == region_id && slot.state == SlotState::Live {
                slot.state = SlotState::Spilled;
                spilled_bytes += slot.bytes;
            }
        }
        if let Some(reg) = self.regions.get_mut(&region_id) {
            reg.status = RegionStatus::Spilled;
        }
        self.spill_events += 1;
        // Simulated sequential NVMe write pause: 50 us + 1 us per 4 KiB.
        self.pause_samples_us.push(50 + spilled_bytes / 4096);
    }

    fn reload_region(&mut self, region_id: u32) {
        let mut reloaded_bytes = 0u64;
        for slot in &mut self.slots {
            if slot.region_id == region_id && slot.state == SlotState::Spilled {
                slot.state = SlotState::Live;
                slot.ref_bit = true;
                reloaded_bytes += slot.bytes;
            }
        }
        if let Some(reg) = self.regions.get_mut(&region_id) {
            reg.status = RegionStatus::Active;
        }
        self.reload_events += 1;
        self.pause_samples_us.push(40 + reloaded_bytes / 4096);
    }

    /// Compute slot profile and p99 / p99.9 compaction/spill pauses (`prpl profile --slots`).
    pub fn slot_profile(&self) -> SlotProfile {
        let mut prof = SlotProfile {
            spill_events: self.spill_events,
            reload_events: self.reload_events,
            ..SlotProfile::default()
        };
        for s in &self.slots {
            match s.state {
                SlotState::Empty => prof.empty += 1,
                SlotState::Live => prof.live += 1,
                SlotState::Pinned => prof.pinned += 1,
                SlotState::Spilled => prof.spilled += 1,
            }
        }
        if !self.pause_samples_us.is_empty() {
            let mut sorted = self.pause_samples_us.clone();
            sorted.sort_unstable();
            prof.p99_pause_us = percentile_u64(&sorted, 990);
            prof.p999_pause_us = percentile_u64(&sorted, 999);
        }
        prof
    }
}

fn percentile_u64(sorted: &[u64], permille: usize) -> u64 {
    let idx = (sorted.len().saturating_sub(1) * permille) / 1000;
    sorted[idx]
}

/// Typed distributed node failure returned by `@stage` simulator (`B-DST-2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeError {
    /// Target node is isolated by a network partition.
    Partitioned(String),
    /// Simulated packet drop / timeout.
    Timeout(String),
}

/// Deterministic multi-node `@stage` latency, packet-loss, and partition simulator (`B-DST-2`).
#[derive(Debug, Clone)]
pub struct ClusterSimulator {
    state: u64,
    /// Base simulated RPC latency in milliseconds.
    pub base_latency_ms: u64,
    /// Percentage (`0..=100`) of RPCs deterministically dropped.
    pub drop_rate_pct: u8,
    /// Nodes currently partitioned off from the cluster.
    pub partitioned: BTreeSet<String>,
    /// Cumulative simulated clock in milliseconds.
    pub clock_ms: u64,
}

impl ClusterSimulator {
    /// Create a seeded deterministic cluster simulator.
    pub fn new(seed: u64, base_latency_ms: u64, drop_rate_pct: u8) -> Self {
        Self {
            state: seed.max(1),
            base_latency_ms,
            drop_rate_pct: drop_rate_pct.min(100),
            partitioned: BTreeSet::new(),
            clock_ms: 0,
        }
    }

    /// Isolate `node` inside a simulated split-brain partition.
    pub fn partition_node(&mut self, node: &str) {
        self.partitioned.insert(node.to_owned());
    }

    /// Heal a partitioned `node`.
    pub fn heal_node(&mut self, node: &str) {
        self.partitioned.remove(node);
    }

    /// Simulate sending a closed payload to `node` for `@stage(stage)`.
    pub fn send_stage(&mut self, stage: &str, node: &str) -> Result<u64, NodeError> {
        if self.partitioned.contains(node) {
            return Err(NodeError::Partitioned(format!(
                "stage '{stage}' cannot reach partitioned node '{node}'"
            )));
        }
        let roll = self.next_u64() % 100;
        let jitter = self.next_u64() % 5;
        let elapsed = self.base_latency_ms + jitter;
        self.clock_ms = self.clock_ms.saturating_add(elapsed);
        if roll < u64::from(self.drop_rate_pct) {
            return Err(NodeError::Timeout(format!(
                "stage '{stage}' timed out calling '{node}'"
            )));
        }
        Ok(elapsed)
    }

    fn next_u64(&mut self) -> u64 {
        // Deterministic xorshift64* PRNG.
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}
