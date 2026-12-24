//! Synthetic driver with separate pending work, reservation and release accounting.
use prpl_backend_gpu::group::{
    Device, Driver, Event, Failure, Job, Kernel, Limits, Placement, Precision, Provider, Select,
    Slot, Window, execute,
};
use std::{
    cell::RefCell,
    ops::Range,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};

const A: Device = Device(Provider::Cuda, 80);
const B: Device = Device(Provider::Cuda, 20);
const C: Device = Device(Provider::Hip, 20);
const CPU: Device = Device(Provider::Cpu, 0);
const BOTH: &[Select] = &[Select::Exact(A), Select::Exact(B)];
const LIMITS: Limits = Limits {
    device: 128,
    staging: 48,
    output: 28,
};
const JOB: Job = Job {
    kernel: Kernel::Saxpy,
    precision: Precision::F32,
    units: 7,
    width: 1,
    input: 8,
    scratch: 8,
    pure: true,
};

#[derive(Default)]
struct Log {
    opened: Vec<Device>,
    pending: Vec<Device>,
    completed: Vec<Device>,
    cancelled: Vec<Device>,
    released: Vec<Device>,
}

struct Fixture {
    visible: Vec<Device>,
    precision: Precision,
    fault: Option<Failure>,
    job: Job,
    log: Rc<RefCell<Log>>,
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            visible: vec![A, B, C, CPU],
            precision: Precision::F32,
            fault: None,
            job: JOB,
            log: Rc::default(),
        }
    }
}

struct Ticket {
    id: Device,
    pending: Option<Range<usize>>,
    fault: Option<Failure>,
    capacity: usize,
    log: Rc<RefCell<Log>>,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut log = self.log.borrow_mut();
        if self.pending.take().is_some() {
            log.cancelled.push(self.id);
            log.pending.retain(|d| *d != self.id);
        }
        log.released.push(self.id);
    }
}

impl Driver<f32> for Fixture {
    type Allocation = Ticket;
    fn job(&self) -> Job {
        self.job
    }
    fn visible(&self) -> Vec<Device> {
        self.visible.clone()
    }
    fn supports(&self, device: Device, kernel: Kernel, precision: Precision) -> bool {
        device != C || (kernel == Kernel::Saxpy && precision == self.precision)
    }
    fn reserve(&self, id: Device, window: Window) -> Result<Ticket, Failure> {
        if self.fault == Some(Failure::Refused(id)) {
            return Err(Failure::Refused(id));
        }
        assert_eq!(window.input, 8 * window.units);
        assert_eq!(window.output, 4 * window.units);
        assert_eq!(window.staging, 12 * window.units);
        assert_eq!(window.scratch, 8 * window.units);
        self.log.borrow_mut().opened.push(id);
        Ok(Ticket {
            id,
            pending: None,
            fault: self.fault,
            capacity: window.units,
            log: self.log.clone(),
        })
    }
}

impl Slot<f32> for Ticket {
    fn submit(&mut self, span: Range<usize>) -> Result<(), Failure> {
        assert!(self.pending.is_none());
        assert!(span.len() <= self.capacity);
        self.pending = Some(span);
        self.log.borrow_mut().pending.push(self.id);
        Ok(())
    }

    fn finish(&mut self, dst: &mut [f32], _: &AtomicBool) -> Result<usize, Failure> {
        dst.fill(-9.);
        if self.fault == Some(Failure::Lost(self.id)) {
            return Err(Failure::Lost(self.id));
        }
        let span = self.pending.take().unwrap();
        assert_eq!(dst.len(), span.len());
        for (i, p) in span.zip(dst.iter_mut()) {
            let x = f32::from(u16::try_from(i).unwrap());
            *p = 2. * x + (x * x + 1.);
        }
        let mut log = self.log.borrow_mut();
        log.pending.retain(|d| *d != self.id);
        log.completed.push(self.id);
        Ok(dst.len())
    }
}

fn launch(driver: &Fixture, placement: Placement<'_>, dst: &mut [f32]) -> Result<(), Failure> {
    execute(
        driver,
        placement,
        LIMITS,
        dst,
        &AtomicBool::new(false),
        drop,
    )
}

#[test]
fn visibility_is_resolved_for_every_launch() {
    let mut driver = Fixture::default();
    let mut output = [0.0; 7];
    let first = Select::Ordinal(Provider::Cuda, 0);
    launch(&driver, Placement::Explicit(&[first]), &mut output).unwrap();
    driver.visible.swap(0, 1);
    launch(
        &driver,
        Placement::Explicit(&[first, Select::Exact(A)]),
        &mut output,
    )
    .unwrap();
    assert_eq!(driver.log.borrow().opened, [A, B, A]);
    assert_eq!(
        output.map(f32::to_bits),
        [1.0_f32, 4., 9., 16., 25., 36., 49.].map(f32::to_bits)
    );
}

#[test]
fn bad_selection_never_opens_a_slot() {
    let mut driver = Fixture::default();
    let mut output = [0.; 7];
    let missing = Select::Ordinal(Provider::Hip, 1);
    for (selectors, error) in [
        (vec![], Failure::Empty),
        (
            vec![Select::Exact(A), Select::Ordinal(Provider::Cuda, 0)],
            Failure::Duplicate(A),
        ),
        (vec![Select::Exact(A), missing], Failure::Missing(missing)),
    ] {
        assert_eq!(
            launch(&driver, Placement::Explicit(&selectors), &mut output),
            Err(error)
        );
    }
    driver.visible.push(B);
    assert_eq!(
        launch(&driver, Placement::Explicit(BOTH), &mut output),
        Err(Failure::Duplicate(B))
    );
    assert!(driver.log.borrow().opened.is_empty());
}

