//! Runtime diagnostics.

/// Report a write failure on the VM's output stream.
pub fn output_error(error: &std::io::Error) -> String {
    format!("cannot write stdout: {error}")
}

/// Request fields failed HTTP validation.
pub const INVALID_HTTP_BODY: &str = "invalid request body";

/// Route exists for another HTTP method.
pub const HTTP_METHOD_NOT_ALLOWED: &str = r#"{"error":"method not allowed"}"#;

/// Identify the field rejected before a dynamic store.
pub fn invalid_record_field(key: &str) -> String {
    format!("{}: {key}", crate::native::INVALID_RECORD_FIELD)
}

/// Render a scalar integer range failure during direct PIR execution.
#[must_use]
pub fn integer_range_error(line: usize) -> String {
    format!(
        "{}: {} (line {line})",
        crate::code::F005,
        crate::native::INT_OUT_OF_RANGE
    )
}

/// Render checked bit operation failures for direct PIR execution.
#[must_use]
pub fn shift_error(message: &str) -> String {
    format!("{}: {message}", crate::code::F002)
}

/// Render checked division and remainder failures for direct PIR execution.
#[must_use]
pub fn division_error(code: &str) -> String {
    format!("{code}: {}", division_fault(code))
}

/// Match the native signed division fault for the checked arithmetic result.
#[must_use]
pub fn division_fault(code: &str) -> &'static str {
    if code == crate::code::F004 {
        crate::native::DIVISION_BY_ZERO
    } else {
        crate::native::WHOLE_NUMBER_OVERFLOW
    }
}

/// Integer overflow.
pub use crate::native::WHOLE_NUMBER_OVERFLOW as INTEGER_OVERFLOW;

/// Invalid float.
pub use crate::native::INVALID_FLOAT;

/// Matrix rank.
pub const MATRIX_RANK: &str = "matmul expects two 2D arrays";

/// Matrix shape.
pub fn matrix_shape(rows_a: usize, cols_a: usize, rows_b: usize, cols_b: usize) -> String {
    format!("matmul shape mismatch: ({rows_a}, {cols_a}) vs ({rows_b}, {cols_b})")
}

/// Expected matrix.
pub const EXPECTED_MATRIX: &str = "expected 2D matrix";

/// Unit filesystem.
pub fn unit_filesystem(tname: &str) -> String {
    format!(
        "E043: the unit test \"{tname}\" uses the file system. Mark it @integration or @e2e, or use testing.mock."
    )
}

/// Unit stdin.
pub fn unit_stdin(tname: &str) -> String {
    format!("E043: the unit test \"{tname}\" uses stdin. Mark it @integration or @e2e.")
}

/// Unit io.
pub const UNIT_IO: &str = "IO forbidden in @unit test";

/// VM limitation of the fixed-response HTTP server.
pub const FIXED_HTTP_NATIVE_ONLY: &str = "http.serve_fixed requires native Linux";

/// Browser VM limitation for a listening server.
pub const HTTP_BROWSER_UNAVAILABLE: &str = "http.serve is unavailable in browser WASM";

/// Required listening address and handler.
pub const HTTP_HANDLER_ARGUMENTS: &str = "http.serve requires (addr, handler)";

/// Report the URL of an unavailable mock service.
pub fn http_down(url: &str) -> String {
    format!("down: {url}")
}

/// Report a listener binding failure with its operating system cause.
pub fn http_bind(addr: &str, error: &std::io::Error) -> String {
    format!("bind {addr} failed: {error}")
}

/// Report a failed connection acceptance.
pub fn http_accept(error: &std::io::Error) -> String {
    format!("accept failed: {error}")
}

/// Describe an unreadable path.
pub fn cannot_read(path: &str) -> String {
    format!("cannot read {path}")
}

/// Identify the unavailable stage.
pub fn stage_down(name: &str) -> String {
    format!("stage {name} is down")
}

