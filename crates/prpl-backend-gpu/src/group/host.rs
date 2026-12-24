//! Scoped host adapter for testing real asynchronous completion and
//! executing software routes. CPU identities here name logical workers.
use super::{
    Device, Driver, Event, Failure, Job, Kernel, Limits, Placement, Precision, Provider, Select,
    Slot, Window, execute,
};
use std::{
    ops::Range,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, Scope, ScopedJoinHandle},
};

type Command<T> = (Range<usize>, Vec<T>);
type Completion<T> = (usize, Vec<T>);

struct HostSlot<'scope, T> {
    id: Device,
    width: usize,
    buffer: Option<Vec<T>>,
    input: Option<SyncSender<Command<T>>>,
    output: Receiver<Completion<T>>,
    handle: Option<ScopedJoinHandle<'scope, ()>>,
}

impl<T> Drop for HostSlot<'_, T> {
    fn drop(&mut self) {
        // At most one outstanding completion fits in the return channel.
        // Closing the input allows the worker to stop even during unwinding.
        self.input.take();
        if let Some(worker) = self.handle.take() {
            let _ = worker.join();
        }
    }
}

impl<T: Copy> Slot<T> for HostSlot<'_, T> {
    fn submit(&mut self, units: Range<usize>) -> Result<(), Failure> {
        let lost = Failure::Lost(self.id);
        let mut buffer = self.buffer.take().ok_or(lost)?;
        let len = units.len() * self.width;
        if len > buffer.len() {
            return Err(Failure::Shape);
        }
        buffer.truncate(len);
        self.input
            .as_ref()
            .ok_or(lost)?
            .send((units, buffer))
            .map_err(|_| lost)
    }

    fn finish(&mut self, private: &mut [T], stop: &AtomicBool) -> Result<usize, Failure> {
        let (count, buffer) = self.output.recv().map_err(|_| Failure::Lost(self.id))?;
        if stop.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        if buffer.len() != private.len() || count != private.len() {
            return Err(Failure::Short(self.id));
        }
        private.copy_from_slice(&buffer);
        self.buffer = Some(buffer);
        Ok(count)
    }
}

struct Host<'scope, 'env, F> {
    scope: &'scope Scope<'scope, 'env>,
    job: Job,
    devices: Vec<Device>,
    compute: &'env F,
}

fn buffer<T: Default + Copy>(count: usize, id: Device) -> Result<Vec<T>, Failure> {
    let mut data = Vec::new();
    data.try_reserve_exact(count)
        .map_err(|_| Failure::Refused(id))?;
    data.resize(count, T::default());
    Ok(data)
}

impl<'scope, T, F> Driver<T> for Host<'scope, '_, F>
where
    T: Default + Copy + Send + 'scope,
    F: Fn(Range<usize>, &mut [T], &mut [u8]) -> usize + Sync,
{
    type Allocation = HostSlot<'scope, T>;

    fn job(&self) -> Job {
        self.job
    }

    fn visible(&self) -> Vec<Device> {
        self.devices.clone()
    }

    fn supports(&self, device: Device, kernel: Kernel, precision: Precision) -> bool {
        self.devices.contains(&device)
            && kernel == self.job.kernel
            && precision == self.job.precision
    }

    fn reserve(&self, id: Device, window: Window) -> Result<Self::Allocation, Failure> {
        let data = buffer(window.units * self.job.width, id)?;
        let mut scratch = buffer(window.scratch, id)?;
        let (input, commands) = mpsc::sync_channel::<Command<T>>(1);
        let (events, output) = mpsc::sync_channel(1);
        let compute = self.compute;
        let handle = thread::Builder::new()
            .spawn_scoped(self.scope, move || {
                while let Ok((units, mut dst)) = commands.recv() {
                    let count = compute(units, &mut dst, &mut scratch);
                    if events.send((count, dst)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| Failure::Refused(id))?;
        Ok(HostSlot {
            id,
            width: self.job.width,
            buffer: Some(data),
            input: Some(input),
            output,
            handle: Some(handle),
        })
    }
}

/// Host worker allowance and optional explicit subset, in partition order.
pub struct HostGroup<'a> {
    workers: usize,
    selected: Option<&'a [Select]>,
}

impl<'a> HostGroup<'a> {
    /// Limit a launch to explicitly selected logical workers within the allowance.
    pub const fn explicit(workers: usize, selected: &'a [Select]) -> Self {
        Self {
            workers,
            selected: Some(selected),
        }
    }
}

impl From<usize> for HostGroup<'_> {
    fn from(workers: usize) -> Self {
        Self {
            workers,
            selected: None,
        }
    }
}

/// Run software kernels on at most the caller's assigned worker budget.
/// The kernel borrows its inputs and must return the number of initialized
/// output scalars. Each worker receives one private result and scratch
/// buffer. Cancellation drains running callbacks before returning.
/// Logical worker numbers are local to this invocation.
pub fn execute_host<'a, T, F>(
    job: Job,
    workers: impl Into<HostGroup<'a>>,
    limits: Limits,
    output: &mut [T],
    stop: &AtomicBool,
    compute: F,
    trace: impl FnMut(Event),
) -> Result<(), Failure>
where
    T: Default + Copy + Send,
    F: Fn(Range<usize>, &mut [T], &mut [u8]) -> usize + Sync,
{
    if job.output_bytes(output)? > limits.output {
        return Err(Failure::HostBudget);
    }
    let group = workers.into();
    let count = if group.selected.is_some() {
        group.workers
    } else {
        group.workers.min(job.units.max(1))
    };
    let mut devices = Vec::new();
    devices
        .try_reserve_exact(count)
        .map_err(|_| Failure::HostBudget)?;
    devices.extend((0..count).map(|id| Device(Provider::Cpu, id as u128)));
    let selectors: Vec<_> = devices.iter().copied().map(Select::Exact).collect();
    thread::scope(|scope| {
        let driver = Host {
            scope,
            job,
            devices,
            compute: &compute,
        };
        execute(
            &driver,
            Placement::Explicit(group.selected.unwrap_or(&selectors)),
            limits,
            output,
            stop,
            trace,
        )
    })
}
