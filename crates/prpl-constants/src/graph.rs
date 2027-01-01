//! Shared hypergraph, indexing, quality-gate, and mutation engine constants (`4.1`).

/// Default relative path to the repository qualification `SQLite` hypergraph database.
pub const DEFAULT_REPO_GRAPH_REL: &str = "target/qualification/prpl-hypergraph.sqlite";

/// Relative path to the standards ownership and vendor-exception manifest.
pub const OWNERSHIP_TOML_REL: &str = "tooling/standards/ownership.toml";

/// Relative path to the STRIDE security control catalog.
pub const STRIDE_TOML_REL: &str = "security/stride.toml";

/// Relative path to the CI workflow security and runner lifecycle policy.
pub const CI_POLICY_TOML_REL: &str = "tooling/standards/ci_policy.toml";

/// Relative path to the persisted Mutastic mutation reports directory.
pub const MUTASTIC_REPORTS_REL: &str = "target/qualification/mutastic";

/// Relative path to the vendored Z3 static archive cache directory.
pub const VENDORED_Z3_REL: &str = "target/qualification/vendored-z3";

/// Relative path to the release base commit manifest.
pub const RELEASE_BASE_TOML_REL: &str = "scripts/release_base.toml";

/// External tool binary names invoked by the hypergraph engine.
pub const TOOL_CARGO: &str = "cargo";
/// External `cargo-mutastic` binary name.
pub const TOOL_CARGO_MUTASTIC: &str = "cargo-mutastic";
/// External `git` binary name.
pub const TOOL_GIT: &str = "git";
/// External `rustc` binary name.
pub const TOOL_RUSTC: &str = "rustc";

/// Maximum physical lines per source file before `max_file_lines` triggers.
pub const MAX_FILE_LINES: usize = 1000;

/// Maximum cyclomatic complexity per function before `max_cc` triggers.
pub const MAX_CYCLOMATIC_COMPLEXITY: usize = 15;

/// Maximum lines per function before `max_fn_lines` triggers.
pub const MAX_FN_LINES: usize = 80;

/// Maximum control-flow nesting depth per function before `max_nesting` triggers.
pub const MAX_NESTING_DEPTH: usize = 4;

/// Default minimum mutation kill score percentage (`0..=100`).
pub const DEFAULT_MIN_MUTATION_SCORE: f64 = 80.0;

/// Default `SQLite` busy timeout in milliseconds.
pub const SQLITE_BUSY_TIMEOUT_MS: u64 = 30_000;

/// Default parallel worker count for `prpl graph mutate`.
pub const DEFAULT_MUTATION_JOBS: usize = 8;

/// Process exit codes shared across `prpl` CLI and `prpl-task`.
pub const EXIT_OK: u8 = 0;
/// Process exit code for test/gate/runtime failures.
pub const EXIT_FAIL: u8 = 1;
/// Process exit code for compile/type/usage errors.
pub const EXIT_COMPILE: u8 = 3;
/// Process exit code for internal/I/O failures.
pub const EXIT_INTERNAL: u8 = 4;

/// Workspace roots indexed into the `SQLite` hypergraph.
pub const INDEX_ROOTS: &[&str] = &[
    "crates",
    "runtime",
    "examples",
    "tests",
    "web",
    "formal",
    "security",
    "docs",
    "scripts",
    "tooling",
    "editors",
    "ide",
    "cluster",
    "python",
    "benchmarks",
    ".githooks",
    ".github",
];

