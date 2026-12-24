//! Transactional scheduling for independent device ranges.
//!
//! A backend takes a fresh visibility snapshot at each attempt. It holds a
//! reservation for a single window per device. A window cannot be submitted
//! again before its previous download has completed. Only the coordinator
//! writes the caller's output, after every reservation has been released.

mod host;
mod transfer;
pub use host::{HostGroup, execute_host};
pub use transfer::{Bridge, Destination, Route, transfer};

use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

/// Provider namespace for visible ordinals.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Provider {
    /// Host computation.
    Cpu,
    /// CUDA driver.
    Cuda,
    /// HIP runtime.
    Hip,
}

/// Persistent identity supplied by the adapter, independent of visibility order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Device(pub Provider, pub u128);

/// A launch-time selector. Ordinals start at zero within a provider.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Select {
    /// Resolve within this launch's snapshot.
    Ordinal(Provider, usize),
    /// Require exactly this device, including after reordering.
    Exact(Device),
}

/// Smallest indivisible unit of a particular kernel invocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kernel {
    /// One output element.
    Saxpy,
    /// One matrix row.
    Matrix,
    /// One complete transform.
    Fft,
    /// One fixed reduction leaf, independent of device count.
    Reduction,
}

/// Scalar ABI, checked before allocating any device buffers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Precision {
    /// IEEE binary32.
    F32,
    /// IEEE binary64.
    F64,
}

/// Per-operation contract supplied by a backend.
#[derive(Clone, Copy, Debug)]
pub struct Job {
    /// Operation to check on each participant.
    pub kernel: Kernel,
    /// Storage width of each output scalar.
    pub precision: Precision,
    /// Total indivisible units.
    pub units: usize,
    /// Output scalars per unit, including both channels of a complex value.
    pub width: usize,
    /// Maximum bytes read per unit.
    pub input: usize,
    /// Maximum temporary bytes per unit.
    pub scratch: usize,
    /// Read-only inputs, private outputs, no external effects. Required for retry.
    pub pure: bool,
}

/// Hard limits per device. The host output budget applies to the whole job.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Total input, output, scratch and staging bytes per participant.
    pub device: usize,
    /// Maximum bytes staged per participant, including upload and download.
    pub staging: usize,
    /// Maximum bytes for private result assembly.
    pub output: usize,
}

/// One preflighted reservation. All byte counts include the whole window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Window {
    /// Maximum units submitted before a completion barrier.
    pub units: usize,
    /// Bytes for input buffers.
    pub input: usize,
    /// Bytes for output buffers.
    pub output: usize,
    /// Kernel workspace bytes.
    pub scratch: usize,
    /// Private host transfer bytes.
    pub staging: usize,
}

/// Group execution error. No caller output changes on error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    /// No devices requested.
    Empty,
    /// Ambiguous or repeating device.
    Duplicate(Device),
    /// Absent from this visibility snapshot.
    Missing(Select),
    /// Operation or precision unsupported.
    Unsupported(Device),
    /// Invalid dimensions or arithmetic overflow.
    Shape,
    /// Not enough host memory for a private result.
    HostBudget,
    /// A participant could not reserve even one unit.
    Refused(Device),
    /// A driver failed during submission or completion.
    Lost(Device),
    /// The caller stopped the group.
    Cancelled,
    /// A driver completed only part of its output.
    Short(Device),
}

/// Observations are tentative until the commit event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// Device and its memory footprint.
    Reserved(Device, Window),
    /// Half-open range of units now outstanding.
    Submitted(Device, Range<usize>),
    /// Synchronized and copied to private staging, with the byte count.
    Completed(Device, Range<usize>, usize),
    /// All resources from this attempt have been retired.
    Discarded(Failure),
    /// All result bytes are now visible.
    Committed(usize),
}

/// A single device allocation. Drop must drain or cancel outstanding work
/// before freeing the event, device memory or staging buffer. On failure,
/// the driver must retain ownership until those resources are safe to free.
pub trait Slot<T> {
    /// Submit a range using the reserved window. No borrowed host addresses
    /// may outlive their backing storage.
    fn submit(&mut self, units: Range<usize>) -> Result<(), Failure>;
    /// Wait for both kernel and copy, honoring cancellation. Return the
    /// number of initialized scalars. No further writes may follow success.
    fn finish(&mut self, private: &mut [T], stop: &AtomicBool) -> Result<usize, Failure>;
}

