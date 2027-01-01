//! Process environment keys shared by the compiler and generated native programs.

macro_rules! environment {
    ($($(#[$doc:meta])* $name:ident;)+) => {
        $($(#[$doc])* pub const $name: &str = concat!("PRPL_", stringify!($name));)+

        /// C constants emitted before the standalone native runtime.
        pub const C_HEADER: &str = concat!($(
            "#define PRPL_ENV_", stringify!($name), " \"PRPL_", stringify!($name), "\"\n",
        )+ "#define PRPL_ENV_TMPDIR \"TMPDIR\"\n",
        "#define PRPL_ENV_HOST_TRACEPARENT \"TRACEPARENT\"\n",
        "#define PRPL_ENV_STAGE_ADDRESS(name) \"PRPL_STAGE_\" name \"_ADDR\"\n");
    };
}

environment! {
    /// Token used to fetch private Git packages.
    GIT_TOKEN;
    /// Registry authentication token.
    REGISTRY_TOKEN;
    /// Client certificate path.
    TLS_CERT;
    /// Client key path.
    TLS_KEY;
    /// Registry certificate authority path.
    TLS_CA;
    /// Dedicated PEM trust bundle for outgoing application HTTPS requests.
    HTTP_CA_FILE;
    /// Git identity file.
    SSH_KEY;
    /// Memory backend selected for a test.
    MEMORY_BACKEND;
    /// Expected digest of the compiler selected by delivery.
    COMPILER_SHA256;
    /// Supply the key for checkpoint authentication.
    CHECKPOINT_KEY;
    /// Environment variable containing the active Git credential.
    ACTIVE_GIT_TOKEN_ENV;
    /// Disable local compilation cache reuse.
    NO_CACHE;
    /// Enable FIPS 140-3 provider delegation mode.
    FIPS;
    /// Resolve dependencies without network access.
    OFFLINE;
    /// Select the telemetry output mode.
    OTEL_MODE;
    /// Select the telemetry output destination.
    OTEL_OUT;
    /// Override the package registry location.
    REGISTRY;
    /// Supply the release signing key.
    SIGNING_KEY;
    /// Comma-separated pinned Ed25519 public keys trusted for package signature verification.
    TRUSTED_PUBKEYS;
    /// Require valid Ed25519 `signature.json` verification on package lock/fetch.
    REQUIRE_SIGNATURE;
    /// Optional Sigstore/Rekor transparency log base URL for release verification.
    REKOR_URL;
    /// Optional directory containing OS/local keyring secret files for private registries.
    KEYRING_DIR;
    /// Optional path to an air-gapped offline registry mirror tarball.
    MIRROR_TARBALL;
    /// Directory containing static OpenSSL 3 libraries for static-musl TLS linking.
    STATIC_OPENSSL_DIR;
    /// Directory containing static mbedTLS libraries for static-musl TLS linking.
    STATIC_MBEDTLS_DIR;
    /// Deterministic Git commit SHA override embedded by `prpl-cli` build script.
    GIT_SHA;
    /// Run VM workloads inside the configured sandbox.
    VM_SANDBOX;
    /// Regenerate documentation from verified test outputs.
    WRITE_DOCS;
    /// Limit native worker threads within the process CPU allowance.
    THREADS;
    /// Report the native worker budget and observed CPUs to standard error.
    TRACE_WORKERS;
    /// Comma-separated test suites explicitly excluded for this release invocation.
    EXCLUDE_TESTS;
    /// Benchmark execution mode: all, none, or comma-separated benchmark suite names.
    BENCH_MODE;
    /// Process setting read by the native runtime.
    BIN;
    /// Process setting read by the native runtime.
    CHECKPOINT_OUT;
    /// Process setting read by the native runtime.
    CHECKPOINT_PROGRAM;
    /// Process setting read by the native runtime.
    CHECKPOINT_SHA256;
    /// Process setting read by the native runtime.
    LOG_LEVEL;
    /// Process setting read by the native runtime.
    MEM_BUDGET;
    /// Process setting read by the native runtime.
    MUTANT_ID;
    /// Process setting read by the native runtime.
    NODE_ID;
    /// Active OTA slot override (`a` or `b`) for `prpl update`.
    OTA_SLOT;
    /// Host ABI version override for `prpl update` compatibility checks.
    OTA_HOST_ABI;
    /// Path to the granted capabilities JSON file for `prpl update`.
    OTA_CAPS_FILE;
    /// Process setting read by the native runtime.
    SNAP_FILE;
    /// Process setting read by the native runtime.
    SPILL_POLICY;
    /// Process setting read by the native runtime.
    STAGE_ONCE;
    /// Address shared by stages without an individual override.
    STAGE_ADDR;
    /// Stage selected for failure injection.
    FAIL_STAGE;
    /// Process setting read by the native runtime.
    STAGE_TOKEN;
    /// Private binary stream of executed statement IDs from a test worker.
    TEST_HITS;
    /// Per-trial file reporting the memory policy compiled into the native test.
    TEST_ENGINE;
    /// Uncaught fault code, source line and message for the selected trial.
    TEST_FAULT;
    /// Ordered, seeded property inputs for a trial.
    TEST_INPUTS;
    /// Name of the selected case, used for snapshots.
    TEST_NAME;
    /// Path to the private snapshot request from a compiled test.
    TEST_REQUEST;
    /// Temporary file used to write an entire request before publishing it.
    TEST_STAGING;
    /// Process setting read by the native runtime.
    TRACEPARENT;
    /// Process setting read by the native runtime.
    TRANSPORT;
    /// Optional directory containing external language indexer adapter manifests (`adapters/*.toml`).
    ADAPTER_DIR;
    /// Optional directory containing external read-only `.sql` view definitions for `prpl graph query`.
    QUERY_VIEWS_DIR;
    /// Override the content-addressed object file cache directory.
    OBJ_CACHE;
    /// Listen address for PRPL HTTP servers.
    HTTP_ADDR;
    /// Database connection string (DSN) for PRPL database clients.
    DB_DSN;
}

macro_rules! rust_env_keys {
    ($($(#[$doc:meta])* $name:ident;)+) => {
        $($(#[$doc])* pub const $name: &str = concat!("PRPL_", stringify!($name));)+
    };
}

rust_env_keys! {
    /// Override the root hypergraph policy pack directory.
    ROOT_POLICY_DIR;
    /// Override the workspace hypergraph policy pack directory.
    POLICY_DIR;
    /// Optional overlay policy file or directory applied on top of active policy packs.
    POLICY_OVERLAY;
    /// Require a real `wasmtime` binary during WASI component tests.
    REQUIRE_WASMTIME;
    /// Duration in seconds for fuzzing runs in CLI tests.
    FUZZ_SECONDS;
    /// Example name selector passed to CLI example tests.
    EXAMPLE;
    /// Update golden snapshot fixtures in place when set.
    BLESS;
    /// Secret value injected into sandbox isolation tests to verify scrubbing.
    TEST_SANDBOX_SECRET;
    /// Stage address override for the `scan` stage (`PRPL_STAGE_SCAN_ADDR`).
    STAGE_SCAN_ADDR;
    /// Isolated root directory passed to child processes in toolchain discovery tests.
    TEST_TOOL_ROOT;
    /// Subprocess case selector for isolated object-cache unit tests.
    OBJECT_TEST_ISOLATED_CASE;
    /// Subprocess case selector for binary-cache integration tests.
    TEST_BINARY_CACHE_CASE;
    /// Host C compiler path passed to child processes in toolchain selection tests.
    TEST_SYSTEM_CC;
    /// Subprocess case selector for LLVM native cache integration tests.
    TEST_LLVM_CACHE_CASE;
    /// Subprocess mode selector for LLVM sharded TU and PCO integration tests.
    TEST_R12_MODE;
    /// Output path passed to child processes in LLVM sharded TU and PCO tests.
    TEST_R12_OUT;
    /// Subprocess cache setting selector for SMT proof-cache unit tests.
    TEST_PROOF_CACHE_SETTING;
    /// Subprocess response selector for external SMT solver integration tests.
    TEST_SOLVER_RESPONSE;
    /// Subprocess lifecycle mode for LSP stdio exit integration tests.
    TEST_LSP_CHILD;
    /// Subprocess cache setting selector for LSP package-policy integration tests.
    TEST_LSP_CACHE_SETTING;
}

/// Format the per-stage address environment variable key (`PRPL_STAGE_<NAME>_ADDR`).
#[must_use]
pub fn stage_address_env(name: &str) -> String {
    format!("PRPL_STAGE_{}_ADDR", name.to_ascii_uppercase())
}

macro_rules! host_keys {
    ($($key:ident),+) => {
        $(
            #[doc = concat!("Host setting `", stringify!($key), "`.")]
            pub const $key: &str = stringify!($key);
        )+
    };
}

host_keys!(
    PATH,
    TMPDIR,
    NEXTEST_TEST_THREADS,
    CC,
    XDG_CACHE_HOME,
    HOME,
    GIT_ASKPASS,
    GIT_SSH_COMMAND,
    GIT_TERMINAL_PROMPT,
    SOURCE_DATE_EPOCH,
    TAR_OPTIONS,
    GITHUB_TOKEN,
    CARGO_TARGET_DIR,
    CARGO_BUILD_JOBS,
    CARGO_MANIFEST_DIR,
    COLUMNS,
    LINES
);

/// W3C propagation header received from the host.
pub const HOST_TRACEPARENT: &str = "TRACEPARENT";
