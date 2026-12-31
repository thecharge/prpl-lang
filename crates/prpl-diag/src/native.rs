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
    REGEX_INVALID => "invalid regular expression or pattern limit exceeded",
    WORKER_BUDGET => "workers cap=%lld allowance=%lld active=%lld queue=shared\n",
    WORKER_CPU => "cpu id=%d socket=%d core=%d node=%d l3=%d\n",
    WORKER_START => "worker id=%zu cpu=%d\n",
    BPE_VOCAB => "model.vocab",
    BPE_MERGES => "model.merges",
    BPE_TYPE => "model.type",
    BPE_FILE => "file",
    BPE_MODEL => "model",
    BPE_HANDLES => "handles",
    BPE_IDS => "decode.ids",
    BPE_TEXT => "decode.text",
    BPE_NORMALIZER => "normalizer",
    BPE_PRE => "pre_tokenizer",
    BPE_STAGES => "pre_tokenizer.pretokenizers",
    BPE_POST => "post_processor",
    BPE_DECODER => "decoder",
    BPE_SPECIAL => "added_tokens",
    BPE_PADDING => "padding",
    BPE_TRUNCATE => "truncation",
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
    EXPECTED_TEST_INPUT => "missing generated test input",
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
    GPU_KERNEL_EXPECTED => "gpu.run expects a @gpu kernel function",
    GPU_COUNT_REQUIRED => "gpu.run requires a count argument",
    GPU_COUNT_INVALID => "gpu.run count must be a non-negative int",
    GPU_NO_PROVIDER => "no device runtime linked",
    GPU_EXPLICIT_ONLY => "device dispatch requires an explicit provider",
    GPU_EXPLICIT_UNAVAILABLE => "requested GPU provider is unavailable in this runtime",
    GPU_TRANSFER => "GPU transfer or launch failed. No device output was committed.",
    GPU_BUFFERS => "GPU dispatch requires separate float arrays large enough for the requested count.",
    GPU_DRIVER => "requested GPU provider is unavailable. Check the driver version and device architecture.",
    GPU_INVALID_PROVIDER => "unknown GPU provider. Use auto, cpu, cuda, hip, vulkan or webgpu",
    ALLOCATION_SIZE_OVERFLOW => "allocation size overflow",
    CANNOT_CREATE_TEMP_DIRECTORY => "cannot create temp directory",
    CANNOT_FINISH_WRITING_FILE => "cannot finish writing file",
    CANNOT_READ_FILE => "cannot read file",
    RECORD_TOO_LONG => "read_chunks record exceeds 4 MiB at byte",
    INVALID_WRITE_MODE => "expected atomic, atomic_lines with file paths, or remove with empty text",
    CANNOT_WRITE_FILE => "cannot write file",
    DIVISION_BY_ZERO => "division by zero",
    SHIFT_COUNT_8 => "shift count must be between 0 and 7",
    SHIFT_COUNT_16 => "shift count must be between 0 and 15",
    SHIFT_COUNT_32 => "shift count must be between 0 and 31",
    SHIFT_COUNT => "shift count must be between 0 and 63",
    SHIFT_COUNT_128 => "shift count must be between 0 and 127",
    SHIFT_COUNT_256 => "shift count must be between 0 and 255",
    SHIFT_COUNT_512 => "shift count must be between 0 and 511",
    EXPECTED_ARRAY_END => "expected ']'",
    EXPECTED_BOOL => "expected bool",
    EXPECTED_COLON => "expected ':'",
    INVALID_FLOAT => "invalid float",
    EXPECTED_FLOAT => "expected float",
    EXPECTED_UINT64 => "expected uint64",
    INVALID_BYTE_VECTORS => "expected equal-length integer vectors with values from -128 to 127",
    EXPECTED_INT => "expected int",
    MATH_OPERAND => "expected scalar math operands with compatible units",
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
    HTTP_TLS_LISTENER => "TLS listener unavailable. Check the address, certificate, key and OpenSSL provider",
    HTTP_INVALID_LIMITS => "invalid HTTP server options. Check body and chunk limits, JSON mode and drain_notice_ms (0 to 1000)",
    HTTP_SERVE_REQUIRES_A_HANDLER_FUNCTION => "http.serve requires a handler function",
    INDEX_MUST_BE_INT => "index must be int",
    INDEX_MUST_BE_TEXT => "record index must be text",
    INVALID_RECORD_FIELD => "invalid value for record field",
    EXPECTED_LITERAL => "expected the declared literal value",
    INT_OUT_OF_RANGE => "int out of range",
    RANGE_DEPTH => "value nesting exceeds the range check limit",
    CALL_DEPTH_EXCEEDED => "call depth limit exceeded",
    INVALID_LOG_LEVEL => "invalid log level",
    TYPED_VALUE => "value does not match the declared type",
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
    REDUCTION_INPUTS => "expected numbers with matching physical units in reduction",
    SHAPE_MISMATCH => "shape mismatch",
    UNSUPPORTED_OPERANDS => "unsupported operand types for binary operator",
    ARRAY_LENGTH_MISMATCH => "array shape mismatch: %lld vs %lld",
    FFT_INPUT => "use 1 to 1048576 finite samples, matching FFT channels and real DC and Nyquist endpoints",
    FFT_RANGE => "Fourier transform produced a nonfinite result",
    SIGNAL_INPUT => "use finite float samples and a full, same or valid interval within the signal work limit",
    SIGNAL_SECTIONS => "use one row of six coefficients with a0 equal to one and two finite delays per filter section",
    SIGNAL_RANGE => "signal operation produced a nonfinite result",
    SAMPLE_INPUT => "use 2 to 1048576 finite floats per list, matching lengths for paired samples or one finite normal argument",
    CURVE_INPUT => "use 2 to 1048576 increasing finite positions and matching finite values with at most 1048576 finite queries",
    OPTIMIZE_INPUT => "check finite inputs, bounds, 1 to 32 parameters, tolerance from 1e-12 to 0.1 and limit from 1 to 1024",
    OPTIMIZE_BRACKET => "choose ordered endpoints with opposite function signs or an endpoint root",
    OPTIMIZE_VALUE => "check finite arithmetic and callback outputs with consistent dimensions and at most 256 residuals",
    OPTIMIZE_LIMIT => "optimizer stopped before convergence, check the starting point, gradient and iteration limit",
    INTEGRATE_INPUT => "use finite bounds and initial value, tolerance from 1e-14 up to but excluding 1, and a limit of 1 to 4096",
    INTEGRATE_RANGE => "integration needs a finite float from the callback and finite intermediate arithmetic",
    INTEGRATE_LIMIT => "integration exhausted its limit or cannot subdivide at this precision",
    GRID_INPUT => "use nonempty rectangular rows of finite numbers within the grid size limits",
    PLOT_SCENE => "use a valid figure, panel index and drawing layer within the plot limits",
    PLOT_SCALE => "use distinct finite scale endpoints and positive logarithmic data",
    PLOT_DATA => "match plot values, labels and #rrggbb colors and supply finite coordinates",
    SPATIAL_SIZE => "match point dimensions up to 256 and stay within the distance work and result limits",
    SPATIAL_RANGE => "Euclidean distance exceeds the finite range",
    IMAGE_MODE => "choose reflect, mirror, nearest, wrap or constant with sigma from 0 to 64 within the filter work limit",
    IMAGE_CONNECTIVITY => "use connectivity 4 or 8",
    IMAGE_RANGE => "image filtering exceeded the finite range",
    SPARSE_INPUT => "check dimensions, finite data, row offsets and sorted unique column indices within the sparse size limit",
    SPARSE_CONTROL => "use 0 < rtol < 1 and 1 to 65536 iterations within the sparse work limit",
    SPARSE_BREAKDOWN => "conjugate gradients need a symmetric positive definite matrix with a positive diagonal",
    SPARSE_CONVERGENCE => "conjugate gradients reached the iteration limit before meeting the residual bound",
    SPARSE_RANGE => "sparse arithmetic exceeded the finite range",
    CURVE_DOMAIN => "query positions must lie between the first and last knots",
    CURVE_RANGE => "interpolation exceeded the finite range, rescale the knots",
    SAMPLE_CONSTANT => "the requested statistic needs variation in the samples",
    SAMPLE_RANGE => "the requested statistic exceeds the finite range",
    SAMPLE_CONVERGENCE => "the probability calculation did not converge within 256 steps",
    LINEAR_INPUT => "use finite float entries, matching dimensions and a matrix within the dense work limit",
    LINEAR_SINGULAR => "the matrix is singular, use an independent equation for each unknown",
    LINEAR_POSITIVE => "Cholesky needs a symmetric positive definite matrix",
    LINEAR_SYMMETRY => "eigh needs a symmetric matrix with matching triangles",
    LINEAR_CONVERGENCE => "Jacobi iteration did not converge within 64 sweeps",
    LINEAR_RANGE => "matrix arithmetic exceeded the finite range",
    FRAME_PARQUET => "expected flat Parquet with plain uncompressed v1 data pages and distinct column names",
    FRAME_PARQUET_LIMIT => "split the Parquet input into at most 64 MiB and 4194304 selected cells",
    FRAME_CAST => "cannot convert column",
    FRAME_ROW => "at row",
    FRAME_CSV => "check CSV header, row widths, quotes and values against the declared column types",
    FRAME_FIXED => "use a single ASCII separator other than a digit, minus, dot or newline and 0 to 18 decimal places",
    FRAME_MARKER => "use a nonempty CSV null marker without delimiters, quotes, line breaks or collisions with present values",
    FRAME_SCHEMA => "frame needs distinct column names, matching lengths, declared types and valid bitmaps",
    FRAME_LABEL => "expected an existing unambiguous frame label and no conflicting names",
    FRAME_MASK => "expected one non-null boolean per row, fill missing mask values first",
    ARRAY_OVERLAP => "array write positions may overlap",
    ARRAY_BOUNDS => "array view exceeds its storage or uses invalid byte strides",
    ARRAY_ELEMENTS => "expected a homogeneous integer or floating-point array",
    ARRAY_WINDOW => "sample start and count must describe a nonnegative signed index range",
    ARRAY_NPY => "expected numeric NPY 1.0 bytes in row order with matching shape and payload size",
    ARRAY_QUANTIZATION => "SQ8 needs finite bounds with positive finite width and scale",
    ARRAY_PROBABILITY => "quantile needs a finite fraction between zero and one",
    ARRAY_PARAMETERS => "invalid array parameters: check step, finite endpoints, count and grid order (xy or ij)",
    ARRAY_EMPTY => "cannot reduce an empty array axis",
    ARRAY_CORRECTION => "variance correction must be nonnegative and smaller than the axis length",
    ARRAY_RANGE => "array element cannot be represented exactly in the requested dtype",
    ALGO_INDEX_OUT_OF_RANGE => "sort or search index or count is out of range",
    ALGO_INVALID_ARGUMENT => "std/sort or std/search received an invalid argument",
    SLAB_CAPACITY_EXCEEDED => "slab capacity exceeded",
    SLAB_OUT_OF_MEMORY => "slab out of memory",
    SLICE_STEP_CANNOT_BE_ZERO => "slice step cannot be zero",
    READ_ONLY_WRITE => "read-only HTTP route cannot mutate shared state",
    SNAPSHOT_MISMATCH => "snapshot mismatch",
    TEST_PROGRAM_IO => "cannot exchange program input and output with the test runner",
    TEST_PROGRAM_OUTSIDE => "testing.run requires an end-to-end test",
    SNAPSHOT_IO => "cannot exchange snapshot data with the test runner",
    COVERAGE_IO => "cannot send statement coverage to the test runner",
    UNIT_HTTP_GET => "E043: the unit test \"%s\" uses the network (http.get %s) without testing.mock. Mark it @integration or @e2e, or use testing.mock.",
    UNIT_HTTP => "E043: use testing.mock before a network request in a unit test",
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
    INVALID_BIC => "expected an 8 or 11 character BIC with an assigned country",
    INVALID_LANGUAGE_TAG => "expected a language with optional script and region",
    INVALID_ULID => "expected a 26-digit ULID without overflow",
    INVALID_CIDR => "expected an IP address with a valid prefix length",
    INVALID_MAC_ADDR => "expected six hexadecimal octets with consistent separators",
    INVALID_HOSTNAME => "expected an ASCII hostname with valid labels",
    INVALID_MIME_TYPE => "expected a media type and subtype without parameters",
    UNKNOWN_CALLING_CODE => "unassigned geographic calling code",
    INVALID_UUID_FIELDS => "expected UUID version 1 through 8 and variant 10",
    INVALID_IP_ADDR => "invalid IP address",
    INVALID_ISO8601_DATE => "invalid ISO 8601 date",
    INVALID_RFC3339_TIMESTAMP => "invalid RFC 3339 timestamp",
    TIME_OVERFLOW => "time calculation exceeds the supported range",
    UNKNOWN_TIME_ZONE => "unknown IANA time zone",
    ZONE_TIME_RANGE => "zone data covers UTC years 1970 through 2100",
    ZONE_POLICY => "expected reject, earlier or later for a local time",
    AMBIGUOUS_LOCAL_TIME => "local time occurs twice in this zone",
    MISSING_LOCAL_TIME => "local time does not exist in this zone",
    LOSSY_TIME_CONVERSION => "time conversion would lose precision",
    TIME_UNIT => "expected ns, us, ms, s, min, h or d",
    TIME_PATTERN => "invalid or repeated time pattern directive",
    TIME_INPUT => "time input does not match the pattern",
    TIME_FIELDS => "expected year, month and day in time pattern",
    TIME_CLOCK => "expected a valid 24-hour time with at most three fractional digits",
    TIME_OFFSET => "expected a signed HH:MM offset matching the zone",
    CLOCK_DENIED => "network time requires the net capability",
    CLOCK_UNAVAILABLE => "network time is unavailable on this target",
    CLOCK_RESOLUTION => "could not resolve the time server",
    CLOCK_IO => "could not exchange time samples",
    CLOCK_TIMEOUT => "time server deadline expired",
    CLOCK_MISMATCH => "time response does not match the request",
    CLOCK_QUALITY => "time server reported invalid quality",
    CLOCK_STALE => "time response is stale or out of order",
    INVALID_SEMVER => "invalid SemVer 2.0.0 version",
    INVALID_URL => "invalid RFC 3986 URL",
    INVALID_UUID => "invalid RFC 9562 UUID",
    TRAILING_JSON => "trailing JSON",
    UNSUPPORTED_HTTP_METHOD => "unsupported http method",
    UNTERMINATED_JSON_ARRAY => "unterminated json array",
    UNTERMINATED_JSON_KEY => "unterminated json key",
    UNTERMINATED_JSON_OBJECT => "unterminated json object",
    WHOLE_NUMBER_OVERFLOW => "whole-number overflow",
    INVALID_LOG_LEVEL_ENV => "warning: ignoring invalid PRPL_LOG_LEVEL '%s'\n",
    INVALID_OTEL_MODE => "warning: ignoring invalid PRPL_OTEL_MODE '%s' (expected off, file, or stream)\n",
    UNWRITABLE_OTEL_FILE => "warning: cannot open telemetry output '%s'; disabling trace file output\n",
}

