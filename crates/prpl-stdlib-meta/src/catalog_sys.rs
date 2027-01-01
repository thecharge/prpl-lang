//! Catalog entries and canonical method names for `std/fs`, `std/os`, `std/net`, and `std/http`.

use crate::catalog::{StdMemberSpec, std_m};

/// Canonical native-dispatched method names for `std/fs` (excluding global builtins `read`/`write`).
pub const FS_NATIVE_NAMES: &[&str] = &[
    "read",
    "write",
    "exists",
    "is_dir",
    "is_file",
    "file_size",
    "walk",
    "walk_opts",
    "safe_path",
    "sha256",
    "lock_directory",
    "modified_seconds",
    "is_stdin_pipe",
    "is_stdout_tty",
    "list_entries",
    "list_names",
    "stat_entry",
    "mkdir",
    "mkdir_all",
    "remove",
    "remove_all",
    "rename",
    "copy",
    "append",
    "read_bytes",
    "write_bytes",
    "readlink",
    "symlink",
    "canonicalize",
    "chmod",
    "temp_dir",
    "temp_file",
    "truncate",
    "hard_link",
    "flush",
    "seek",
];

/// Canonical native-dispatched method names for `std/os` (excluding global builtins `env`/`args`).
pub const OS_NATIVE_NAMES: &[&str] = &[
    "env",
    "args",
    "run",
    "run_opts",
    "env_all",
    "set_env",
    "unset_env",
    "cwd",
    "chdir",
    "pid",
    "ppid",
    "uid",
    "gid",
    "hostname",
    "platform",
    "arch",
    "cpu_count",
    "exit",
    "stdout_write",
    "stderr_write",
    "stdin_read_all",
    "stdin_read_bytes",
];

/// Canonical native-dispatched method names for `std/net`.
pub const NET_NATIVE_NAMES: &[&str] = &[
    "tcp_listen",
    "tcp_accept",
    "tcp_connect",
    "tcp_read",
    "tcp_write",
    "tcp_close",
    "tcp_set_nodelay",
    "unix_listen",
    "unix_accept",
    "unix_connect",
    "tls_connect",
    "udp_bind",
    "udp_send_to",
    "udp_recv_from",
    "udp_close",
    "dns_lookup",
    "local_addr",
];

/// Canonical native-dispatched method names for `std/http`.
pub const HTTP_NATIVE_NAMES: &[&str] = &[
    "get",
    "post",
    "put",
    "patch",
    "head",
    "options",
    "delete",
    "request",
    "fetch",
    "fetch_stream",
    "serve",
    "serve_tls",
    "serve_fixed",
    "Router",
    "route",
    "json",
    "text",
    "file",
    "sse",
    "stream",
    "params",
    "with_params",
    "parse_multipart",
    "url_parse",
    "url_format",
    "url_resolve",
    "query_parse",
    "query_stringify",
    "url_decode",
    "parse_cookies",
    "set_cookie",
    "cors_headers",
    "ws_accept_key",
    "ws_frame_encode",
    "ws_frame_decode",
    "ws_upgrade",
    "ws_send",
    "ws_recv",
    "ws_close",
];