#[test]
fn every_selected_member_must_support_the_operation_and_precision() {
    let mut driver = Fixture::default();
    let selection = Placement::Explicit(&[Select::Exact(A), Select::Exact(C)]);
    driver.job.kernel = Kernel::Matrix;
    assert_eq!(
        launch(&driver, selection, &mut [0.; 7]),
        Err(Failure::Unsupported(C))
    );
    driver.job = JOB;
    driver.precision = Precision::F64;
    assert_eq!(
        launch(&driver, selection, &mut [0.; 7]),
        Err(Failure::Unsupported(C))
    );
    assert!(driver.log.borrow().opened.is_empty());
    driver.precision = Precision::F32;
    launch(&driver, selection, &mut [0.; 7]).unwrap();
}

#[test]
fn second_reservation_refusal_releases_the_first_before_retry() {
    let mut driver = Fixture {
        fault: Some(Failure::Refused(B)),
        ..Fixture::default()
    };
    let mut dst = [8.; 7];
    assert_eq!(
        launch(&driver, Placement::Explicit(BOTH), &mut dst),
        Err(Failure::Refused(B))
    );
    assert_eq!(dst.map(f32::to_bits), [8.0_f32.to_bits(); 7]);
    assert_eq!(driver.log.borrow().released, [A]);
    assert!(driver.log.borrow().completed.is_empty());
    driver.fault = None;
    launch(&driver, Placement::Explicit(BOTH), &mut dst).unwrap();
    assert_eq!(driver.log.borrow().released, [A, A, B]);
}

#[test]
fn explicit_loss_discards_completed_peer_then_group_is_reusable() {
    let mut driver = Fixture {
        fault: Some(Failure::Lost(B)),
        ..Fixture::default()
    };
    let mut dst = [8.; 7];
    let selection = Placement::Explicit(&[Select::Exact(B), Select::Exact(A)]);
    assert_eq!(launch(&driver, selection, &mut dst), Err(Failure::Lost(B)));
    assert_eq!(driver.log.borrow().completed, [A]);
    assert_eq!(driver.log.borrow().cancelled, [B]);
    assert_eq!(driver.log.borrow().released, [B, A]);
    assert!(driver.log.borrow().pending.is_empty());
    assert_eq!(dst.map(f32::to_bits), [8.0_f32.to_bits(); 7]);
    driver.fault = None;
    launch(&driver, selection, &mut dst).unwrap();
    assert_eq!(
        dst.map(f32::to_bits),
        [1.0_f32, 4., 9., 16., 25., 36., 49.].map(f32::to_bits)
    );
}

#[test]
fn automatic_retry_is_private_and_requires_purity() {
    for pure in [true, false] {
        let driver = Fixture {
            job: Job { pure, ..JOB },
            fault: Some(Failure::Lost(A)),
            ..Fixture::default()
        };
        let mut dst = [8.; 7];
        let mut events = Vec::new();
        let selection = Placement::Automatic(BOTH, Select::Exact(CPU));
        let result = execute(
            &driver,
            selection,
            LIMITS,
            &mut dst,
            &AtomicBool::new(false),
            |e| events.push(e),
        );
        assert!(events.contains(&Event::Discarded(Failure::Lost(A))));
        assert_eq!(driver.log.borrow().opened.contains(&CPU), pure);
        if pure {
            result.unwrap();
            assert_eq!(events.last(), Some(&Event::Committed(28)));
            assert_eq!(
                dst.map(f32::to_bits),
                [1.0_f32, 4., 9., 16., 25., 36., 49.].map(f32::to_bits)
            );
        } else {
            assert_eq!(result, Err(Failure::Lost(A)));
            assert_eq!(dst.map(f32::to_bits), [8.0_f32.to_bits(); 7]);
        }
    }
}

#[test]
fn stopping_two_pending_events_releases_each_slot_once() {
    let driver = Fixture::default();
    let stop = AtomicBool::new(false);
    let mut dst = [8.; 7];
    let result = execute(
        &driver,
        Placement::Automatic(BOTH, Select::Exact(CPU)),
        LIMITS,
        &mut dst,
        &stop,
        |event| {
            if matches!(event, Event::Submitted(B, _)) {
                stop.store(true, Ordering::Release);
            }
        },
    );
    assert_eq!(result, Err(Failure::Cancelled));
    let log = driver.log.borrow();
    assert_eq!(log.released, [A, B]);
    assert_eq!(log.cancelled, [A, B]);
    assert!(log.completed.is_empty() && log.pending.is_empty());
    assert_eq!(dst.map(f32::to_bits), [8.0_f32.to_bits(); 7]);
}

#[test]
fn byte_limits_include_staging_and_scratch() {
    let mut driver = Fixture::default();
    for (limits, error) in [
        (
            Limits {
                staging: 11,
                ..LIMITS
            },
            Failure::Refused(A),
        ),
        (
            Limits {
                device: 31,
                ..LIMITS
            },
            Failure::Refused(A),
        ),
        (
            Limits {
                output: 27,
                ..LIMITS
            },
            Failure::HostBudget,
        ),
    ] {
        let result = execute(
            &driver,
            Placement::Explicit(BOTH),
            limits,
            &mut [0.; 7],
            &AtomicBool::new(false),
            drop,
        );
        assert_eq!(result, Err(error));
    }
    driver.job.input = usize::MAX;
    assert_eq!(
        launch(&driver, Placement::Explicit(BOTH), &mut [0.; 7]),
        Err(Failure::Shape)
    );
    assert!(driver.log.borrow().opened.is_empty());
}
