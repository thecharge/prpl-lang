//! Single-source-of-truth standard library, decorator, and core-type member catalog (`Task 17.3`).
//!
//! Shared directly by `prpl-check`, `prpl-vm`, `prpl-backend-c11`, `prpl-lsp`, and docs
//! so completions, type checking, native emission, and documentation never drift.

/// Metadata for one member exported by a `std/*` module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StdMemberSpec {
    /// Member name (e.g. `"open"`, `"ring"`, `"stddev"`).
    pub name: &'static str,
    /// Human-readable PRPL signature (e.g. `"board.open(): Board<T>"`).
    pub signature: &'static str,
    /// Short plain-English description.
    pub doc: &'static str,
}

/// Metadata for one canonical PRPL `@decorator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecoratorSpec {
    /// Decorator name without `@`.
    pub name: &'static str,
    /// Minimum PRPL level (`1`, `2`, or `3`).
    pub level: u8,
    /// Short usage and plain-English description.
    pub doc: &'static str,
}

/// Metadata for one canonical property or method on a core PRPL type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeMemberSpec {
    /// Property or method name.
    pub name: &'static str,
    /// True for method `x.name(...)`, false for property `x.name`.
    pub is_method: bool,
    /// Human-readable type or function signature.
    pub signature: &'static str,
    /// Short plain-English description.
    pub doc: &'static str,
}

const fn std_m(name: &'static str, signature: &'static str, doc: &'static str) -> StdMemberSpec {
    StdMemberSpec {
        name,
        signature,
        doc,
    }
}

const fn prop(name: &'static str, signature: &'static str, doc: &'static str) -> TypeMemberSpec {
    TypeMemberSpec {
        name,
        is_method: false,
        signature,
        doc,
    }
}

const fn meth(name: &'static str, signature: &'static str, doc: &'static str) -> TypeMemberSpec {
    TypeMemberSpec {
        name,
        is_method: true,
        signature,
        doc,
    }
}

/// Canonical decorators across PRPL Levels 1–3.
pub const CANONICAL_DECORATORS: &[DecoratorSpec] = &[
    DecoratorSpec {
        name: "doc",
        level: 1,
        doc: "@doc(\"language/chapter\") — bind test to generated documentation",
    },
    DecoratorSpec {
        name: "unit",
        level: 1,
        doc: "@unit — pure unit test tier (no FS/network I/O)",
    },
    DecoratorSpec {
        name: "integration",
        level: 1,
        doc: "@integration — integration test tier",
    },
    DecoratorSpec {
        name: "e2e",
        level: 1,
        doc: "@e2e — end-to-end test tier",
    },
    DecoratorSpec {
        name: "span",
        level: 1,
        doc: "@span(\"name\") — emit OpenTelemetry trace span",
    },
    DecoratorSpec {
        name: "retry",
        level: 1,
        doc: "@retry(N) — retry fallible @idempotent function up to N times",
    },
    DecoratorSpec {
        name: "bound",
        level: 2,
        doc: "@bound(N) — loop unroll bound for SMT prove blocks",
    },
    DecoratorSpec {
        name: "idempotent",
        level: 2,
        doc: "@idempotent — attest function is safe to retry",
    },
    DecoratorSpec {
        name: "allow_mutation",
        level: 2,
        doc: "@allow_mutation(\"reason\") — audited in-place mutation escape hatch",
    },
    DecoratorSpec {
        name: "ignore_metric",
        level: 2,
        doc: "@ignore_metric(\"reason\") — audited complexity/line escape hatch",
    },
    DecoratorSpec {
        name: "memory",
        level: 2,
        doc: "@memory(\"tree\"|\"slab\") — module memory backend preference",
    },
    DecoratorSpec {
        name: "pack",
        level: 3,
        doc: "@pack — forbid record field reordering and padding",
    },
    DecoratorSpec {
        name: "align",
        level: 3,
        doc: "@align(N) — explicit byte alignment on record type",
    },
    DecoratorSpec {
        name: "pin",
        level: 3,
        doc: "@pin — pin value in non-moving memory",
    },
    DecoratorSpec {
        name: "gpu",
        level: 3,
        doc: "@gpu — pure compute kernel for SPIR-V/PTX",
    },
    DecoratorSpec {
        name: "stage",
        level: 3,
        doc: "@stage(\"name\") — distributed cluster execution stage",
    },
    DecoratorSpec {
        name: "checkpoint",
        level: 3,
        doc: "@checkpoint — persist closed task state for prpl resume",
    },
    DecoratorSpec {
        name: "allow_unsafe",
        level: 3,
        doc: "@allow_unsafe(\"reason\") — audited FFI extern fn boundary",
    },
];