/// Edge kind for indexed files (`idx:file`).
pub const EDGE_IDX_FILE: &str = "idx:file";
/// Edge kind for indexed declarations (`idx:decl_raw`).
pub const EDGE_IDX_DECL_RAW: &str = "idx:decl_raw";
/// Edge kind for indexed functions (`idx:fn`).
pub const EDGE_IDX_FN: &str = "idx:fn";
/// Edge kind for indexed security findings (`idx:security`).
pub const EDGE_IDX_SECURITY: &str = "idx:security";
/// Edge kind for indexed STRIDE controls (`idx:stride`).
pub const EDGE_IDX_STRIDE: &str = "idx:stride";
/// Edge kind for indexed formal proof artifacts (`idx:formal`).
pub const EDGE_IDX_FORMAL: &str = "idx:formal";
/// Edge kind for indexed mutable sites (`idx:mut_site`).
pub const EDGE_IDX_MUT_SITE: &str = "idx:mut_site";
/// Edge kind for indexed Cargo dependencies (`idx:dep`).
pub const EDGE_IDX_DEP: &str = "idx:dep";
/// Edge kind for indexed env reads (`idx:env_read`).
pub const EDGE_IDX_ENV_READ: &str = "idx:env_read";
/// Edge kind for indexed PRPL loops (`idx:loop`).
pub const EDGE_IDX_LOOP: &str = "idx:loop";
/// Edge kind for calls inside PRPL loops (`idx:call_in_loop`).
pub const EDGE_IDX_CALL_IN_LOOP: &str = "idx:call_in_loop";
/// Edge kind for heap allocations inside PRPL functions or loops (`idx:fn_alloc`).
pub const EDGE_IDX_FN_ALLOC: &str = "idx:fn_alloc";
/// Edge kind for PRPL function-to-function call edges (`idx:fn_call`).
pub const EDGE_IDX_FN_CALL: &str = "idx:fn_call";
/// Edge kind for loop rewindability classification (`idx:loop_rewind_status`).
pub const EDGE_IDX_LOOP_REWIND_STATUS: &str = "idx:loop_rewind_status";
/// Edge kind for mutation runs (`run:mutant`).
pub const EDGE_RUN_MUTANT: &str = "run:mutant";
/// Edge kind for gate executions (`run:gate`).
pub const EDGE_RUN_GATE: &str = "run:gate";
/// Edge kind for external `Cargo.lock` supply-chain dependencies (`idx:ext_dep`).
pub const EDGE_IDX_EXT_DEP: &str = "idx:ext_dep";
/// Edge kind for C11 native boundary/memory sinks (`idx:c11_sink`).
pub const EDGE_IDX_C11_SINK: &str = "idx:c11_sink";
/// Edge kind for Rust IR enum `match` exhaustiveness records (`idx:ir_match`).
pub const EDGE_IDX_IR_MATCH: &str = "idx:ir_match";
/// Edge kind for GitHub Actions workflow contract checks (`idx:ci_workflow`).
pub const EDGE_IDX_CI_WORKFLOW: &str = "idx:ci_workflow";
/// Edge kind for test subprocess `.spawn()` RAII guard checks (`idx:test_spawn`).
pub const EDGE_IDX_TEST_SPAWN: &str = "idx:test_spawn";
/// Edge kind for C11 blocking I/O calls under `pthread_mutex_lock` (`idx:c11_lock_io`).
pub const EDGE_IDX_C11_LOCK_IO: &str = "idx:c11_lock_io";
/// Relative path to typed security boundary validator rules (`Gate #2`).
pub const VALIDATORS_TOML_REL: &str = "security/validators.toml";
/// Relative path to typed 8-backend semantic parity matrix (`Gate #4`).
pub const PARITY_MATRIX_TOML_REL: &str = "tooling/standards/parity_matrix.toml";
/// Relative path to typed performance telemetry baselines (`Gate #8`).
pub const PERF_BASELINES_TOML_REL: &str = "benchmarks/perf_baselines.toml";
/// Edge kind for security boundary entry points (`idx:sec_entry`).
pub const EDGE_IDX_SEC_ENTRY: &str = "idx:sec_entry";
/// Edge kind for indexed call edges used in boundary dominance (`idx:call`).
pub const EDGE_IDX_CALL: &str = "idx:call";
/// Edge kind for security boundary validators (`idx:sec_validator`).
pub const EDGE_IDX_SEC_VALIDATOR: &str = "idx:sec_validator";
/// Edge kind for security boundary sinks (`idx:sec_sink`).
pub const EDGE_IDX_SEC_SINK: &str = "idx:sec_sink";
/// Edge kind for parity matrix features (`idx:feature`).
pub const EDGE_IDX_FEATURE: &str = "idx:feature";
/// Edge kind for backend parity runs (`run:parity`).
pub const EDGE_RUN_PARITY: &str = "run:parity";
/// Edge kind for C11 preprocessor guards (`idx:c11_ifdef`).
pub const EDGE_IDX_C11_IFDEF: &str = "idx:c11_ifdef";
/// Edge kind for embedded C11 hazards (`idx:c11_embed_hazard`).
pub const EDGE_IDX_C11_EMBED_HAZARD: &str = "idx:c11_embed_hazard";
/// Edge kind for embedded chip ASan/UBSan + `nm -u` verification runs (`run:embedded_chip`).
pub const EDGE_RUN_EMBEDDED_CHIP: &str = "run:embedded_chip";
/// Edge kind for static codegen guardrails (`idx:codegen_guard`).
pub const EDGE_IDX_CODEGEN_GUARD: &str = "idx:codegen_guard";
/// Edge kind for performance baseline observations (`obs:perf_baseline`).
pub const EDGE_OBS_PERF_BASELINE: &str = "obs:perf_baseline";
/// Edge kind for performance run observations (`obs:perf_run`).
pub const EDGE_OBS_PERF_RUN: &str = "obs:perf_run";
/// Rust IR enum types checked for exhaustive `match` handling (`Gate #1`).
pub const IR_MATCH_ENUMS: &[&str] = &["PirStmt", "PirExpr", "TypeExpr", "Stmt", "Expr", "SsaOp"];
/// C11 blocking I/O functions forbidden while holding a `pthread_mutex_lock` (`Gate #7b`).
pub const C11_BLOCKING_IO_CALLS: &[&str] = &[
    "recv",
    "recvfrom",
    "recvmsg",
    "send",
    "sendto",
    "sendmsg",
    "accept",
    "accept4",
    "connect",
    "poll",
    "epoll_wait",
    "select",
    "read",
    "write",
    "pread",
    "pwrite",
    "fsync",
    "fdatasync",
    "sleep",
    "usleep",
    "nanosleep",
    "SSL_read",
    "SSL_write",
    "SSL_connect",
    "SSL_accept",
];
/// Vector kind identifier for 64-dim function structural embeddings.
pub const VEC_KIND_FN_STRUCT: &str = "fn_struct_v1";
/// Vector kind identifier for 64-dim mutation-site embeddings.
pub const VEC_KIND_MUT_SITE: &str = "mut_site_v1";
/// Fixed dimension of deterministic `HyperVec` SQ8 structural vectors.
pub const HYPERVEC_DIM: usize = 64;
/// Fixed SQ8 quantization scale (`round(127.0 * x)`).
pub const SQ8_SCALE: f32 = 127.0;
/// Default cosine similarity threshold for Type-3 clone retrieval.
pub const DEFAULT_CLONE_MIN_SIM: f32 = 0.92;
/// Hyperedge kind for closed-loop fuzzer coverage and crash traces (`18.7`).
pub const EDGE_RUN_FUZZ_TRACE: &str = "run:fuzz_trace";
/// Default damping factor `alpha` for normalized hypergraph Laplacian diffusion (`18.6`).
pub const DEFAULT_DIFFUSION_ALPHA: f32 = 0.5;
/// Default iteration count for normalized hypergraph Laplacian diffusion (`18.6`).
pub const DEFAULT_DIFFUSION_STEPS: usize = 8;