/// Canonical catalog entries for `std/fs`.
pub const FS_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "read",
        "fs.read(path: text): Data or IoError",
        "Read a file as opaque Data.",
    ),
    std_m(
        "write",
        "fs.write(path: text, content: text): void or IoError",
        "Write text to a file.",
    ),
    std_m(
        "exists",
        "fs.exists(path: text): bool",
        "Return true when path exists.",
    ),
    std_m(
        "is_dir",
        "fs.is_dir(path: text): bool",
        "Return true when path is a directory.",
    ),
    std_m(
        "is_file",
        "fs.is_file(path: text): bool",
        "Return true when path is a regular file.",
    ),
    std_m(
        "file_size",
        "fs.file_size(path: text): int",
        "Return file size in bytes or -1 if unreadable.",
    ),
    std_m(
        "walk",
        "fs.walk(root: text, glob?: text, include_hidden?: bool, no_ignore?: bool): text[]",
        "Recursively list non-binary files honoring .gitignore and globs.",
    ),
    std_m(
        "walk_opts",
        "fs.walk_opts(root: text, opts: record): text[]",
        "Recursively walk files with globs, file types, nested .gitignore/.ignore, follow-symlinks, max_depth, and text mode.",
    ),
    std_m(
        "is_stdin_pipe",
        "fs.is_stdin_pipe(): bool",
        "Return true when standard input is a pipe or redirected file.",
    ),
    std_m(
        "is_stdout_tty",
        "fs.is_stdout_tty(): bool",
        "Return true when standard output is an interactive terminal.",
    ),
    std_m(
        "lock_directory",
        "fs.lock_directory(path: text): bool",
        "Hold one exclusive directory lock until exit. Return false on contention, symlinks or unsupported hosts.",
    ),
    std_m(
        "modified_seconds",
        "fs.modified_seconds(path: text): int",
        "Return a regular file's modification time in Unix seconds. Return -1 for missing, virtual or unsupported files.",
    ),
    std_m(
        "sha256",
        "fs.sha256(path: text): text or IoError",
        "Read a regular file in blocks. Return its SHA-256 checksum as lowercase hexadecimal text.",
    ),
    std_m(
        "safe_path",
        "fs.safe_path(base: text, rel: text): text or IoError",
        "Join a relative path to a trusted base. Reject absolute paths and parent components.",
    ),
    std_m(
        "list_entries",
        "fs.list_entries(dir: text, follow?: bool): record[]",
        "List directory entries with native metadata.",
    ),
    std_m(
        "list_names",
        "fs.list_names(dir: text, include_hidden?: bool): text[]",
        "Fast directory entry name listing using opendir/readdir with zero stat or passwd syscalls.",
    ),
    std_m(
        "stat_entry",
        "fs.stat_entry(path: text, follow?: bool): record?",
        "Return native metadata record for a single path, or null when missing.",
    ),
    std_m(
        "mkdir",
        "fs.mkdir(path: text): void or IoError",
        "Create a single directory.",
    ),
    std_m(
        "mkdir_all",
        "fs.mkdir_all(path: text): void or IoError",
        "Recursively create a directory and all missing parents.",
    ),
    std_m(
        "remove",
        "fs.remove(path: text): void or IoError",
        "Remove a file or empty directory.",
    ),
    std_m(
        "remove_all",
        "fs.remove_all(path: text): void or IoError",
        "Recursively remove a file or directory tree.",
    ),
    std_m(
        "rename",
        "fs.rename(from: text, to: text): void or IoError",
        "Rename or move a file or directory.",
    ),
    std_m(
        "copy",
        "fs.copy(from: text, to: text): int or IoError",
        "Copy a file and return the number of bytes copied.",
    ),
    std_m(
        "append",
        "fs.append(path: text, content: text): void or IoError",
        "Append UTF-8 text to a file, creating it if absent.",
    ),
    std_m(
        "read_bytes",
        "fs.read_bytes(path: text): int[] or IoError",
        "Read raw bytes (0..255) from a file.",
    ),
    std_m(
        "write_bytes",
        "fs.write_bytes(path: text, data: int[]): void or IoError",
        "Write raw bytes (0..255) to a file.",
    ),
    std_m(
        "readlink",
        "fs.readlink(path: text): text or IoError",
        "Read the target of a symbolic link.",
    ),
    std_m(
        "symlink",
        "fs.symlink(target: text, link: text): void or IoError",
        "Create a symbolic link at link pointing to target.",
    ),
    std_m(
        "canonicalize",
        "fs.canonicalize(path: text): text or IoError",
        "Resolve all symlinks and relative segments to an absolute canonical path.",
    ),
    std_m(
        "chmod",
        "fs.chmod(path: text, mode: int): void or IoError",
        "Set POSIX file permissions mode bits.",
    ),
    std_m(
        "temp_dir",
        "fs.temp_dir(): text",
        "Return the system temporary directory path.",
    ),
    std_m(
        "temp_file",
        "fs.temp_file(prefix?: text): text or IoError",
        "Create a unique temporary file and return its path.",
    ),
    std_m(
        "truncate",
        "fs.truncate(path: text, len: int): void or IoError",
        "Truncate or extend a file to the specified byte length.",
    ),
    std_m(
        "hard_link",
        "fs.hard_link(src: text, dst: text): void or IoError",
        "Create a hard link at dst referring to existing file src.",
    ),
    std_m(
        "flush",
        "fs.flush(path: text): void or IoError",
        "Flush OS file buffers for path to stable storage.",
    ),
    std_m(
        "seek",
        "fs.seek(path: text, offset: int, len: int): int[] or IoError",
        "Seek to byte offset in path and read up to len bytes (0..255).",
    ),
];