const MEM_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "limit",
        "mem.limit(14<MB>) { ... }",
        "Run a block inside a hard zero-storage byte budget.",
    ),
    std_m(
        "used",
        "mem.used(): int",
        "Current live bytes inside the active region.",
    ),
    std_m(
        "peak",
        "mem.peak(): int",
        "Peak allocated bytes observed so far.",
    ),
    std_m(
        "rss_bytes",
        "mem.rss_bytes(): int",
        "Current OS process resident set size in bytes.",
    ),
    std_m(
        "MemoryError",
        "MemoryError",
        "Error type returned when a mem.limit boundary fills.",
    ),
];

const QUEUE_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "ring",
        "queue.ring(cap: int): Ring<T>",
        "Create a fixed-capacity flat-memory circular buffer.",
    ),
    std_m(
        "push",
        "queue.push(mut r: Ring<T>, val: T): void",
        "Push an item onto the ring buffer (overwrites oldest when full).",
    ),
    std_m(
        "pop",
        "queue.pop(mut r: Ring<T>): T?",
        "Pop the oldest item from the ring buffer, or null if empty.",
    ),
    std_m(
        "items",
        "queue.items(r: Ring<T>): T[]",
        "Snapshot all ring items in FIFO order.",
    ),
    std_m(
        "len",
        "queue.len(r: Ring<T>): int",
        "Number of items currently stored in the ring.",
    ),
    std_m("Ring", "Ring<T>", "Fixed-capacity circular buffer type."),
];

const BOARD_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "open",
        "board.open(): Board<T>",
        "Open a new MVCC snapshot-isolated key-value board.",
    ),
    std_m(
        "get",
        "board.get(b: Board<T>, key: text): T?",
        "Read a key from the board, returning null if absent.",
    ),
    std_m(
        "put",
        "board.put(mut b: Board<T>, key: text, val: T): void",
        "Write a key-value entry into the board.",
    ),
    std_m(
        "get_or_make",
        "board.get_or_make(mut b: Board<T>, key: text, make: fn(): T): T",
        "Single-flight read or compute-and-store for a key.",
    ),
    std_m(
        "delete",
        "board.delete(mut b: Board<T>, key: text): bool",
        "Delete a key from the board.",
    ),
    std_m(
        "keys",
        "board.keys(b: Board<T>): text[]",
        "Return all keys currently in the board.",
    ),
    std_m(
        "len",
        "board.len(b: Board<T>): int",
        "Return the number of entries in the board.",
    ),
    std_m("Board", "Board<T>", "MVCC key-value board type."),
];

const JSON_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "parse",
        "json.parse(s: text): Data or ValidationError",
        "Validate JSON text as opaque Data for schema conversion with 'as T'.",
    ),
    std_m(
        "decode",
        "json.decode(s: text): any or ValidationError",
        "Decode dynamic JSON text into PRPL records, lists, numbers, booleans, text, or null.",
    ),
    std_m(
        "format",
        "json.format(val: T): text",
        "Format a PRPL value as canonical JSON text.",
    ),
];

const DATA_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "parse",
        "data.parse(input: text, format: text): Data or ValidationError",
        "Decode CSV, PSV, TSV, JSONL, JSON, or YAML for schema validation.",
    ),
    std_m(
        "format",
        "data.format(value: T, format: text): text or ValidationError",
        "Serialize a data value for writing to a file.",
    ),
];

const CSV_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "parse",
        "csv.parse(s: text): record[]",
        "Parse CSV text with header row into records.",
    ),
    std_m(
        "write",
        "csv.write(rows: record[]): text",
        "Format a list of records as canonical CSV text.",
    ),
];

