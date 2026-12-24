use std::env;
use std::io::{self, Write};

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn main() {
    let input = env::args().nth(1).unwrap_or_else(|| "prpl-lang-bench-360-edge-payload".to_string());
    let h = fnv1a(input.as_bytes());
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{{\"workload\":\"W5\",\"len\":{},\"fnv1a\":\"{:016x}\"}}", input.len(), h);
}