/// One invocation with its input allocations held through completion.
pub trait Driver<T> {
    /// Resource owner for one participant.
    type Allocation: Slot<T>;
    /// Stable shape and purity across a possible retry.
    fn job(&self) -> Job;
    /// Ordered visible identities. Recheck identity when opening a slot.
    fn visible(&self) -> Vec<Device>;
    /// Check operation and precision without reserving any storage.
    fn supports(&self, device: Device, kernel: Kernel, precision: Precision) -> bool;
    /// Reserve exactly one bounded window for this device.
    fn reserve(&self, device: Device, window: Window) -> Result<Self::Allocation, Failure>;
}

fn resolve(visible: &[Device], selector: Select) -> Result<Device, Failure> {
    let candidate = match selector {
        Select::Exact(id) => visible.iter().find(|&&entry| entry == id),
        Select::Ordinal(provider, index) => visible.iter().filter(|id| id.0 == provider).nth(index),
    };
    let id = *candidate.ok_or(Failure::Missing(selector))?;
    if visible.iter().filter(|&&entry| entry == id).count() != 1 {
        return Err(Failure::Duplicate(id));
    }
    Ok(id)
}

fn participants<T>(
    driver: &impl Driver<T>,
    job: Job,
    selectors: &[Select],
) -> Result<Vec<Device>, Failure> {
    if selectors.is_empty() {
        return Err(Failure::Empty);
    }
    let visible = driver.visible();
    let mut ids = Vec::new();
    for &selector in selectors {
        let id = resolve(&visible, selector)?;
        if ids.contains(&id) {
            return Err(Failure::Duplicate(id));
        }
        if !driver.supports(id, job.kernel, job.precision) {
            return Err(Failure::Unsupported(id));
        }
        ids.push(id);
    }
    Ok(ids)
}

impl Job {
    fn scalar(self) -> usize {
        match self.precision {
            Precision::F32 => size_of::<f32>(),
            Precision::F64 => size_of::<f64>(),
        }
    }

    fn output_bytes<T>(self, output: &[T]) -> Result<usize, Failure> {
        if self.width == 0
            || size_of::<T>() != self.scalar()
            || self.units.checked_mul(self.width) != Some(output.len())
        {
            return Err(Failure::Shape);
        }
        Ok(size_of_val(output))
    }

    fn window(self, id: Device, count: usize, limits: Limits) -> Result<Window, Failure> {
        let output = self
            .width
            .checked_mul(self.scalar())
            .ok_or(Failure::Shape)?;
        let staging = self.input.checked_add(output).ok_or(Failure::Shape)?;
        let bytes = staging
            .checked_mul(2)
            .and_then(|b| b.checked_add(self.scratch))
            .ok_or(Failure::Shape)?;
        let units = count
            .min(limits.staging / staging)
            .min(limits.device / bytes);
        if units == 0 {
            return Err(Failure::Refused(id));
        }
        Ok(Window {
            units,
            input: self.input * units,
            output: output * units,
            scratch: self.scratch * units,
            staging: staging * units,
        })
    }
}

/// Split into balanced contiguous ranges. Each extra unit goes to an earlier
/// participant. Empty partitions require no buffer or launch.
fn partition(units: usize, devices: usize, index: usize) -> Range<usize> {
    let base = units / devices;
    let tail = units % devices;
    let first = index * base + index.min(tail);
    first..first + base + usize::from(index < tail)
}

struct Lane<S> {
    device: Device,
    slot: S,
    remaining: Range<usize>,
    chunk: usize,
    pending: Option<Range<usize>>,
}

fn check_stop(stop: &AtomicBool) -> Result<(), Failure> {
    if stop.load(Ordering::Acquire) {
        Err(Failure::Cancelled)
    } else {
        Ok(())
    }
}

fn reserve<T, D: Driver<T>>(
    driver: &D,
    job: Job,
    ids: &[Device],
    limits: Limits,
    trace: &mut impl FnMut(Event),
    stop: &AtomicBool,
) -> Result<Vec<Lane<D::Allocation>>, Failure> {
    let mut lanes = Vec::new();
    for (index, &device) in ids.iter().enumerate().take(job.units) {
        check_stop(stop)?;
        let remaining = partition(job.units, ids.len(), index);
        let window = job.window(device, remaining.len(), limits)?;
        let slot = driver.reserve(device, window)?;
        lanes.push(Lane {
            device,
            slot,
            remaining,
            chunk: window.units,
            pending: None,
        });
        trace(Event::Reserved(device, window));
    }
    Ok(lanes)
}

