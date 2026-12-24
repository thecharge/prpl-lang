//! HTTP framing errors are shared by both engines. Never echo untrusted input.
/// Malformed or ambiguous request framing.
pub const BAD_REQUEST: &str = "HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{\"status\":{\"error\":\"invalid HTTP request\"},\"time\":0}";
/// Authentication failures never disclose which credential was expected.
pub const UNAUTHORIZED: &str = "HTTP/1.1 401 Unauthorized\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{\"status\":{\"error\":\"authentication required\"},\"time\":0}";
/// A handler fault never includes private values, paths or source locations.
pub const HANDLER_ERROR: &str = "HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{\"status\":{\"error\":\"internal server error\"},\"time\":0}";
/// Request size or decoding budget exceeded.
pub const TOO_LARGE: &str = "HTTP/1.1 413 Payload Too Large\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{\"status\":{\"error\":\"request exceeds server limits\"},\"time\":0}";

/// Decoder admission allowance per value, including typed validation copies.
pub const VALUE_BYTES: u64 = 640;
/// Additional allocation for a container's initial backing storage.
pub const CONTAINER_BYTES: u64 = 512;

/// Longest accepted HTTP method in bytes.
pub const MAX_METHOD: usize = 31;
/// Longest accepted HTTP request target in bytes.
pub const MAX_TARGET: usize = 2047;

/// Ceiling for affinity-aware native listener pools.
pub const WORKERS: usize = 32;
/// Bound outstanding maintenance independently of connection concurrency.
pub const MAINTENANCE_CAPACITY: usize = 8;
/// Maximum open connections monitored by one worker.
pub const CONNECTIONS: usize = 128;
/// Maximum reusable tree pages per native HTTP worker.
pub const SCRATCH_PAGES: usize = 16;
/// A read-only handler attempted to change shared state.
pub const READ_CONFLICT: &str =
    "HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
/// Idle socket timeout in seconds.
pub const IDLE_SECONDS: usize = 5;

/// A failed file lookup never discloses a path.
pub const FILE_ERROR: &str = "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{\"status\":{\"error\":\"file unavailable\"},\"time\":0}";
/// Binary downloads close after transmitting the declared byte count.
pub const FILE_HEADER: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nConnection: close\r\nContent-Length: ";

/// A report request failed before a valid upstream header arrived.
pub const RELAY_ERROR: &str =
    "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
/// Relay only binary data with an explicit size and route revision.
pub const RELAY_HEADER: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nConnection: close\r\nX-Route-Revision: ";

/// Maximum MIME boundary length from RFC 2046.
pub const UPLOAD_BOUNDARY: usize = 70;
/// Unquoted token subset for single-file form uploads.
pub const UPLOAD_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.";
/// Multipart framing with an explicit boundary.
pub const UPLOAD_MEDIA: &str = "multipart/form-data; boundary=";
/// Never expose a private storage path on a failed upload.
pub const UPLOAD_ERROR: &str = "HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{\"status\":{\"error\":\"upload storage unavailable\"},\"time\":0}";
/// Prefix reserved for unfinished single-file uploads.
pub const UPLOAD_PREFIX: &str = ".prpl-upload-";
/// Required file disposition.
pub const UPLOAD_PART: &str = "content-disposition: form-data; name=\"";

/// Generate native HTTP definitions from the VM defaults.
#[must_use]
pub fn c_header() -> String {
    // Native admission limits. Bound stalled work independently of socket deadlines.
    const MAX_DRAIN_TICKS: usize = 1 << 20;
    const MAX_DISPATCH_DEPTH: usize = 16;
    const MAX_BUDGET_RETRIES: usize = 1024;
    const MAX_FENCE_RETRIES: usize = 64;
    const PUT_SPAN: &str = "http.decode_put";
    const BODY_SPAN: &str = "http.decode_body";
    use crate::memory::{MAX_BODY_BYTES, MAX_HEADER_BYTES, STREAM_CHUNK_BYTES};
    // Give clients a second to retire connections before the worker closes them.
    let advertised = IDLE_SECONDS - 1;
    let relay = format!(
        "#define PRPL_HTTP_RELAY_ERROR {RELAY_ERROR:?}\n#define PRPL_HTTP_RELAY_HEADER {RELAY_HEADER:?}\n"
    );
    relay
        + &format!(
            "#define PRPL_MAX_DRAIN_TICKS {MAX_DRAIN_TICKS}u\n#define PRPL_MAX_DISPATCH_DEPTH {MAX_DISPATCH_DEPTH}u\n#define PRPL_MAX_BUDGET_RETRIES {MAX_BUDGET_RETRIES}u\n#define PRPL_MAX_FENCE_RETRIES {MAX_FENCE_RETRIES}u\n#define PRPL_HTTP_PUT_SPAN {PUT_SPAN:?}\n#define PRPL_HTTP_BODY_SPAN {BODY_SPAN:?}\n#define PRPL_HTTP_REUSE \"keep-alive\\r\\nKeep-Alive: timeout={advertised}\"\n#define PRPL_UPLOAD_BOUNDARY {UPLOAD_BOUNDARY}u\n#define PRPL_UPLOAD_CHARS {UPLOAD_CHARS:?}\n#define PRPL_UPLOAD_MEDIA {UPLOAD_MEDIA:?}\n#define PRPL_UPLOAD_ERROR {UPLOAD_ERROR:?}\n#define PRPL_UPLOAD_PREFIX {UPLOAD_PREFIX:?}\n#define PRPL_UPLOAD_PART {UPLOAD_PART:?}\n#define PRPL_HTTP_FILE_ERROR {FILE_ERROR:?}\n#define PRPL_HTTP_FILE_HEADER {FILE_HEADER:?} \"%zu\\r\\n\\r\\n\"\n#define PRPL_HTTP_CONNECTIONS {CONNECTIONS}u\n#define PRPL_HTTP_SCRATCH {SCRATCH_PAGES}u\n#define PRPL_HTTP_CONFLICT {READ_CONFLICT:?}\n#define PRPL_HTTP_WORKERS {WORKERS}u\n#define PRPL_MAINTENANCE_CAPACITY {MAINTENANCE_CAPACITY}u\n#define PRPL_HTTP_IDLE {IDLE_SECONDS}u\n#define PRPL_HTTP_METHOD {MAX_METHOD}u\n#define PRPL_HTTP_TARGET {MAX_TARGET}u\n#define PRPL_HTTP_VALUE {VALUE_BYTES}u\n#define PRPL_HTTP_CONTAINER {CONTAINER_BYTES}u\n#define PRPL_HTTP_BODY {MAX_BODY_BYTES}u\n#define PRPL_STREAM_CHUNK {STREAM_CHUNK_BYTES}u\n#define PRPL_HTTP_HEAD {MAX_HEADER_BYTES}u\n#define PRPL_HTTP_UNAUTHORIZED {UNAUTHORIZED:?}\n#define PRPL_HTTP_BAD_REQUEST {BAD_REQUEST:?}\n#define PRPL_HTTP_HANDLER_ERROR {HANDLER_ERROR:?}\n#define PRPL_HTTP_TOO_LARGE {TOO_LARGE:?}\n"
        )
}