const TEXT_MOD_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "upper",
        "text.upper(s: text): text",
        "Convert text to uppercase.",
    ),
    std_m(
        "lower",
        "text.lower(s: text): text",
        "Convert text to lowercase.",
    ),
    std_m(
        "trim",
        "text.trim(s: text): text",
        "Strip leading and trailing whitespace.",
    ),
    std_m(
        "split",
        "text.split(s: text, sep: text): text[]",
        "Split text by delimiter.",
    ),
    std_m(
        "byte_at",
        "text.byte_at(s: text, idx: int): int",
        "Read unsigned byte value (0..255) at O(1) byte offset.",
    ),
    std_m(
        "byte_len",
        "text.byte_len(s: text): int",
        "Return exact UTF-8 byte length in O(1).",
    ),
    std_m(
        "replace",
        "text.replace(s: text, from: text, to: text): text",
        "Replace all occurrences of a substring.",
    ),
    std_m(
        "contains",
        "text.contains(s: text, sub: text): bool",
        "True when text contains substring.",
    ),
    std_m(
        "starts_with",
        "text.starts_with(s: text, prefix: text): bool",
        "True when text starts with prefix.",
    ),
    std_m(
        "ends_with",
        "text.ends_with(s: text, suffix: text): bool",
        "True when text ends with suffix.",
    ),
    std_m(
        "slice",
        "text.slice(s: text, lo: int, hi: int): text",
        "Slice text by Unicode scalar index.",
    ),
    std_m(
        "join",
        "text.join(parts: text[], sep: text): text",
        "Join text list with separator.",
    ),
];

const STATS_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "mean",
        "stats.mean(xs: float[]): float",
        "Arithmetic mean using deterministic tree sum.",
    ),
    std_m(
        "median",
        "stats.median(xs: float[]): float",
        "Median value using total float ordering.",
    ),
    std_m(
        "variance",
        "stats.variance(xs: float[]): float",
        "Population variance.",
    ),
    std_m(
        "stddev",
        "stats.stddev(xs: float[]): float",
        "Population standard deviation.",
    ),
];

const HTML_MEMBERS: &[StdMemberSpec] = &[std_m(
    "escape",
    "html.escape(s: text): text",
    "Escape HTML special characters (XSS sanitizer).",
)];

const BITS_MEMBERS: &[StdMemberSpec] = &[
    std_m("and", "bits.and(a: int, b: int): int", "Bitwise AND."),
    std_m("or", "bits.or(a: int, b: int): int", "Bitwise OR."),
    std_m("xor", "bits.xor(a: int, b: int): int", "Bitwise XOR."),
    std_m("not", "bits.not(a: int): int", "Bitwise NOT."),
    std_m(
        "shl",
        "bits.shl(a: int, n: int): int",
        "Logical shift left.",
    ),
    std_m(
        "shr",
        "bits.shr(a: int, n: int): int",
        "Logical shift right.",
    ),
    std_m(
        "rotl",
        "bits.rotl(a: int, n: int): int",
        "Rotate bits left.",
    ),
    std_m(
        "rotr",
        "bits.rotr(a: int, n: int): int",
        "Rotate bits right.",
    ),
    std_m("popcount", "bits.popcount(a: int): int", "Count set bits."),
    std_m("clz", "bits.clz(a: int): int", "Count leading zero bits."),
    std_m("ctz", "bits.ctz(a: int): int", "Count trailing zero bits."),
    std_m(
        "add_carry",
        "bits.add_carry(a: int, b: int): { value: int, carry: bool }",
        "Wrapping addition with carry flag.",
    ),
    std_m(
        "sub_borrow",
        "bits.sub_borrow(a: int, b: int): { value: int, borrow: bool }",
        "Wrapping subtraction with borrow flag.",
    ),
    std_m(
        "wrap_add",
        "bits.wrap_add(a: int, b: int): int",
        "Wrapping 64-bit integer addition.",
    ),
    std_m(
        "wrap_sub",
        "bits.wrap_sub(a: int, b: int): int",
        "Wrapping 64-bit integer subtraction.",
    ),
    std_m(
        "wrap_mul",
        "bits.wrap_mul(a: int, b: int): int",
        "Wrapping 64-bit integer multiplication.",
    ),
];

const HTTP_MEMBERS: &[StdMemberSpec] = &[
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
        "serve",
        "http.serve(addr: text, handler: fn(req: record): record, max_requests?: int): int or HttpError",
        "Start a synchronous POSIX HTTP/1.1 server on addr and dispatch each request to handler.",
    ),
    std_m(
        "serve_fixed",
        "http.serve_fixed(port: int, path: text, body: text): int or HttpError",
        "Serve one fixed GET route on Linux loopback with two native workers until stopped.",
    ),
    std_m("HttpError", "HttpError", "HTTP request error type."),
    std_m("Response", "Response", "HTTP response record type."),
];

