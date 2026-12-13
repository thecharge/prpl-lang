//! Part 4B of the pure-MIT ISO C11 runtime: HTTP, DB, testing, memory, `OTel` telemetry, and RPC.

/// Part 4B of the pure-MIT ISO C11 runtime: HTTP, DB, testing, memory, `OTel` telemetry, and RPC.
pub const PRPL_VAL_RUNTIME_PART4B: &str = concat!(
    include_str!("../../c_src/http_fixed.c"),
    "\n",
    include_str!("../../c_src/std_system.c")
);
