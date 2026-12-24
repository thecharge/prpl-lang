//! Synthetic byte transfers. Providers have separate address spaces.
use prpl_backend_gpu::group::{Bridge, Destination, Device, Failure, Provider, Route, transfer};
use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};

const A: Device = Device(Provider::Cuda, 5);
const B: Device = Device(Provider::Cuda, 6);
const C: Device = Device(Provider::Hip, 6);
const PAYLOAD: &[u8] = b"\x00\xff\x80abcdef\x00";

struct Source {
    id: Device,
    short: Option<Device>,
    freed: Rc<Cell<usize>>,
    probes: Cell<usize>,
}
impl Source {
    fn new(id: Device) -> Self {
        Self {
            id,
            short: None,
            freed: Rc::default(),
            probes: Cell::default(),
        }
    }
}
struct Copy {
    bytes: Vec<u8>,
    freed: Rc<Cell<usize>>,
    short: bool,
}
impl Drop for Copy {
    fn drop(&mut self) {
        self.freed.set(self.freed.get() + 1);
    }
}
impl Destination for Copy {
    fn upload(&mut self, offset: usize, data: &[u8]) -> Result<usize, Failure> {
        self.bytes[offset..offset + data.len()].copy_from_slice(data);
        Ok(data.len() - usize::from(self.short && offset == 3))
    }
}
impl Bridge for Source {
    type Target = Copy;
    fn source(&self) -> Device {
        self.id
    }
    fn bytes(&self) -> usize {
        PAYLOAD.len()
    }
    fn peer_allowed(&self, to: Device) -> bool {
        self.probes.set(self.probes.get() + 1);
        assert_eq!(self.id.0, to.0);
        self.id == B && to == A
    }
    fn allocate(&self, to: Device) -> Result<Copy, Failure> {
        Ok(Copy {
            bytes: vec![0; PAYLOAD.len()],
            freed: self.freed.clone(),
            short: self.short == Some(to),
        })
    }
    fn direct(&self, target: &mut Copy) -> Result<usize, Failure> {
        target.bytes.copy_from_slice(PAYLOAD);
        Ok(PAYLOAD.len() - usize::from(target.short))
    }
    fn download(&self, offset: usize, data: &mut [u8]) -> Result<usize, Failure> {
        assert!(data.len() <= 3);
        data.copy_from_slice(&PAYLOAD[offset..offset + data.len()]);
        Ok(data.len() - usize::from(self.short == Some(self.id) && offset == 3))
    }
}

#[test]
fn denied_peers_and_cross_provider_routes_use_one_bounded_window() {
    for (from, to) in [(A, B), (A, C), (C, A)] {
        let source = Source::new(from);
        let mut events = Vec::new();
        let data = transfer(&source, to, 10, 3, &AtomicBool::new(false), |e| {
            events.push(e);
        })
        .unwrap();
        assert_eq!(data.bytes, PAYLOAD);
        assert_eq!(
            events,
            [0..3, 3..6, 6..9, 9..10].map(|span| Route::Staged(from, to, span))
        );
        assert_eq!(source.probes.get(), usize::from(from.0 == to.0));
        drop(data);
        assert_eq!(source.freed.get(), 1);
    }
    let source = Source::new(B);
    let mut events = Vec::new();
    let data = transfer(&source, A, 10, 0, &AtomicBool::new(false), |e| {
        events.push(e);
    })
    .unwrap();
    assert_eq!(events, [Route::Peer(B, A, 10)]);
    assert_eq!(data.bytes, PAYLOAD);
}

#[test]
fn short_reads_and_writes_never_return_a_partial_copy() {
    for (from, to, short) in [(A, B, A), (A, B, B), (B, A, A)] {
        let mut source = Source::new(from);
        source.short = Some(short);
        let stop = AtomicBool::new(false);
        assert_eq!(
            transfer(&source, to, 10, 3, &stop, drop).err(),
            Some(Failure::Short(short))
        );
        assert_eq!(source.freed.get(), 1);
        source.short = None;
        assert_eq!(
            transfer(&source, to, 10, 3, &stop, drop).unwrap().bytes,
            PAYLOAD
        );
        assert_eq!(source.freed.get(), 2);
    }
}

#[test]
fn cancel_during_transfer_and_repair_the_budget() {
    let source = Source::new(A);
    let stop = AtomicBool::new(false);
    assert_eq!(
        transfer(&source, B, 9, 3, &stop, drop).err(),
        Some(Failure::Refused(B))
    );
    assert_eq!(
        transfer(&source, B, 10, 0, &stop, drop).err(),
        Some(Failure::HostBudget)
    );
    assert_eq!(source.freed.get(), 0);
    let mut events = Vec::new();
    let result = transfer(&source, B, 10, 3, &stop, |event| {
        events.push(event);
        stop.store(true, Ordering::Release);
    });
    assert_eq!(result.err(), Some(Failure::Cancelled));
    assert_eq!(events, [Route::Staged(A, B, 0..3)]);
    assert_eq!(source.freed.get(), 1);
    stop.store(false, Ordering::Release);
    assert_eq!(
        transfer(&source, B, 10, 3, &stop, drop).unwrap().bytes,
        PAYLOAD
    );
}
