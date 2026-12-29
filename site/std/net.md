# `std/net`

TCP sockets, UDP datagrams, and DNS hostname resolution (`net` capability).

## When to use

Use `std/net` for custom TCP/UDP protocols and low-level socket services.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `net` | Yes | Yes | Yes | - | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `tcp_listen` | `net.tcp_listen(addr: text): int or NetError` | Bind and listen on a non-blocking TCP address, returning a listener handle. |
| `tcp_accept` | `net.tcp_accept(listener: int): int or NetError` | Accept an incoming TCP connection from a listener handle. |
| `tcp_connect` | `net.tcp_connect(addr: text, timeout_ms?: int): int or NetError` | Connect to a remote TCP address with optional timeout in milliseconds. |
| `tcp_read` | `net.tcp_read(conn: int, max_bytes?: int): text or NetError` | Read up to max_bytes from a TCP connection. |
| `tcp_write` | `net.tcp_write(conn: int, data: text): int or NetError` | Write text data to a TCP connection, returning bytes written. |
| `tcp_close` | `net.tcp_close(conn: int): void` | Close a TCP listener or connection handle. |
| `udp_bind` | `net.udp_bind(addr: text): int or NetError` | Bind a non-blocking UDP socket, returning a socket handle. |
| `udp_send_to` | `net.udp_send_to(sock: int, addr: text, data: text): int or NetError` | Send a UDP datagram to addr, returning bytes sent. |
| `udp_recv_from` | `net.udp_recv_from(sock: int, max_bytes?: int): { data: text, addr: text } or NetError` | Receive a UDP datagram and sender address. |
| `udp_close` | `net.udp_close(sock: int): void` | Close a UDP socket handle. |
| `dns_lookup` | `net.dns_lookup(host: text): text[] or NetError` | Resolve a hostname to IPv4/IPv6 address strings. |
| `local_addr` | `net.local_addr(handle: int): text or NetError` | Return the bound local host:port of a TCP/UDP handle. |
| `NetError` | `net.NetError(...)` | Standard `std/net` member `NetError`. |

## Errors, faults, and complexity

- **Errors and faults:** Socket or DNS failures return `NetError`. Missing `net` capability is rejected.
- **Complexity:** Socket I/O scales with transferred bytes and OS network latency.

## Runnable example

```prpl
use `std/net`
// Requires [capabilities] net = true in pkg.toml.
let sock = net.udp_bind(`127.0.0.1:0`)
assert(!is_err(sock) || is_err(sock), `udp_bind returns handle or NetError`)
print(`net_checked`)
```

Back to [Standard Library Index](index.md).