const DB_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "query",
        "db.query(sql: text): record[] or DbError",
        "Execute a static SQL query.",
    ),
    std_m(
        "query_with",
        "db.query_with(sql: text, params: any[]): record[] or DbError",
        "Execute a parameterized SQL query (taint-safe).",
    ),
    std_m(
        "exec",
        "db.exec(sql: text): int or DbError",
        "Execute a SQL statement.",
    ),
    std_m("DbError", "DbError", "Database error type."),
];

const FS_MEMBERS: &[StdMemberSpec] = &[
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
        "fs.walk(root: text, glob: text, include_hidden: bool, no_ignore: bool): text[]",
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
        "safe_path",
        "fs.safe_path(base: text, rel: text): text or IoError",
        "Validate a relative path stays inside base (traversal sanitizer).",
    ),
];

const REGEX_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "is_match",
        "regex.is_match(pattern: text, text: text): bool",
        "Linear-time Thompson NFA match (zero ReDoS backtracking).",
    ),
    std_m(
        "is_match_i",
        "regex.is_match_i(pattern: text, text: text): bool",
        "Case-insensitive linear-time regex match.",
    ),
    std_m(
        "find_all",
        "regex.find_all(pattern: text, text: text): text[]",
        "Return all non-overlapping matches in text.",
    ),
    std_m(
        "search_file",
        "regex.search_file(pattern: text, path: text, opts: record): record",
        "Zero-copy streaming SIMD/NFA file search with bounded memory.",
    ),
    std_m(
        "search_files",
        "regex.search_files(pattern: text, paths: text[], opts: record): record",
        "Parallel multi-threaded SIMD/NFA search across multiple files in deterministic order.",
    ),
];

const OS_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "env",
        "os.env(key: text): text?",
        "Read an environment variable.",
    ),
    std_m("args", "os.args(): text[]", "Read CLI arguments."),
];

const GPU_MEMBERS: &[StdMemberSpec] = &[std_m(
    "run",
    "gpu.run(kernel, count: int, ...args): void",
    "Dispatch a pure @gpu kernel over count threads.",
)];

const TESTING_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "snapshot",
        "testing.snapshot(name: text, val: T): void",
        "Assert value matches recorded snapshot.",
    ),
    std_m(
        "tempdir",
        "testing.tempdir(): text",
        "Create an isolated temporary directory for this test.",
    ),
    std_m(
        "run",
        "testing.run(cmd: text, args?: text[]): { code: int, stdout: text, stderr: text }",
        "Run a subprocess in an @e2e test.",
    ),
    std_m(
        "mock",
        "testing.mock(target: text, response: T): void",
        "Register a deterministic mock response for unit tests.",
    ),
    std_m(
        "mock_down",
        "testing.mock_down(target: text): void",
        "Simulate a network outage for a target in tests.",
    ),
];

const PROBE_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "steps",
        "probe.steps(): int",
        "Exact executed steps counter.",
    ),
    std_m(
        "bytes",
        "probe.bytes(): int",
        "Exact allocated bytes counter.",
    ),
];

const META_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "version",
        "meta.version(): text",
        "Current PRPL version string.",
    ),
    std_m("author", "meta.author(): text", "Language author name."),
    std_m(
        "about",
        "meta.about(): text",
        "Language attribution and summary.",
    ),
    std_m(
        "license",
        "meta.license(): text",
        "SPDX license identifier.",
    ),
    std_m(
        "git_rev",
        "meta.git_rev(): text",
        "Build git revision identifier.",
    ),
    std_m(
        "lock_sha256",
        "meta.lock_sha256(): text",
        "Embedded prpl.lock SHA-256 digest.",
    ),
];

const LOG_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "debug",
        "log.debug(msg: text, fields?: record): text",
        "Emit a Pino-style level-20 structured JSON debug log line.",
    ),
    std_m(
        "info",
        "log.info(msg: text, fields?: record): text",
        "Emit a Pino-style level-30 structured JSON info log line.",
    ),
    std_m(
        "warn",
        "log.warn(msg: text, fields?: record): text",
        "Emit a Pino-style level-40 structured JSON warning log line.",
    ),
    std_m(
        "error",
        "log.error(msg: text, fields?: record): text",
        "Emit a Pino-style level-50 structured JSON error log line.",
    ),
    std_m(
        "child",
        "log.child(bindings: record): record",
        "Create a child logger bindings record merged into future log entries.",
    ),
    std_m(
        "set_level",
        "log.set_level(level: text): void",
        "Set minimum active log level (debug, info, warn, error, silent).",
    ),
];

