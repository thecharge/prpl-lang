//! Direction-specific transfers into private storage. A failed transfer
//! drops its destination without publishing a prefix.
use super::{Device, Failure, Provider, check_stop};
use std::{ops::Range, sync::atomic::AtomicBool};

/// Synchronized transfer observations, emitted before commit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Route {
    /// Direct copy finished in the requested direction.
    Peer(Device, Device, usize),
    /// Download and upload completed for a byte interval.
    Staged(Device, Device, Range<usize>),
}

/// Private storage. Drop must release the allocation after all outstanding
/// events have retired, even if a driver operation returns an error.
pub trait Destination {
    /// Synchronously upload one host window at a byte offset.
    fn upload(&mut self, offset: usize, data: &[u8]) -> Result<usize, Failure>;
}

/// One immutable source allocation with completed producer work.
pub trait Bridge {
    /// A distinct unpublished allocation on the receiving device.
    type Target: Destination;
    /// Source identity.
    fn source(&self) -> Device;
    /// Number of initialized source bytes.
    fn bytes(&self) -> usize;
    /// Check direct access from this source to this target. Reverse access
    /// is independent. A denial must return false.
    fn peer_allowed(&self, to: Device) -> bool;
    /// Reserve a fresh output of exactly the source size.
    fn allocate(&self, to: Device) -> Result<Self::Target, Failure>;
    /// Copy the entire allocation and wait for the target to be ready.
    fn direct(&self, target: &mut Self::Target) -> Result<usize, Failure>;
    /// Download a synchronized range into the given host window.
    fn download(&self, offset: usize, data: &mut [u8]) -> Result<usize, Failure>;
}

fn staging_buffer(bytes: usize, limit: usize) -> Result<Vec<u8>, Failure> {
    let size = bytes.min(limit);
    if bytes > 0 && size == 0 {
        return Err(Failure::HostBudget);
    }
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(size)
        .map_err(|_| Failure::HostBudget)?;
    buffer.resize(size, 0);
    Ok(buffer)
}

fn copy_window<B: Bridge>(
    bridge: &B,
    target: &mut B::Target,
    to: Device,
    offset: usize,
    buffer: &mut [u8],
    stop: &AtomicBool,
) -> Result<(), Failure> {
    if bridge.download(offset, buffer)? != buffer.len() {
        return Err(Failure::Short(bridge.source()));
    }
    check_stop(stop)?;
    if target.upload(offset, buffer)? != buffer.len() {
        return Err(Failure::Short(to));
    }
    Ok(())
}

fn can_copy_direct(bridge: &impl Bridge, from: Device, to: Device) -> bool {
    from != to && from.0 == to.0 && from.0 != Provider::Cpu && bridge.peer_allowed(to)
}

/// Transfer at most `budget` output bytes, staging at most `staging` bytes
/// at once. Cross-provider traffic always goes through host storage.
/// The returned object is ready for its consumer. Cancellation is observed
/// between synchronized copies, including before publishing the last one.
pub fn transfer<B: Bridge>(
    bridge: &B,
    to: Device,
    budget: usize,
    staging: usize,
    stop: &AtomicBool,
    mut trace: impl FnMut(Route),
) -> Result<B::Target, Failure> {
    check_stop(stop)?;
    let from = bridge.source();
    let bytes = bridge.bytes();
    if bytes > budget {
        return Err(Failure::Refused(to));
    }
    let peer = can_copy_direct(bridge, from, to);
    let mut buffer = staging_buffer(if peer { 0 } else { bytes }, staging)?;
    let mut target = bridge.allocate(to)?;
    check_stop(stop)?;
    if peer {
        if bridge.direct(&mut target)? != bytes {
            return Err(Failure::Short(to));
        }
        trace(Route::Peer(from, to, bytes));
    } else {
        let mut offset = 0;
        while offset < bytes {
            let count = buffer.len().min(bytes - offset);
            copy_window(bridge, &mut target, to, offset, &mut buffer[..count], stop)?;
            trace(Route::Staged(from, to, offset..offset + count));
            check_stop(stop)?;
            offset += count;
        }
    }
    check_stop(stop)?;
    Ok(target)
}
