//! Shared names and limits for freestanding targets.

/// Default board declaration next to a package or source.
pub const BOARD_FILE: &str = "board.toml";

/// Smallest static arena emitted by the embedded C runtime.
pub const MIN_SLAB_BYTES: usize = 1024;

/// Standard library modules unavailable on freestanding targets.
pub const HOSTED_MODULES: &[&str] = &[
    "http", "db", "fs", "os", "board", "gpu", "testing", "regex", "math",
];

/// Hosted imports that cannot become freestanding adapter hooks via an extern declaration.
pub fn is_hosted_symbol(name: &str) -> bool {
    const HEAP: &[&str] = &[
        "malloc",
        "calloc",
        "realloc",
        "reallocarray",
        "free",
        "aligned_alloc",
        "posix_memalign",
        "mmap",
        "munmap",
        "sbrk",
        "brk",
    ];
    const NETWORK: &[&str] = &[
        "socket",
        "socketpair",
        "bind",
        "connect",
        "listen",
        "accept",
        "accept4",
        "recv",
        "recvfrom",
        "recvmsg",
        "send",
        "sendto",
        "sendmsg",
        "shutdown",
        "setsockopt",
        "getsockopt",
        "getaddrinfo",
        "freeaddrinfo",
    ];
    const HOST: &[&str] = &[
        "open",
        "openat",
        "read",
        "write",
        "close",
        "fopen",
        "fclose",
        "fread",
        "fwrite",
        "printf",
        "fprintf",
        "syscall",
        "exit",
        "_exit",
        "abort",
        "__errno_location",
    ];
    name.starts_with("pthread_")
        || HEAP.contains(&name)
        || NETWORK.contains(&name)
        || HOST.contains(&name)
}
