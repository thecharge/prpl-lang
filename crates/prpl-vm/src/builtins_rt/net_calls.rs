//! Non-blocking `std/net` (TCP, Unix domain sockets, TLS client, UDP, DNS) runtime for `prpl-vm`.

use crate::eval::Vm;
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use std::collections::BTreeMap;

#[cfg(not(target_arch = "wasm32"))]
use native_tls::{Certificate, Protocol, TlsConnector, TlsStream};
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::net::{TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

fn net_err(msg: impl Into<String>) -> Value {
    Value::Err {
        kind: "NetError".to_owned(),
        message: msg.into(),
        fields: BTreeMap::new(),
    }
}

fn sarg(args: &[Value], idx: usize) -> String {
    args.get(idx).map_or_else(String::new, show_value)
}

fn iarg(args: &[Value], idx: usize, default: i64) -> i64 {
    match args.get(idx) {
        Some(Value::Int(v)) => *v,
        _ => default,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) enum NetHandle {
    TcpListener(TcpListener),
    TcpStream(TcpStream),
    UdpSocket(UdpSocket),
    #[cfg(unix)]
    UnixListener(UnixListener),
    #[cfg(unix)]
    UnixStream(UnixStream),
    TlsStream(Box<TlsStream<TcpStream>>),
}

/// Per-VM socket handle table.
#[derive(Default)]
pub(crate) struct NetState {
    next_id: i64,
    #[cfg(not(target_arch = "wasm32"))]
    handles: BTreeMap<i64, NetHandle>,
}

impl NetState {
    #[cfg(not(target_arch = "wasm32"))]
    fn insert(&mut self, handle: NetHandle) -> i64 {
        self.next_id += 1;
        let id = self.next_id;
        self.handles.insert(id, handle);
        id
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn read_bytes(&mut self, id: i64, cap: usize) -> Result<Vec<u8>, String> {
        let mut buf = vec![0u8; cap];
        let n = match self.handles.get_mut(&id) {
            Some(NetHandle::TcpStream(s)) => s.read(&mut buf),
            #[cfg(unix)]
            Some(NetHandle::UnixStream(s)) => s.read(&mut buf),
            Some(NetHandle::TlsStream(s)) => s.read(&mut buf),
            _ => return Err(prpl_diag::error_text!(invalid_stream_handle).to_owned()),
        }
        .map_err(|e| e.to_string())?;
        buf.truncate(n);
        Ok(buf)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn read_exact_bytes(&mut self, id: i64, len: usize) -> Result<Vec<u8>, String> {
        let mut buf = vec![0u8; len];
        let res = match self.handles.get_mut(&id) {
            Some(NetHandle::TcpStream(s)) => s.read_exact(&mut buf),
            #[cfg(unix)]
            Some(NetHandle::UnixStream(s)) => s.read_exact(&mut buf),
            Some(NetHandle::TlsStream(s)) => s.read_exact(&mut buf),
            _ => return Err(prpl_diag::error_text!(invalid_stream_handle).to_owned()),
        };
        res.map_err(|e| e.to_string())?;
        Ok(buf)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn write_all_bytes(&mut self, id: i64, data: &[u8]) -> Result<usize, String> {
        let res = match self.handles.get_mut(&id) {
            Some(NetHandle::TcpStream(s)) => s.write_all(data),
            #[cfg(unix)]
            Some(NetHandle::UnixStream(s)) => s.write_all(data),
            Some(NetHandle::TlsStream(s)) => s.write_all(data),
            _ => return Err(prpl_diag::error_text!(invalid_stream_handle).to_owned()),
        };
        res.map_err(|e| e.to_string())?;
        Ok(data.len())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn udp_send_bytes(&self, id: i64, addr: &str, data: &[u8]) -> Result<usize, String> {
        let Some(NetHandle::UdpSocket(sock)) = self.handles.get(&id) else {
            return Err(prpl_diag::error_text!(invalid_udp_handle).to_owned());
        };
        sock.send_to(data, addr).map_err(|e| e.to_string())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn udp_recv_bytes(&self, id: i64, cap: usize) -> Result<(Vec<u8>, String), String> {
        let Some(NetHandle::UdpSocket(sock)) = self.handles.get(&id) else {
            return Err(prpl_diag::error_text!(invalid_udp_handle).to_owned());
        };
        let mut buf = vec![0u8; cap];
        let (n, peer) = sock.recv_from(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(n);
        Ok((buf, peer.to_string()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn close_handle(&mut self, id: i64) {
        self.handles.remove(&id);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn eval_tcp_ops(state: &mut NetState, func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "tcp_listen" => Some(match TcpListener::bind(sarg(args, 0)) {
            Ok(l) => Value::Int(state.insert(NetHandle::TcpListener(l))),
            Err(e) => net_err(e.to_string()),
        }),
        "tcp_accept" => {
            let id = iarg(args, 0, 0);
            let timeout_ms = iarg(args, 1, 0);
            Some(tcp_accept_host(state, id, timeout_ms))
        }
        "tcp_connect" => Some(tcp_connect_host(state, &sarg(args, 0), iarg(args, 1, 5000))),
        "tcp_read" => Some(tcp_read_host(state, iarg(args, 0, 0), iarg(args, 1, 65536))),
        "tcp_write" => Some(tcp_write_host(state, iarg(args, 0, 0), &sarg(args, 1))),
        "tcp_set_nodelay" => Some(tcp_set_nodelay_host(
            state,
            iarg(args, 0, 0),
            matches!(args.get(1), Some(Value::Bool(true))),
        )),
        "tcp_close" => {
            state.handles.remove(&iarg(args, 0, 0));
            Some(Value::Void)
        }
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn tcp_accept_host(state: &mut NetState, id: i64, timeout_ms: i64) -> Value {
    let Some(NetHandle::TcpListener(listener)) = state.handles.get(&id) else {
        return net_err("invalid tcp listener handle");
    };
    let accepted = if timeout_ms > 0 {
        accept_with_timeout(listener, Duration::from_millis(timeout_ms.cast_unsigned()))
    } else {
        listener.accept().map(|(s, _)| s)
    };
    match accepted {
        Ok(stream) => {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            Value::Int(state.insert(NetHandle::TcpStream(stream)))
        }
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn accept_with_timeout(
    listener: &TcpListener,
    timeout: Duration,
) -> std::io::Result<std::net::TcpStream> {
    let deadline = std::time::Instant::now() + timeout;
    let _ = listener.set_nonblocking(true);
    let result = loop {
        match listener.accept() {
            Ok((stream, _)) => break Ok(stream),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    break Err(std::io::Error::from(std::io::ErrorKind::TimedOut));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => break Err(e),
        }
    };
    let _ = listener.set_nonblocking(false);
    result
}

#[cfg(not(target_arch = "wasm32"))]
fn eval_unix_tls_ops(state: &mut NetState, func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "unix_listen" => Some(unix_listen_host(state, &sarg(args, 0))),
        "unix_accept" => Some(unix_accept_host(state, iarg(args, 0, 0))),
        "unix_connect" => Some(unix_connect_host(state, &sarg(args, 0))),
        "tls_connect" => Some(tls_connect_host(state, args)),
        _ => None,
    }
}

#[cfg(unix)]
fn unix_listen_host(state: &mut NetState, path: &str) -> Value {
    match UnixListener::bind(path) {
        Ok(l) => Value::Int(state.insert(NetHandle::UnixListener(l))),
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(unix))]
#[cfg(not(target_arch = "wasm32"))]
fn unix_listen_host(_state: &mut NetState, _path: &str) -> Value {
    net_err("unix domain sockets require a unix host")
}

#[cfg(unix)]
fn unix_accept_host(state: &mut NetState, id: i64) -> Value {
    let Some(NetHandle::UnixListener(listener)) = state.handles.get(&id) else {
        return net_err("invalid unix listener handle");
    };
    match listener.accept() {
        Ok((stream, _)) => {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            Value::Int(state.insert(NetHandle::UnixStream(stream)))
        }
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(unix))]
#[cfg(not(target_arch = "wasm32"))]
fn unix_accept_host(_state: &mut NetState, _id: i64) -> Value {
    net_err("unix domain sockets require a unix host")
}

#[cfg(unix)]
fn unix_connect_host(state: &mut NetState, path: &str) -> Value {
    match UnixStream::connect(path) {
        Ok(stream) => {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            Value::Int(state.insert(NetHandle::UnixStream(stream)))
        }
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(unix))]
#[cfg(not(target_arch = "wasm32"))]
fn unix_connect_host(_state: &mut NetState, _path: &str) -> Value {
    net_err("unix domain sockets require a unix host")
}

#[cfg(not(target_arch = "wasm32"))]
fn connect_addr_timeout(addr: &str, dur: Duration) -> Option<TcpStream> {
    let addrs = addr.to_socket_addrs().ok()?;
    for sock_addr in addrs {
        if let Ok(s) = TcpStream::connect_timeout(&sock_addr, dur) {
            return Some(s);
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn tls_connect_host(state: &mut NetState, args: &[Value]) -> Value {
    let addr = sarg(args, 0);
    let host_arg = sarg(args, 1);
    let host = if host_arg.is_empty() {
        addr.rsplit_once(':').map_or(addr.as_str(), |(h, _)| h)
    } else {
        host_arg.as_str()
    };
    let ca_path = sarg(args, 2);
    let timeout_ms = iarg(args, 3, 5000);
    let dur = Duration::from_millis(u64::try_from(timeout_ms.max(1)).unwrap_or(5000));
    let Some(stream) = connect_addr_timeout(&addr, dur) else {
        return net_err("tls tcp connect failed");
    };
    let _ = stream.set_read_timeout(Some(dur));
    let _ = stream.set_write_timeout(Some(dur));
    let mut builder = TlsConnector::builder();
    builder.min_protocol_version(Some(Protocol::Tlsv12));
    if !ca_path.is_empty() {
        let Ok(pem) = std::fs::read(&ca_path) else {
            return net_err("failed to read CA file");
        };
        let Ok(certs) = Certificate::stack_from_pem(&pem) else {
            return net_err("invalid CA PEM");
        };
        builder.disable_built_in_roots(true);
        for cert in certs {
            builder.add_root_certificate(cert);
        }
    }
    let Ok(connector) = builder.build() else {
        return net_err("tls connector initialization failed");
    };
    match connector.connect(host, stream) {
        Ok(tls) => Value::Int(state.insert(NetHandle::TlsStream(Box::new(tls)))),
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn tcp_set_nodelay_host(state: &NetState, id: i64, enabled: bool) -> Value {
    let Some(NetHandle::TcpStream(stream)) = state.handles.get(&id) else {
        return net_err("invalid tcp stream handle");
    };
    match stream.set_nodelay(enabled) {
        Ok(()) => Value::Void,
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn tcp_connect_host(state: &mut NetState, addr: &str, timeout_ms: i64) -> Value {
    let ms = u64::try_from(timeout_ms.max(1)).unwrap_or(5000);
    let dur = Duration::from_millis(ms);
    let Ok(mut addrs) = addr.to_socket_addrs() else {
        return net_err("invalid tcp address");
    };
    let Some(sock_addr) = addrs.next() else {
        return net_err("could not resolve tcp address");
    };
    match TcpStream::connect_timeout(&sock_addr, dur) {
        Ok(stream) => {
            let _ = stream.set_read_timeout(Some(dur));
            let _ = stream.set_write_timeout(Some(dur));
            Value::Int(state.insert(NetHandle::TcpStream(stream)))
        }
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn tcp_read_host(state: &mut NetState, id: i64, max_bytes: i64) -> Value {
    let cap = usize::try_from(max_bytes.clamp(1, 4 * 1024 * 1024)).unwrap_or(65536);
    match state.read_bytes(id, cap) {
        Ok(buf) => Value::Text(String::from_utf8_lossy(&buf).into_owned()),
        Err(e) => net_err(e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn tcp_write_host(state: &mut NetState, id: i64, data: &str) -> Value {
    let res = match state.handles.get_mut(&id) {
        Some(NetHandle::TcpStream(s)) => s.write(data.as_bytes()),
        #[cfg(unix)]
        Some(NetHandle::UnixStream(s)) => s.write(data.as_bytes()),
        Some(NetHandle::TlsStream(s)) => s.write(data.as_bytes()),
        _ => return net_err("invalid stream handle"),
    };
    match res {
        Ok(n) => Value::Int(i64::try_from(n).unwrap_or(0)),
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn eval_udp_dns_ops(state: &mut NetState, func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "udp_bind" => Some(match UdpSocket::bind(sarg(args, 0)) {
            Ok(sock) => {
                let _ = sock.set_read_timeout(Some(Duration::from_secs(5)));
                Value::Int(state.insert(NetHandle::UdpSocket(sock)))
            }
            Err(e) => net_err(e.to_string()),
        }),
        "udp_send_to" => {
            let id = iarg(args, 0, 0);
            let target = sarg(args, 1);
            let data = sarg(args, 2);
            Some(match state.udp_send_bytes(id, &target, data.as_bytes()) {
                Ok(n) => Value::Int(i64::try_from(n).unwrap_or(0)),
                Err(e) => net_err(e),
            })
        }
        "udp_recv_from" => Some(udp_recv_host(state, iarg(args, 0, 0), iarg(args, 1, 65536))),
        "udp_close" => {
            state.handles.remove(&iarg(args, 0, 0));
            Some(Value::Void)
        }
        "dns_lookup" => Some(dns_lookup_host(&sarg(args, 0))),
        "local_addr" => Some(local_addr_host(state, iarg(args, 0, 0))),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn udp_recv_host(state: &NetState, id: i64, max_bytes: i64) -> Value {
    let cap = usize::try_from(max_bytes.clamp(1, 65536)).unwrap_or(65536);
    match state.udp_recv_bytes(id, cap) {
        Ok((buf, peer)) => {
            let mut rec = IndexMap::new();
            rec.insert(
                "data".to_owned(),
                Value::Text(String::from_utf8_lossy(&buf).into_owned()),
            );
            rec.insert("addr".to_owned(), Value::Text(peer));
            Value::Record(rec)
        }
        Err(e) => net_err(e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn dns_lookup_host(host: &str) -> Value {
    let query = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:0")
    } else if host.contains(':') {
        host.to_owned()
    } else {
        format!("{host}:0")
    };
    match query.to_socket_addrs() {
        Ok(addrs) => {
            let mut ips: Vec<String> = Vec::new();
            for a in addrs {
                let s = a.ip().to_string();
                if !ips.contains(&s) {
                    ips.push(s);
                }
            }
            Value::List(ips.into_iter().map(Value::Text).collect())
        }
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn local_addr_host(state: &NetState, id: i64) -> Value {
    let res = match state.handles.get(&id) {
        Some(NetHandle::TcpListener(l)) => l.local_addr(),
        Some(NetHandle::TcpStream(s)) => s.local_addr(),
        Some(NetHandle::UdpSocket(u)) => u.local_addr(),
        Some(NetHandle::TlsStream(s)) => s.get_ref().local_addr(),
        _ => return net_err("invalid network handle"),
    };
    match res {
        Ok(a) => Value::Text(a.to_string()),
        Err(e) => net_err(e.to_string()),
    }
}

impl Vm<'_> {
    /// Dispatch `std/net` calls (fail-closed on `wasm32`).
    pub(super) fn eval_std_net_call(&mut self, func: &str, args: &[Value]) -> Option<Value> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (func, args);
            return Some(net_err("std/net is unavailable on wasm32"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(v) = eval_tcp_ops(&mut self.net_state, func, args) {
                return Some(v);
            }
            if let Some(v) = eval_unix_tls_ops(&mut self.net_state, func, args) {
                return Some(v);
            }
            eval_udp_dns_ops(&mut self.net_state, func, args)
        }
    }
}