/// Edge kind for requirement-to-invariant contracts (`idx:req_inv`, Gate #9).
pub const EDGE_IDX_REQ_INV: &str = "idx:req_inv";
/// Edge kind for requirement-to-code ownership mappings (`idx:req_own`, Gate #9).
pub const EDGE_IDX_REQ_OWN: &str = "idx:req_own";
/// Edge kind for invariant-to-test polarity links (`idx:inv_test`, Gate #9).
pub const EDGE_IDX_INV_TEST: &str = "idx:inv_test";
/// Edge kind for requirements closure verification runs (`run:req_closure`, Gate #9).
pub const EDGE_RUN_REQ_CLOSURE: &str = "run:req_closure";
/// Contract block marker inside `openspec/specs/*/spec.md` (`Gate #9`).
pub const REQ_CONTRACT_MARKER: &str = "# prpl-req-contract";
/// Required canonical backend count for full requirement closure parity (`Gate #9`).
pub const REQ_REQUIRED_BACKENDS: usize = 8;
/// Mandatory safety control categories for requirement closure (`Gate #9`).
pub const REQ_REQUIRED_CONTROLS: &[&str] = &["adversarial", "oom", "concurrency"];

/// `SQLite` Schema v2 metadata table name (`Task 4.2`).
pub const TABLE_GRAPH_META: &str = "graph_meta";
/// `SQLite` Schema v2 monotonic revision key in `graph_meta` (`Task 4.2`).
pub const META_KEY_REV_SEQ: &str = "rev_seq";
/// `SQLite` Schema v2 schema version key in `graph_meta` (`Task 4.2`).
pub const META_KEY_SCHEMA_V2: &str = "schema_v2";
/// `SQLite` Schema v2 packed vector table name for `Blob::reopen` I/O (`Task 4.4`).
pub const TABLE_NODE_VECTORS_V2: &str = "node_vectors_v2";
/// `SQLite` Schema v2 vector BLOB column name for `Blob::reopen` I/O (`Task 4.4`).
pub const COL_QVEC: &str = "qvec";
/// Fixed byte length of a 16-byte binary `UUIDv7` BLOB in Schema v2 (`Task 4.2`).
pub const UUIDV7_BLOB_LEN: usize = 16;

