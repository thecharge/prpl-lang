//! Non-blocking `std/net` (TCP, UDP, DNS) runtime for `prpl-vm` (fail-closed on `wasm32`).

use crate::eval::Vm;
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use std::collections::BTreeMap;

#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::net::{TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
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
            let Some(NetHandle::TcpListener(listener)) = state.handles.get(&id) else {
                return Some(net_err("invalid tcp listener handle"));
            };
            Some(match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    Value::Int(state.insert(NetHandle::TcpStream(stream)))
                }
                Err(e) => net_err(e.to_string()),
            })
        }
        "tcp_connect" => Some(tcp_connect_host(state, &sarg(args, 0), iarg(args, 1, 5000))),
        "tcp_read" => Some(tcp_read_host(state, iarg(args, 0, 0), iarg(args, 1, 65536))),
        "tcp_write" => Some(tcp_write_host(state, iarg(args, 0, 0), &sarg(args, 1))),
        "tcp_close" => {
            state.handles.remove(&iarg(args, 0, 0));
            Some(Value::Void)
        }
        _ => None,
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
    let Some(NetHandle::TcpStream(stream)) = state.handles.get_mut(&id) else {
        return net_err("invalid tcp stream handle");
    };
    let cap = usize::try_from(max_bytes.clamp(1, 4 * 1024 * 1024)).unwrap_or(65536);
    let mut buf = vec![0u8; cap];
    match stream.read(&mut buf) {
        Ok(n) => Value::Text(String::from_utf8_lossy(&buf[..n]).into_owned()),
        Err(e) => net_err(e.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn tcp_write_host(state: &mut NetState, id: i64, data: &str) -> Value {
    let Some(NetHandle::TcpStream(stream)) = state.handles.get_mut(&id) else {
        return net_err("invalid tcp stream handle");
    };
    match stream.write(data.as_bytes()) {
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
            let Some(NetHandle::UdpSocket(sock)) = state.handles.get(&id) else {
                return Some(net_err("invalid udp socket handle"));
            };
            let target = sarg(args, 1);
            let data = sarg(args, 2);
            Some(match sock.send_to(data.as_bytes(), &target) {
                Ok(n) => Value::Int(i64::try_from(n).unwrap_or(0)),
                Err(e) => net_err(e.to_string()),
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
    let Some(NetHandle::UdpSocket(sock)) = state.handles.get(&id) else {
        return net_err("invalid udp socket handle");
    };
    let cap = usize::try_from(max_bytes.clamp(1, 65536)).unwrap_or(65536);
    let mut buf = vec![0u8; cap];
    match sock.recv_from(&mut buf) {
        Ok((n, peer)) => {
            let mut rec = IndexMap::new();
            rec.insert(
                "data".to_owned(),
                Value::Text(String::from_utf8_lossy(&buf[..n]).into_owned()),
            );
            rec.insert("addr".to_owned(), Value::Text(peer.to_string()));
            Value::Record(rec)
        }
        Err(e) => net_err(e.to_string()),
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
        None => return net_err("invalid network handle"),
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
            eval_udp_dns_ops(&mut self.net_state, func, args)
        }
    }
}