/// Canonical catalog entries for `std/os`.
pub const OS_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "env",
        "os.env(key: text): text?",
        "Read an environment variable.",
    ),
    std_m("args", "os.args(): text[]", "Read CLI arguments."),
    std_m(
        "run",
        "os.run(cmd: text, args?: text[]): { exit: int, stdout: text }",
        "Execute a command directly without a shell.",
    ),
    std_m(
        "run_opts",
        "os.run_opts(cmd: text, args: text[], opts: record): { exit: int, stdout: text, stderr: text }",
        "Execute a command with cwd, env, stdin, and timeout_ms options.",
    ),
    std_m(
        "env_all",
        "os.env_all(): record",
        "Return all environment variables as a record.",
    ),
    std_m(
        "set_env",
        "os.set_env(key: text, val: text): void",
        "Set an environment variable for the current process.",
    ),
    std_m(
        "unset_env",
        "os.unset_env(key: text): void",
        "Remove an environment variable from the current process.",
    ),
    std_m(
        "cwd",
        "os.cwd(): text or IoError",
        "Return the current working directory.",
    ),
    std_m(
        "chdir",
        "os.chdir(dir: text): void or IoError",
        "Change the current working directory.",
    ),
    std_m("pid", "os.pid(): int", "Return the current process ID."),
    std_m("ppid", "os.ppid(): int", "Return the parent process ID."),
    std_m("uid", "os.uid(): int", "Return the current real user ID."),
    std_m("gid", "os.gid(): int", "Return the current real group ID."),
    std_m(
        "hostname",
        "os.hostname(): text",
        "Return the machine hostname.",
    ),
    std_m(
        "platform",
        "os.platform(): text",
        "Return the host operating system name.",
    ),
    std_m(
        "arch",
        "os.arch(): text",
        "Return the host CPU architecture.",
    ),
    std_m(
        "cpu_count",
        "os.cpu_count(): int",
        "Return the number of logical CPU cores.",
    ),
    std_m(
        "exit",
        "os.exit(code: int): void",
        "Terminate the process with the given exit code.",
    ),
    std_m(
        "stdout_write",
        "os.stdout_write(s: text): void",
        "Write raw text to standard output without trailing newline.",
    ),
    std_m(
        "stderr_write",
        "os.stderr_write(s: text): void",
        "Write raw text to standard error without trailing newline.",
    ),
    std_m(
        "stdin_read_all",
        "os.stdin_read_all(): text",
        "Read all available text from standard input until EOF.",
    ),
    std_m(
        "stdin_read_bytes",
        "os.stdin_read_bytes(max_bytes: int): int[]",
        "Read up to max_bytes raw bytes (0..255) from standard input.",
    ),
];

