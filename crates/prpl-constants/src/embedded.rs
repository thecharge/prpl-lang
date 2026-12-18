//! Operations that require a host operating system.

/// Standard library modules unavailable on freestanding targets.
pub const HOSTED_MODULES: &[&str] = &["http", "db", "fs", "os", "board", "gpu", "testing", "regex"];