/// Return the canonical members of a `std/*` module by short name (e.g. `"mem"`, `"board"`, `"queue"`).
pub fn std_module_members(short_name: &str) -> &'static [StdMemberSpec] {
    match short_name {
        "mem" => MEM_MEMBERS,
        "queue" => QUEUE_MEMBERS,
        "board" => BOARD_MEMBERS,
        "json" => JSON_MEMBERS,
        "csv" => CSV_MEMBERS,
        "data" => DATA_MEMBERS,
        "text" => TEXT_MOD_MEMBERS,
        "stats" => STATS_MEMBERS,
        "html" => HTML_MEMBERS,
        "bits" => BITS_MEMBERS,
        "http" => HTTP_MEMBERS,
        "db" => DB_MEMBERS,
        "fs" => FS_MEMBERS,
        "regex" => REGEX_MEMBERS,
        "os" => OS_MEMBERS,
        "gpu" => GPU_MEMBERS,
        "testing" => TESTING_MEMBERS,
        "probe" => PROBE_MEMBERS,
        "meta" => META_MEMBERS,
        "log" => LOG_MEMBERS,
        _ => &[],
    }
}

/// True when `std/{short_name}` defines `member` in the canonical catalog.
pub fn std_module_has_member(short_name: &str, member: &str) -> bool {
    std_module_members(short_name)
        .iter()
        .any(|m| m.name == member)
}

const LIST_TYPE_MEMBERS: &[TypeMemberSpec] = &[
    prop("len", "int", "Number of elements."),
    prop("is_empty", "bool", "True when empty."),
    prop("first", "T?", "First element or null."),
    prop("last", "T?", "Last element or null."),
    meth("get", "fn(index: int): T?", "Safe signed index lookup."),
    meth("slice", "fn(lo: int, hi?: int): T[]", "Sub-list slice."),
    meth("map", "fn(f: fn(T): U): U[]", "Transform every element."),
    meth(
        "filter",
        "fn(pred: fn(T): bool): T[]",
        "Keep matching elements.",
    ),
    meth(
        "reduce",
        "fn(init: U, f: fn(U, T): U): U",
        "Reduce to one value.",
    ),
    meth(
        "find",
        "fn(pred: fn(T): bool): T?",
        "First matching element or null.",
    ),
    meth(
        "some",
        "fn(pred: fn(T): bool): bool",
        "True if any element matches.",
    ),
    meth(
        "every",
        "fn(pred: fn(T): bool): bool",
        "True if all elements match.",
    ),
    meth(
        "contains",
        "fn(item: T): bool",
        "True when list contains item.",
    ),
    meth("index_of", "fn(item: T): int", "Index of item or -1."),
    meth("take", "fn(n: int): T[]", "First n elements."),
    meth("drop", "fn(n: int): T[]", "Elements after first n."),
    meth(
        "chunk",
        "fn(size: int): T[][]",
        "Split into fixed-size chunks.",
    ),
    meth("reverse", "fn(): T[]", "Reversed copy."),
    meth("sort", "fn(): T[]", "Sorted copy (total float order)."),
    meth("unique", "fn(): T[]", "Deduplicated copy."),
    meth("flatten", "fn(): U[]", "Flatten one level."),
    meth(
        "push",
        "fn(item: T): T[]",
        "Return copy with item appended.",
    ),
    meth("concat", "fn(other: T[]): T[]", "Concatenate two lists."),
    meth("join", "fn(sep: text): text", "Join elements into text."),
    meth("sum", "fn(): int | float", "Sum numeric elements."),
    meth("min", "fn(): T?", "Smallest element or null."),
    meth("max", "fn(): T?", "Largest element or null."),
    meth(
        "enumerate",
        "fn(): { index: int, value: T }[]",
        "Pair each element with its index.",
    ),
    meth(
        "zip",
        "fn(other: U[]): any[]",
        "Pair elements with another list.",
    ),
];