/// Default deterministic shard count for 100M `LoC` hypergraph federation (`Task 4.11`).
pub const DEFAULT_SHARD_COUNT: usize = 64;
/// Maximum simultaneously attached shard databases per federated query (`K <= 4`, `Task 4.11`).
pub const MAX_ATTACHED_SHARDS: usize = 4;
/// Maximum simultaneously resident lazy shard CSR caches (`W <= 2`, `Task 4.11`).
pub const MAX_RESIDENT_SHARD_CSRS: usize = 2;
/// Relative filename for the federation catalog `SQLite` database (`Task 4.11`).
pub const SHARD_CATALOG_FILE: &str = "catalog.sqlite";
/// Relative directory name for shard `SQLite` databases (`Task 4.11`).
pub const SHARD_DIR_NAME: &str = "shards";
/// Federation catalog table storing shard metadata (`Task 4.11`).
pub const TABLE_SHARD_CATALOG: &str = "shard_catalog";
/// Federation catalog table storing cross-shard summary edges (`Task 4.11`).
pub const TABLE_CROSS_SHARD_EDGES: &str = "cross_shard_edges";

/// Fixed-point fractional bit shift for Q16.16 GBDT inference (`Task 4.8`).
pub const GBDT_Q16_SHIFT: u32 = 16;
/// Fixed-point Q16.16 representation of `1.0` (`65536`, Proof 03 lower clamp, `Task 4.8`).
pub const GBDT_Q16_ONE: i32 = 1 << 16;
/// Fixed-point Q16.16 representation of `2.0` (`131072`, Proof 03 upper clamp, `Task 4.8`).
pub const GBDT_Q16_TWO: i32 = 2 << 16;

/// LSP advisory diagnostic code for module/function split candidates (`Task 4.10`).
pub const ADV_CODE_SPLIT_CANDIDATE: &str = "ADV001";
/// LSP advisory diagnostic code for over-fragmented join candidates (`Task 4.10`).
pub const ADV_CODE_JOIN_CANDIDATE: &str = "ADV002";
/// LSP advisory diagnostic code for dead or unused public exports (`Task 4.10`).
pub const ADV_CODE_DEAD_EXPORT: &str = "ADV003";
/// LSP advisory diagnostic code for complexity/parameter budget hints (`Task 4.10`).
pub const ADV_CODE_COMPLEXITY_BUDGET: &str = "ADV004";

/// Default maximum rows returned by `prpl graph query` when `--limit` is omitted (`Task 18.13`).
pub const DEFAULT_QUERY_LIMIT: usize = 1_000;
/// Default directory name for external language indexer adapter manifests (`Task 18.13`).
pub const DEFAULT_ADAPTER_DIR_NAME: &str = "adapters";
/// Default external adapter subprocess timeout in milliseconds (`Task 18.13`).
pub const DEFAULT_ADAPTER_TIMEOUT_MS: u64 = 10_000;
/// Maximum allowed external adapter subprocess timeout in milliseconds (`Task 18.13`).
pub const MAX_ADAPTER_TIMEOUT_MS: u64 = 60_000;
/// Shell executables forbidden as external plugin or adapter commands (`Task 18.13`).
pub const FORBIDDEN_SHELL_COMMANDS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "ksh",
    "csh",
    "tcsh",
    "cmd",
    "cmd.exe",
    "powershell",
    "pwsh",
];