/// Canonical catalog entries for `std/net`.
pub const NET_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "tcp_listen",
        "net.tcp_listen(addr: text): int or NetError",
        "Bind and listen on a non-blocking TCP address, returning a listener handle.",
    ),
    std_m(
        "tcp_accept",
        "net.tcp_accept(listener: int): int or NetError",
        "Accept an incoming TCP connection from a listener handle.",
    ),
    std_m(
        "tcp_connect",
        "net.tcp_connect(addr: text, timeout_ms?: int): int or NetError",
        "Connect to a remote TCP address with optional timeout in milliseconds.",
    ),
    std_m(
        "tcp_read",
        "net.tcp_read(conn: int, max_bytes?: int): text or NetError",
        "Read up to max_bytes from a TCP connection.",
    ),
    std_m(
        "tcp_write",
        "net.tcp_write(conn: int, data: text): int or NetError",
        "Write text data to a TCP connection, returning bytes written.",
    ),
    std_m(
        "tcp_close",
        "net.tcp_close(conn: int): void",
        "Close a TCP listener or connection handle.",
    ),
    std_m(
        "tcp_set_nodelay",
        "net.tcp_set_nodelay(conn: int, enabled: bool): void or NetError",
        "Enable or disable TCP_NODELAY (Nagle's algorithm) on a TCP connection handle.",
    ),
    std_m(
        "unix_listen",
        "net.unix_listen(path: text): int or NetError",
        "Bind and listen on a Unix domain stream socket path, returning a listener handle.",
    ),
    std_m(
        "unix_accept",
        "net.unix_accept(listener: int): int or NetError",
        "Accept an incoming connection on a Unix domain socket listener handle.",
    ),
    std_m(
        "unix_connect",
        "net.unix_connect(path: text): int or NetError",
        "Connect to a Unix domain stream socket path, returning a stream handle.",
    ),
    std_m(
        "tls_connect",
        "net.tls_connect(addr: text, host?: text, ca_path?: text): int or NetError",
        "Open a TLS 1.2/1.3 client stream over TCP with certificate verification.",
    ),
    std_m(
        "udp_bind",
        "net.udp_bind(addr: text): int or NetError",
        "Bind a non-blocking UDP socket, returning a socket handle.",
    ),
    std_m(
        "udp_send_to",
        "net.udp_send_to(sock: int, addr: text, data: text): int or NetError",
        "Send a UDP datagram to addr, returning bytes sent.",
    ),
    std_m(
        "udp_recv_from",
        "net.udp_recv_from(sock: int, max_bytes?: int): { data: text, addr: text } or NetError",
        "Receive a UDP datagram and sender address.",
    ),
    std_m(
        "udp_close",
        "net.udp_close(sock: int): void",
        "Close a UDP socket handle.",
    ),
    std_m(
        "dns_lookup",
        "net.dns_lookup(host: text): text[] or NetError",
        "Resolve a hostname to IPv4/IPv6 address strings.",
    ),
    std_m(
        "local_addr",
        "net.local_addr(handle: int): text or NetError",
        "Return the bound local host:port of a TCP/UDP handle.",
    ),
    std_m("NetError", "NetError", "Network I/O error type."),
];

