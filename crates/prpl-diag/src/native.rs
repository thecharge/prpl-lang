//! Messages shared by Rust and generated C runtime checks.

macro_rules! runtime_messages {
    ($header:ident; $($name:ident => $text:literal),+ $(,)?) => {
        $(
            #[doc = concat!("Runtime diagnostic for `", stringify!($name), "`.")]
            pub const $name: &str = $text;
        )+

        /// Embed these messages in native programs without a Rust runtime dependency.
        pub const $header: &str = concat!($( "#define PRPL_MSG_", stringify!($name), " ", stringify!($text), "\n", )+);
    };
}

runtime_messages! {
    C_HEADER;
    BOARD_STORAGE_POLICY => "board.open expects a name or an options record with storage set to exclusive, cow or dedup",
    JSONL_REQUIRES_A_LIST => "JSONL requires a list",
    CANNOT_INITIALIZE_YAML_PARSER => "cannot initialize YAML parser",
    DOCUMENT_EXPANSION_LIMIT_REACHED => "document expansion limit reached",
    DUPLICATE_YAML_FIELD => "duplicate YAML field",
    DUPLICATE_COLUMN_NAME => "duplicate column name",
    EMBEDDED_NUL_IN_FIELD_NAME => "embedded NUL in field name",
    EMBEDDED_NUL_IN_SCALAR => "embedded NUL in scalar",
    EMPTY_COLUMN_NAME => "empty column name",
    EXPECTED_A_FINITE_SCALAR_RECORD_OR_LIST => "expected a finite scalar, record or list",
    EXPECTED_A_HEADER => "expected a header",
    EXPECTED_A_LIST_OF_RECORDS => "expected a list of records",
    EXPECTED_A_SCALAR_CELL => "expected a scalar cell",
    EXPECTED_A_SCALAR_FIELD_NAME => "expected a scalar field name",
    EXPECTED_A_VALUE_AND_A_FORMAT_NAME => "expected a value and a format name",
    EXPECTED_INPUT_TEXT => "expected input text",
    EXPECTED_LIST => "expected list",
    EXPECTED_NONEMPTY_RECORDS => "expected nonempty records",
    EXPECTED_ONE_YAML_DOCUMENT => "expected one YAML document",
    EXPECTED_RECORD => "expected record",
    INCONSISTENT_COLUMNS => "inconsistent columns",
    INVALID_YAML_DOCUMENT => "invalid YAML document",
    INVALID_YAML_NODE => "invalid YAML node",
    INVALID_QUOTED_FIELD => "invalid quoted field",
    INVALID_TRAILING_YAML => "invalid trailing YAML",
    MISSING_COLUMN => "missing column",
    MISSING_COLUMNS => "missing columns",
    BELOW_LOWER_LIMIT => "below lower limit",
    ABOVE_UPPER_LIMIT => "above upper limit",
    TEXT_TOO_SHORT => "text too short",
    TEXT_TOO_LONG => "text too long",
    MISSING_REQUIRED_FIELD => "missing required field",
    NO_MATCHING_UNION_MEMBER => "no matching union member",
    TOO_MANY_COLUMNS => "too many columns",
    UNKNOWN_DATA_FORMAT => "unknown data format",
    FAULT_LINE => "%s: %s (line %d)\n",
    INVALID_LISTEN_ADDRESS => "Invalid --listen address: %s\n",
    UNRESOLVED_LISTEN_ADDRESS => "Cannot resolve listen address: %s\n",
    LISTEN_BIND_FAILED => "Cannot bind/listen on %s\n",
    STAGE_RECV => "stage tcp recv failed",
    STAGE_BODY => "stage tcp recv body failed",
    STAGE_PAYLOAD_LIMIT => "stage payload exceeds 8 MiB limit",
    STAGE_SEND => "stage tcp send failed",
    STAGE_NO_ADDRESS => "missing stage addr",
    STAGE_CONNECT => "stage tcp connect failed",
    STAGE_UNAUTHORIZED => "unauthorized stage token",
    STAGE_DOWN => "stage is down",
    STAGE_FAILED => "stage failed",
    STAGE_LISTENING => "prpl stage '%s' listening on %s\n",
    ASSERT_FAILED_PREFIX => "assert failed: ",
    GPU_KERNEL_EXPECTED => "gpu.run expects a @gpu kernel function",
    GPU_COUNT_REQUIRED => "gpu.run requires a count argument",
    GPU_COUNT_INVALID => "gpu.run count must be a non-negative int",
    ALLOCATION_SIZE_OVERFLOW => "allocation size overflow",
    CANNOT_CREATE_TEMP_DIRECTORY => "cannot create temp directory",
    CANNOT_FINISH_WRITING_FILE => "cannot finish writing file",
    CANNOT_READ_FILE => "cannot read file",
    INVALID_WRITE_MODE => "expected atomic, atomic_lines with file paths, or remove with empty text",
    CANNOT_WRITE_FILE => "cannot write file",
    DIVISION_BY_ZERO => "division by zero",
    EXPECTED_ARRAY_END => "expected ']'",
    EXPECTED_BOOL => "expected bool",
    EXPECTED_COLON => "expected ':'",
    INVALID_FLOAT => "invalid float",
    EXPECTED_FLOAT => "expected float",
    EXPECTED_UINT64 => "expected uint64",
    INVALID_BYTE_VECTORS => "expected equal-length integer vectors with values from -128 to 127",
    EXPECTED_INT => "expected int",
    EXPECTED_JSON_OBJECT => "expected json object",
    EXPECTED_JSON_TEXT => "expected json text",
    EXPECTED_NULL => "expected null",
    EXPECTED_OBJECT_END => "expected '}'",
    FAILED_TO_BIND_LISTEN_ON_ADDRESS => "failed to bind/listen on address",
    FAILED_TO_RESOLVE_BIND_ADDRESS => "failed to resolve bind address",
    FILESYSTEM_CAPABILITY_DISABLED_IN_WASI => "filesystem capability disabled in WASI",
    FIXED_LISTENER_FAILED => "invalid fixed response or loopback listener failed",
    HOST_TOO_LONG => "host too long",
    HTTP_ADDRESS_FORMAT => "http.serve address must be host:port",
    HTTP_SERVE_IS_UNAVAILABLE_ON_THIS_TARGET => "http.serve is unavailable on this target",
    DISPATCH_LIMIT => "worker dispatch depth or retry limit exceeded",
    HTTP_MAINTENANCE_FAILED => "HTTP maintenance failed or did not return a boolean",
    HTTP_INVALID_LIMITS => "invalid HTTP body limit, chunk size or JSON mode",
    HTTP_SERVE_REQUIRES_A_HANDLER_FUNCTION => "http.serve requires a handler function",
    INDEX_MUST_BE_INT => "index must be int",
    INT_OUT_OF_RANGE => "int out of range",
    INVALID_JSON => "invalid json",
    INVALID_ENCODING => "invalid base64 or hex encoding",
    INVALID_JSON_DOCUMENT => "invalid JSON",
    INVALID_JSON_KEY => "invalid json key",
    INVALID_JSON_OBJECT_KEY => "invalid JSON key",
    INVALID_JSON_STRING => "invalid json string",
    INVALID_JSON_VALUE => "invalid json value",
    INDEX_AND_LENGTH => "index %lld out of bounds for length %lld",
    INDEX_OUT_OF_BOUNDS => "index out of bounds",
    NEGATIVE_INTEGER_EXPONENT => "negative integer exponent",
    INVALID_NUMBER => "invalid number",
    JSON_NESTING_DEPTH_EXCEEDED => "json nesting depth exceeded",
    CAP_ORDERED => "PRPL cap uses ordered execution because independent scalar results could not be proven",
    CAP_TARGET => "PRPL cap uses ordered execution on this target without native threads",
    LIST_CAPACITY_OVERFLOW => "list capacity overflow",
    MATMUL_EXPECTED_MATRIX => "expected 2D matrix",
    MATMUL_SHAPE => "matmul shape mismatch: (%lld, %lld) vs (%lld, %lld)",
    MATMUL_EXPECTS_2D_MATRICES => "matmul expects two 2D arrays",
    MATMUL_INNER_DIMENSION_MISMATCH => "matmul inner dimension mismatch",
    MATMUL_JAGGED_LEFT_MATRIX => "matmul jagged left matrix",
    MATMUL_JAGGED_RIGHT_MATRIX => "matmul jagged right matrix",
    MEAN_OF_EMPTY_LIST => "mean of empty list",
    MEMORY_FULL => "memory is full: %lld more bytes were needed, and the limit is %lld",
    MEMORY_BUDGET_EXCEEDED_OUTSIDE_MEM_LIMIT => "memory budget exceeded outside mem.limit",
    MISSING_FILE_PATH => "missing file path",
    UNSAFE_RELATIVE_PATH => "expected a relative path without parent components",
    UNIMPLEMENTED_ERROR => "UnimplementedError",
    HTTP_CLIENT_UNAVAILABLE => "HTTP GET requires a client transport or an explicit test mock",
    DB_DRIVER_UNAVAILABLE => "No database driver is configured",
    CHECKPOINT_ERROR => "CheckpointError",
    CHECKPOINT_FAILED => "Cannot persist checkpoint atomically",
    CHECKPOINT_UNSAFE => "Checkpoint state contains sensitive fields or exceeds the nesting limit",
    MOCK_DOWN => "mock down",
    NOT_A_VALID_FLOAT => "not a valid float",
    NUMBER_OUT_OF_RANGE => "number out of range",
    OUT_OF_MEMORY => "out of memory",
    RECORD_CAPACITY_OVERFLOW => "record capacity overflow",
    RING_CAPACITY_MUST_BE_POSITIVE => "ring capacity must be positive",
    RING_CAPACITY_OVERFLOW => "ring capacity overflow",
    SERVE_FIXED_ARGUMENTS => "serve_fixed requires port, path and text body",
    SERVE_FIXED_REQUIRES_NATIVE_LINUX => "serve_fixed requires native Linux",
    SHAPE_MISMATCH => "shape mismatch",
    SLAB_CAPACITY_EXCEEDED => "slab capacity exceeded",
    SLAB_OUT_OF_MEMORY => "slab out of memory",
    SLICE_STEP_CANNOT_BE_ZERO => "slice step cannot be zero",
    READ_ONLY_WRITE => "read-only HTTP route cannot mutate shared state",
    SNAPSHOT_MISMATCH => "snapshot mismatch",
    STREAMING_FILE_IO_UNAVAILABLE_ON_THIS_TARGET => "streaming file IO unavailable on this target",
    STRING_BUFFER_OVERFLOW => "string buffer overflow",
    DECIMAL_DIV_ZERO => "decimal division by zero",
    CRYPTO_AUTH_FAILED => "authenticated decryption failed (invalid tag or tampered data)",
    DB_CONNECT_FAILED => "database socket connection failed",
    DB_PROTOCOL_ERROR => "database wire protocol error",
    DB_QUERY_FAILED => "database query execution failed",
    INVALID_CRYPTO_KEY => "expected 32-byte (64-hex-char) encryption key",
    INVALID_CRYPTO_LEN => "invalid cryptographic output length",
    INVALID_CRYPTO_NONCE => "expected 12-byte (24-hex-char) encryption nonce",
    INVALID_COUNTRY_CODE => "invalid ISO 3166-1 country code",
    INVALID_CURRENCY => "invalid ISO 4217 currency code",
    INVALID_DECIMAL => "invalid decimal number",
    INVALID_E164 => "invalid ITU-T E.164 phone number",
    INVALID_EMAIL => "invalid RFC 5322 email address",
    INVALID_HEX_STRING => "invalid hexadecimal byte string",
    INVALID_IBAN => "invalid ISO 13616 IBAN",
    INVALID_IP_ADDR => "invalid IP address",
    INVALID_ISO8601_DATE => "invalid ISO 8601 date",
    INVALID_RFC3339_TIMESTAMP => "invalid RFC 3339 timestamp",
    INVALID_SEMVER => "invalid SemVer 2.0.0 version",
    INVALID_URL => "invalid RFC 3986 URL",
    INVALID_UUID => "invalid RFC 9562 UUID",
    TRAILING_JSON => "trailing JSON",
    UNSUPPORTED_HTTP_METHOD => "unsupported http method",
    UNTERMINATED_JSON_ARRAY => "unterminated json array",
    UNTERMINATED_JSON_KEY => "unterminated json key",
    UNTERMINATED_JSON_OBJECT => "unterminated json object",
    WHOLE_NUMBER_OVERFLOW => "whole-number overflow",
}

runtime_messages! {
    SANDBOX_HEADER;
    SANDBOX_PRIVILEGES => "F009: sandbox failed to set NO_NEW_PRIVS\n",
    SANDBOX_LANDLOCK => "F009: Landlock LSM enforcement failed\n",
    SANDBOX_SECCOMP => "F009: seccomp-bpf enforcement failed (errno=%d)\n",
}

/// Embedded targets provide no worker threads.
pub const EMBEDDED_PARALLEL_LOOP: &str =
    "embedded target forbids parallel 'cap' loops (no threads)";
/// Embedded targets provide no filesystem.
pub const EMBEDDED_LOAD_CSV: &str = "embedded target forbids filesystem CSV loading";

/// Describe a distributed stage in a freestanding program.
pub fn embedded_stage(function: &str) -> String {
    format!("embedded target forbids distributed @stage on function '{function}'")
}

/// Describe a call that requires a host operating system.
pub fn embedded_os_builtin(callee: &str) -> String {
    format!("embedded target forbids OS builtin '{callee}'")
}

/// Describe a module method that requires a host operating system.
pub fn embedded_hosted_module(module: &str, method: &str) -> String {
    format!("embedded target forbids hosted module '{module}.{method}'")
}