fn dispatch<T, S: Slot<T>>(
    lanes: &mut [Lane<S>],
    job: Job,
    private: &mut [T],
    trace: &mut impl FnMut(Event),
    stop: &AtomicBool,
) -> Result<(), Failure> {
    while lanes.iter().any(|lane| !lane.remaining.is_empty()) {
        for lane in lanes.iter_mut().filter(|lane| !lane.remaining.is_empty()) {
            check_stop(stop)?;
            let start = lane.remaining.start;
            lane.remaining.start += lane.chunk.min(lane.remaining.len());
            let span = start..lane.remaining.start;
            lane.slot.submit(span.clone())?;
            lane.pending = Some(span.clone());
            trace(Event::Submitted(lane.device, span));
        }
        for lane in lanes.iter_mut().rev() {
            let Some(span) = lane.pending.take() else {
                continue;
            };
            check_stop(stop)?;
            let dst = &mut private[span.start * job.width..span.end * job.width];
            if lane.slot.finish(dst, stop)? != dst.len() {
                return Err(Failure::Short(lane.device));
            }
            trace(Event::Completed(lane.device, span, size_of_val(dst)));
        }
    }
    check_stop(stop)
}

/// Launch policy. Only automatic placement may replay after a driver failure.
#[derive(Clone, Copy, Debug)]
pub enum Placement<'a> {
    /// Require these selectors.
    Explicit(&'a [Select]),
    /// Retry this group on the specified fallback if the operation is pure.
    Automatic(&'a [Select], Select),
}

fn attempt<T>(
    driver: &impl Driver<T>,
    job: Job,
    selectors: &[Select],
    limits: Limits,
    private: &mut [T],
    stop: &AtomicBool,
    trace: &mut impl FnMut(Event),
) -> Result<(), Failure> {
    check_stop(stop)?;
    let ids = participants(driver, job, selectors)?;
    let mut lanes = reserve(driver, job, &ids, limits, trace, stop)?;
    dispatch(&mut lanes, job, private, trace, stop)?;
    drop(lanes);
    check_stop(stop)
}

/// Run a bounded job. Each attempt re-resolves all selectors, reserves all
/// slots, then executes synchronized waves. The output remains unchanged on
/// any error, including partial completion, cancellation or failed retry.
pub fn execute<T: Default + Copy>(
    driver: &impl Driver<T>,
    placement: Placement<'_>,
    limits: Limits,
    output: &mut [T],
    stop: &AtomicBool,
    mut trace: impl FnMut(Event),
) -> Result<(), Failure> {
    let job = driver.job();
    let bytes = job.output_bytes(output)?;
    if bytes > limits.output {
        return Err(Failure::HostBudget);
    }
    let mut private = Vec::new();
    private
        .try_reserve_exact(output.len())
        .map_err(|_| Failure::HostBudget)?;
    private.resize(output.len(), T::default());
    let selected = match placement {
        Placement::Explicit(ids) | Placement::Automatic(ids, _) => ids,
    };
    if let Err(error) = attempt(
        driver,
        job,
        selected,
        limits,
        &mut private,
        stop,
        &mut trace,
    ) {
        trace(Event::Discarded(error));
        let Placement::Automatic(_, fallback) = placement else {
            return Err(error);
        };
        if !job.pure
            || !matches!(
                error,
                Failure::Refused(_)
                    | Failure::Lost(_)
                    | Failure::Short(_)
                    | Failure::Unsupported(_)
                    | Failure::Missing(_)
            )
        {
            return Err(error);
        }
        private.fill(T::default());
        let result = attempt(
            driver,
            job,
            &[fallback],
            limits,
            &mut private,
            stop,
            &mut trace,
        );
        if let Err(failure) = result {
            trace(Event::Discarded(failure));
            return Err(failure);
        }
    }
    check_stop(stop)?;
    output.copy_from_slice(&private);
    trace(Event::Committed(bytes));
    Ok(())
}