/// Canonical catalog entries for `std/http`.
pub const HTTP_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "Router",
        "http.Router(routes: text[]): Router",
        "Compile literal method and path rules. Use :name, :int, *, or ** segments.",
    ),
    std_m(
        "route",
        "http.route(router: Router, method: text, path: text): int",
        "Return the matching rule index or -1.",
    ),
    std_m(
        "app",
        "http.app(): fn(req: record): record",
        "Build the compiled HTTP handler from @get/@post/@sse/@stream/@middleware decorators.",
    ),
    std_m(
        "openapi",
        "http.openapi(title?: text, version?: text): text",
        "Generate a compile-time OpenAPI 3.1.0 JSON specification from decorated routes.",
    ),
    std_m(
        "json",
        "http.json(status: int, payload: any): record",
        "Build an application/json HTTP response record.",
    ),
    std_m(
        "text",
        "http.text(status: int, body: text): record",
        "Build a text/plain HTTP response record.",
    ),
    std_m(
        "file",
        "http.file(path: text, content_type?: text): record or HttpError",
        "Build an HTTP file response record with inferred or explicit Content-Type.",
    ),
    std_m(
        "parse_multipart",
        "http.parse_multipart(body: text, boundary: text): record[] or HttpError",
        "Parse an RFC 7578 multipart/form-data body into a list of part records.",
    ),
    std_m(
        "sse",
        "http.sse(events: any): record",
        "Build a Server-Sent Events (text/event-stream) HTTP response record.",
    ),
    std_m(
        "stream",
        "http.stream(chunks: any, content_type?: text): record",
        "Build a chunked streaming HTTP response record.",
    ),
    std_m(
        "params",
        "http.params(pattern: text, path: text): record",
        "Extract named :param and ** wildcard segments from a matched path.",
    ),
    std_m(
        "with_params",
        "http.with_params(req: record, pattern: text): record",
        "Attach extracted :param values to a request record.",
    ),
    std_m(
        "get",
        "http.get(url: text): Response or HttpError",
        "Send an HTTP GET request.",
    ),
    std_m(
        "post",
        "http.post(url: text, body: text): Response or HttpError",
        "Send an HTTP POST request.",
    ),
    std_m(
        "put",
        "http.put(url: text, body: text): Response or HttpError",
        "Send an HTTP PUT request.",
    ),
    std_m(
        "patch",
        "http.patch(url: text, body?: text): Response or HttpError",
        "Send an HTTP PATCH request.",
    ),
    std_m(
        "head",
        "http.head(url: text): Response or HttpError",
        "Send an HTTP HEAD request.",
    ),
    std_m(
        "options",
        "http.options(url: text): Response or HttpError",
        "Send an HTTP OPTIONS request.",
    ),
    std_m(
        "delete",
        "http.delete(url: text): Response or HttpError",
        "Send an HTTP DELETE request.",
    ),
    std_m(
        "request",
        "http.request(opts: record): Response or HttpError",
        "Send a custom HTTP request.",
    ),
    std_m(
        "fetch",
        "http.fetch(url: text, init?: record): Response or HttpError",
        "WHATWG Fetch HTTP/HTTPS client.",
    ),
    std_m(
        "fetch_stream",
        "http.fetch_stream(url: text, init?: record): text[] or HttpError",
        "Fetch an HTTP/HTTPS resource and return streamed lines.",
    ),
    std_m(
        "serve",
        "http.serve(addr: text, handler: fn(req: record): record, max_requests?: int, options?: record): int or HttpError",
        "Serve HTTP/1.1 requests.",
    ),
    std_m(
        "serve_tls",
        "http.serve_tls(addr: text, tls: record, handler: fn(req: record): record, max_requests?: int): int or HttpError",
        "Serve HTTPS/1.1 requests over TLS 1.2/1.3.",
    ),
    std_m(
        "serve_fixed",
        "http.serve_fixed(port: int, path: text, body: text): int or HttpError",
        "Serve one fixed GET route on Linux loopback.",
    ),
    std_m(
        "url_decode",
        "http.url_decode(raw: text): text",
        "Percent-decode a URL/query component (+ decoded as space).",
    ),
    std_m(
        "url_parse",
        "http.url_parse(raw: text): record or HttpError",
        "Parse an RFC 3986 URL into { scheme, username, password, host, port, path, query, fragment }.",
    ),
    std_m(
        "url_format",
        "http.url_format(parts: record): text",
        "Format a URL parts record back into a URL string.",
    ),
    std_m(
        "url_resolve",
        "http.url_resolve(base: text, rel: text): text or HttpError",
        "Resolve a relative URL reference against a base URL.",
    ),
    std_m(
        "query_parse",
        "http.query_parse(qs: text): record",
        "Parse a URL query string into a key-value record.",
    ),
    std_m(
        "query_stringify",
        "http.query_stringify(params: record): text",
        "Percent-encode a record into a URL query string.",
    ),
    std_m(
        "parse_cookies",
        "http.parse_cookies(header: text): record",
        "Parse an HTTP Cookie header into a key-value record.",
    ),
    std_m(
        "set_cookie",
        "http.set_cookie(name: text, value: text, opts?: record): text",
        "Format an RFC 6265 Set-Cookie header value.",
    ),
    std_m(
        "cors_headers",
        "http.cors_headers(opts?: record): record",
        "Generate standard CORS response headers.",
    ),
    std_m(
        "ws_accept_key",
        "http.ws_accept_key(key: text): text",
        "Compute the RFC 6455 Sec-WebSocket-Accept header value.",
    ),
    std_m(
        "ws_frame_encode",
        "http.ws_frame_encode(opcode: int, payload: text, masked?: bool): int[]",
        "Encode a single RFC 6455 WebSocket frame into bytes.",
    ),
    std_m(
        "ws_frame_decode",
        "http.ws_frame_decode(frame: int[]): record or HttpError",
        "Decode an RFC 6455 WebSocket frame into { fin, opcode, masked, payload, consumed }.",
    ),
    std_m(
        "ws_upgrade",
        "http.ws_upgrade(conn: int, key: text): int or HttpError",
        "Write an RFC 6455 101 Switching Protocols upgrade response on a live TCP handle.",
    ),
    std_m(
        "ws_send",
        "http.ws_send(conn: int, data: text, opcode?: int): int or HttpError",
        "Encode and send an RFC 6455 WebSocket frame over a live TCP handle.",
    ),
    std_m(
        "ws_recv",
        "http.ws_recv(conn: int): record or HttpError",
        "Read and decode the next RFC 6455 WebSocket frame from a live TCP handle.",
    ),
    std_m(
        "ws_close",
        "http.ws_close(conn: int, code?: int, reason?: text): void",
        "Send an RFC 6455 Close frame and close the WebSocket TCP handle.",
    ),
    std_m("HttpError", "HttpError", "HTTP request error type."),
    std_m("Response", "Response", "HTTP response record type."),
];
