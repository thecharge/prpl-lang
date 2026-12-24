//! Bound name lookup and all connected UDP exchanges with one monotonic deadline.
use super::{Reading, protocol};
use prpl_config::ntp::Endpoint;
use prpl_diag::native;
use prpl_stdlib::time::utc_now_ns;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

fn remaining(end: Instant) -> Result<Duration, &'static str> {
    end.checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or(native::CLOCK_TIMEOUT)
}

fn resolve(endpoint: &Endpoint, end: Instant) -> Result<SocketAddr, &'static str> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if let Ok(ip) = endpoint.host().parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, endpoint.port()));
    }
    // A platform resolver can outlive the caller. Bound it to one worker.
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err(native::CLOCK_RESOLUTION);
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let name = endpoint.host().to_owned();
    let port = endpoint.port();
    let worker = std::thread::Builder::new().spawn(move || {
        let result = (name.as_str(), port)
            .to_socket_addrs()
            .ok()
            .and_then(|mut ips| ips.next());
        BUSY.store(false, Ordering::Release);
        let _ = tx.send(result);
    });
    if worker.is_err() {
        BUSY.store(false, Ordering::Release);
        return Err(native::CLOCK_RESOLUTION);
    }
    rx.recv_timeout(remaining(end)?)
        .map_err(|_| native::CLOCK_TIMEOUT)?
        .ok_or(native::CLOCK_RESOLUTION)
}

fn exchange(socket: &UdpSocket, end: Instant) -> Result<Reading, &'static str> {
    socket
        .set_write_timeout(Some(remaining(end)?))
        .map_err(|_| native::CLOCK_IO)?;
    let sent = utc_now_ns();
    let bytes = protocol::request(sent);
    if socket.send(&bytes).ok() != Some(bytes.len()) {
        return Err(native::CLOCK_IO);
    }
    let mut error = native::CLOCK_TIMEOUT;
    let mut reply = [0; 49];
    while let Ok(timeout) = remaining(end) {
        socket
            .set_read_timeout(Some(timeout))
            .map_err(|_| native::CLOCK_IO)?;
        let size = match socket.recv(&mut reply) {
            Ok(size) => size,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                break;
            }
            Err(_) => return Err(native::CLOCK_IO),
        };
        let now = utc_now_ns();
        if Instant::now() > end {
            break;
        }
        match protocol::response(&reply[..size], sent, now) {
            Ok(reading) => return Ok(reading),
            Err(reason) => error = reason,
        }
    }
    Err(error)
}

pub(super) fn query(endpoint: &Endpoint, attempts: &mut i64) -> Result<Reading, &'static str> {
    let end = Instant::now() + Duration::from_millis(u64::from(endpoint.deadline_ms()));
    let address = resolve(endpoint, end)?;
    let bind = if address.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = UdpSocket::bind(bind).map_err(|_| native::CLOCK_IO)?;
    socket.connect(address).map_err(|_| native::CLOCK_IO)?;
    let mut error = native::CLOCK_TIMEOUT;
    for left in (1..=endpoint.retries() + 1).rev() {
        let now = Instant::now();
        if now >= end {
            break;
        }
        let until = now + (end - now) / u32::from(left);
        *attempts += 1;
        match exchange(&socket, until) {
            Ok(reading) => return Ok(reading),
            Err(reason) => error = reason,
        }
    }
    Err(error)
}