runtime_messages! {
    SANDBOX_HEADER;
    SANDBOX_PRIVILEGES => "F011: sandbox failed to set NO_NEW_PRIVS\n",
    SANDBOX_LANDLOCK => "F011: Landlock LSM enforcement failed (abi=%d, syscall=%s, errno=%d [%s]; standalone native binaries and `prpl profile --native` enforce strict fail-closed Landlock before main(), whereas `prpl run --backend c11` runs driver-managed without an embedded sandbox constructor; run on a Landlock-enabled kernel without an outer sandbox blocking landlock_* syscalls)\n",
    SANDBOX_SECCOMP => "F011: seccomp-bpf enforcement failed (errno=%d)\n",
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

/// Describe an external declaration that would import a host runtime dependency.
pub fn embedded_hosted_external(name: &str) -> String {
    format!("embedded target forbids hosted external '{name}'")
}

/// Describe a call that requires a host operating system.
pub fn embedded_os_builtin(callee: &str) -> String {
    format!("embedded target forbids OS builtin '{callee}'")
}

/// Describe a module method that requires a host operating system.
pub fn embedded_hosted_module(module: &str, method: &str) -> String {
    format!("embedded target forbids hosted module '{module}.{method}'")
}

/// Driver declarations require a routed port and a nonempty object path.
pub fn invalid_driver_port(name: &str) -> String {
    format!("Provide an object path for a declared port in drivers.{name}.")
}

/// Explain a controller name outside the board schema.
pub fn unknown_port(kind: &str) -> String {
    format!("Unknown port kind '{kind}'.")
}

/// Explain why a chip cannot provide the requested built-in controller.
pub fn unsupported_port(mcu: &str, kind: &str) -> String {
    format!("{mcu} does not support integrated {kind}.")
}

/// Reject selecting a different chip for a known module.
pub fn wrong_module_target(board: &str, mcu: &str) -> String {
    format!("Board '{board}' requires the {mcu} target.")
}

/// Keep ordinary pin and port declarations off the boot straps.
pub fn strapping_pin(owner: &str, pin: u16) -> String {
    format!("{owner} cannot use GPIO{pin}, a boot strapping pin. Select a free signal pin.")
}

/// Keep ordinary signals off the SPI flash and PSRAM bus.
pub fn memory_pin(owner: &str, pin: u16) -> String {
    format!("{owner} cannot use GPIO{pin}, reserved for SPI memory. Select a free signal pin.")
}

/// Name both claimants of a single USB controller.
pub fn usb_conflict(mcu: &str, first: &str, second: &str) -> String {
    format!("{mcu} USB controller claimed by both board.{first} and board.{second}.")
}

/// Reject a zero clock or transfer rate.
pub fn invalid_port_rate(key: &str) -> String {
    format!("{key} must be positive.")
}

/// Point to a signal or rate from the wrong protocol.
pub fn unexpected_port_field(kind: &str, field: &str) -> String {
    format!("{kind} does not use {field}.")
}

/// Name the missing signal or rate.
pub fn missing_port_field(kind: &str, field: &str) -> String {
    format!("{kind} needs {field}.")
}