/// Describe the allocation and its memory ceiling.
pub fn memory_full(needed: u64, limit: u64) -> String {
    format!("memory is full: {needed} more bytes were needed, and the limit is {limit}")
}

/// Unit http get.
pub fn unit_http_get(tname: &str, url: &str) -> String {
    format!(
        "E043: the unit test \"{tname}\" uses the network (http.get {url}) without testing.mock. Mark it @integration or @e2e, or use testing.mock."
    )
}

/// Unit http serve.
pub fn unit_http_serve(tname: &str) -> String {
    format!(
        "E043: the unit test \"{tname}\" opens a network server (http.serve). Mark it @integration or @e2e."
    )
}

/// Unit temp.
pub fn unit_temp(tname: &str) -> String {
    format!(
        "E043: the unit test \"{tname}\" uses a temp folder. Mark it @integration or @e2e, or use testing.mock."
    )
}

/// Snapshot missing.
pub fn snapshot_missing(key: &str) -> String {
    format!("the snapshot \"{key}\" is missing. Run prpl test without --ci to write it.")
}

/// Snapshot changed.
pub fn snapshot_changed(key: &str, diff: &str) -> String {
    format!(
        "the snapshot \"{key}\" changed. Run prpl test --update if the change is right.\n{diff}"
    )
}

/// E2e required.
pub fn e2e_required(tname: &str) -> String {
    format!("E043: testing.run starts a program, so the test \"{tname}\" must be marked @e2e.")
}

/// Test process.
pub fn test_process(e: &dyn std::fmt::Display) -> String {
    format!("testing.run: {e}")
}

/// Index bounds.
pub fn index_bounds(i: i64, length: usize) -> String {
    format!("index {i} out of bounds for length {length}")
}

/// Step limit.
pub const STEP_LIMIT: &str = "step limit exceeded";

/// Interpreter calls must unwind before exhausting the platform stack.
pub const CALL_DEPTH: &str = "VM call depth limit exceeded";

/// Starting the interpreter failed before executing the program.
pub const VM_STACK: &str = "could not allocate the VM stack";

/// A callback replaced the assignment target while evaluating an argument.
pub const COLLECTION_CHANGED: &str = "collection changed type during update";

/// Negative exponent.
pub const NEGATIVE_EXPONENT: &str = "negative exponent";

/// Array shape.
pub fn array_shape(length: usize, right_length: usize) -> String {
    format!("array shape mismatch: {length} vs {right_length}")
}

/// Gpu kernel name.
pub const GPU_KERNEL_NAME: &str = "gpu.run expects a @gpu kernel function name";

/// Unknown gpu kernel.
pub fn unknown_gpu_kernel(kernel_name: &str) -> String {
    format!("gpu.run unknown kernel '{kernel_name}'")
}

/// Missing gpu annotation.
pub fn missing_gpu_annotation(kernel_name: &str) -> String {
    format!("gpu.run needs a function marked @gpu (got '{kernel_name}')")
}

/// Missing gpu count.
pub const MISSING_GPU_COUNT: &str = crate::native::GPU_COUNT_REQUIRED;

/// Invalid gpu count.
pub const INVALID_GPU_COUNT: &str = crate::native::GPU_COUNT_INVALID;

/// Warn when `PRPL_LOG_LEVEL` is set to an unrecognized level name.
pub fn invalid_log_level_env(raw: &str) -> String {
    format!("warning: ignoring invalid PRPL_LOG_LEVEL '{raw}'")
}

/// Warn when `PRPL_OTEL_MODE` is set to an unrecognized mode.
pub fn invalid_otel_mode(raw: &str) -> String {
    format!("warning: ignoring invalid PRPL_OTEL_MODE '{raw}' (expected off, file, or stream)")
}

/// Warn when the telemetry output path cannot be written.
pub fn unwritable_otel_file(path: &str) -> String {
    format!("warning: cannot open telemetry output '{path}'; disabling trace file output")
}
