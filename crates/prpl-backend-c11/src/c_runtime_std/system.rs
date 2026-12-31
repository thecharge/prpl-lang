//! Part 4B of the pure-MIT ISO C11 runtime: HTTP, DB, testing, memory, `OTel` telemetry, and RPC.

/// `OTel` runtime types (required before HTTP and system runtimes).
pub const PRPL_VAL_RUNTIME_OTEL_TYPES: &str = include_str!("../../c_src/otel_types.c");

/// Pure C11 `std/path` runtime (`TargetSupport::ALL`, works on Native, LLVM, WASM, and `no_std`).
pub const PRPL_VAL_RUNTIME_PATH: &str = include_str!("../../c_src/std_path.c");

/// Top-level async fiber reactor (`prpl_reactor_ensure`, `prpl_async_wait_fd`, `prpl_async_yield_timer`).
pub const PRPL_VAL_RUNTIME_REACTOR: &str = include_str!("../../c_src/async_reactor.c");

/// Optional HTTP, TLS, epoll, and RESP server C11 runtime (emitted when HTTP/net is imported).
pub const PRPL_VAL_RUNTIME_PART4B_HTTP: &str = concat!(
    "#define PRPL_ENABLE_HTTP 1\n",
    include_str!("../../c_src/http_authority.c"),
    "\n",
    include_str!("../../c_src/http_fixed.c"),
    "\n",
    include_str!("../../c_src/http_url_ws.c"),
    "\n",
    include_str!("../../c_src/http_input.c"),
    include_str!("../../c_src/http_tokens.c"),
    include_str!("../../c_src/http_fraction.c"),
    include_str!("../../c_src/http_numbers.c"),
    include_str!("../../c_src/http_record.c"),
    include_str!("../../c_src/http_json.c"),
    include_str!("../../c_src/http_dispatch.c"),
    include_str!("../../c_src/http_helpers.c"),
    include_str!("../../c_src/http_tls.c"),
    include_str!("../../c_src/http_client.c"),
    include_str!("../../c_src/http_relay.c"),
    include_str!("../../c_src/http_download.c"),
    include_str!("../../c_src/http_routes.c"),
    include_str!("../../c_src/http_upload.c"),
    include_str!("../../c_src/http_admission.c"),
    include_str!("../../c_src/http_roots.c"),
    include_str!("../../c_src/http_pool.c"),
    include_str!("../../c_src/http_async_lanes.c"),
    include_str!("../../c_src/http_epoll.c"),
    include_str!("../../c_src/resp_server.c"),
);

/// Core Part 4B of the pure-MIT ISO C11 runtime: `std/os`, `std/net`, `std/probe`, system and `OTel`.
pub const PRPL_VAL_RUNTIME_PART4B_CORE: &str = concat!(
    include_str!("../../c_src/std_os.c"),
    "\n",
    include_str!("../../c_src/std_net.c"),
    "\n",
    include_str!("../../c_src/std_probe.c"),
    "\n",
    include_str!("../../c_src/std_fixed.c"),
    "\n",
    include_str!("../../c_src/std_http_ext.c"),
    "\n",
    include_str!("../../c_src/std_system.c"),
);

/// Native-socket `std/db` (`PostgreSQL` v3 SCRAM-SHA-256 + TLS + pool, Redis RESP2).
pub const PRPL_VAL_RUNTIME_DB: &str = concat!(
    include_str!("../../c_src/std_db.c"),
    "\n",
    include_str!("../../c_src/std_db_ext.c"),
);

/// Optional checkpoint, stage RPC, and structured logging runtime.
pub const PRPL_VAL_RUNTIME_STAGE_RPC: &str = concat!(
    "\n",
    include_str!("../../c_src/checkpoint_io.c"),
    include_str!("../../c_src/std_stage_rpc.c")
);

/// Part 4B of the pure-MIT ISO C11 runtime: HTTP, DB, testing, memory, `OTel` telemetry, and RPC.
pub const PRPL_VAL_RUNTIME_PART4B: &str = concat!(
    "#define PRPL_ENABLE_HTTP 1\n",
    include_str!("../../c_src/http_authority.c"),
    "\n",
    include_str!("../../c_src/http_fixed.c"),
    "\n",
    include_str!("../../c_src/std_path.c"),
    "\n",
    include_str!("../../c_src/async_reactor.c"),
    "\n",
    include_str!("../../c_src/http_url_ws.c"),
    "\n",
    include_str!("../../c_src/http_input.c"),
    include_str!("../../c_src/http_tokens.c"),
    include_str!("../../c_src/http_fraction.c"),
    include_str!("../../c_src/http_numbers.c"),
    include_str!("../../c_src/http_record.c"),
    include_str!("../../c_src/http_json.c"),
    include_str!("../../c_src/http_dispatch.c"),
    include_str!("../../c_src/http_helpers.c"),
    include_str!("../../c_src/http_tls.c"),
    include_str!("../../c_src/http_client.c"),
    include_str!("../../c_src/http_relay.c"),
    include_str!("../../c_src/http_download.c"),
    include_str!("../../c_src/http_routes.c"),
    include_str!("../../c_src/http_upload.c"),
    include_str!("../../c_src/http_admission.c"),
    include_str!("../../c_src/http_roots.c"),
    include_str!("../../c_src/http_pool.c"),
    include_str!("../../c_src/http_async_lanes.c"),
    include_str!("../../c_src/http_epoll.c"),
    include_str!("../../c_src/resp_server.c"),
    include_str!("../../c_src/std_db.c"),
    "\n",
    include_str!("../../c_src/std_db_ext.c"),
    "\n",
    include_str!("../../c_src/std_os.c"),
    "\n",
    include_str!("../../c_src/std_net.c"),
    "\n",
    include_str!("../../c_src/std_probe.c"),
    "\n",
    include_str!("../../c_src/std_fixed.c"),
    "\n",
    include_str!("../../c_src/std_http_ext.c"),
    "\n",
    include_str!("../../c_src/std_system.c"),
    "\n",
    include_str!("../../c_src/checkpoint_io.c"),
    include_str!("../../c_src/std_stage_rpc.c")
);