const TEXT_TYPE_MEMBERS: &[TypeMemberSpec] = &[
    prop("len", "int", "Unicode scalar length."),
    prop("byte_len", "int", "UTF-8 byte length."),
    prop("is_empty", "bool", "True when empty."),
    meth("chars", "fn(): text[]", "Unicode scalar characters."),
    meth("lines", "fn(): text[]", "Lines split on line breaks."),
    meth(
        "chunks",
        "fn(n: int): text[]",
        "Split into chunks of n Unicode scalars.",
    ),
    meth("upper", "fn(): text", "Uppercase copy."),
    meth("lower", "fn(): text", "Lowercase copy."),
    meth("trim", "fn(): text", "Trim whitespace."),
    meth("split", "fn(sep: text): text[]", "Split on delimiter."),
    meth(
        "replace",
        "fn(from: text, to: text): text",
        "Replace all occurrences.",
    ),
    meth(
        "contains",
        "fn(sub: text): bool",
        "True when substring is present.",
    ),
    meth(
        "starts_with",
        "fn(prefix: text): bool",
        "True when text starts with prefix.",
    ),
    meth(
        "ends_with",
        "fn(suffix: text): bool",
        "True when text ends with suffix.",
    ),
    meth(
        "slice",
        "fn(lo: int, hi?: int): text",
        "Sub-text by scalar index.",
    ),
    meth("repeat", "fn(n: int): text", "Repeat text n times."),
    meth("reverse", "fn(): text", "Reverse Unicode scalars."),
];

const INT_TYPE_MEMBERS: &[TypeMemberSpec] = &[
    prop("abs", "int", "Absolute value."),
    prop("is_even", "bool", "True when divisible by 2."),
    prop("is_odd", "bool", "True when not divisible by 2."),
    prop("sign", "int", "-1, 0, or 1."),
    meth("min", "fn(other: int): int", "Smaller of two ints."),
    meth("max", "fn(other: int): int", "Larger of two ints."),
    meth("clamp", "fn(lo: int, hi: int): int", "Clamp into [lo, hi]."),
    meth("to_float", "fn(): float", "Convert explicitly to float."),
    meth("to_text", "fn(): text", "Format as text."),
];

const FLOAT_TYPE_MEMBERS: &[TypeMemberSpec] = &[
    prop("abs", "float", "Absolute value."),
    prop("floor", "int", "Floor to int."),
    prop("ceil", "int", "Ceil to int."),
    prop("round", "int", "Round to nearest int."),
    prop("is_finite", "bool", "True when finite."),
    prop("is_nan", "bool", "True when NaN."),
    meth("sqrt", "fn(): float", "Square root."),
    meth(
        "clamp",
        "fn(lo: float, hi: float): float",
        "Clamp into [lo, hi].",
    ),
    meth("to_int", "fn(): int", "Truncate explicitly to int."),
    meth("to_text", "fn(): text", "Format as text."),
];

const BOOL_TYPE_MEMBERS: &[TypeMemberSpec] = &[
    meth("to_int", "fn(): int", "Convert true->1, false->0."),
    meth("to_text", "fn(): text", "Format as \"true\" or \"false\"."),
];

const RECORD_TYPE_MEMBERS: &[TypeMemberSpec] = &[
    prop("keys", "text[]", "Ordered record field names."),
    prop("values", "any[]", "Ordered record field values."),
    prop("len", "int", "Number of fields."),
    meth(
        "entries",
        "fn(): { key: text, value: any }[]",
        "List of { key, value } entries.",
    ),
    meth("has", "fn(key: text): bool", "True when field exists."),
    meth(
        "get",
        "fn(key: text, default?: any): any",
        "Field value or default.",
    ),
    meth(
        "merge",
        "fn(other: record): record",
        "Merged copy with overrides.",
    ),
];

/// Canonical Day-1 properties and methods for core PRPL types (pruned of redundant synonyms).
pub fn core_type_members(ty: &str) -> &'static [TypeMemberSpec] {
    match ty {
        "list" => LIST_TYPE_MEMBERS,
        "text" => TEXT_TYPE_MEMBERS,
        "int" => INT_TYPE_MEMBERS,
        "float" => FLOAT_TYPE_MEMBERS,
        "bool" => BOOL_TYPE_MEMBERS,
        "record" => RECORD_TYPE_MEMBERS,
        _ => &[],
    }
}
