//! Pure-MIT freestanding ISO C11 `tree`-arena shim for `wasm32-unknown-unknown`
//! (`Task 10.1`, `R-BLD-2`).
//!
//! Compiles full `emit_c11` PRPL programs into zero-import standalone WebAssembly
//! binaries that execute natively in any browser via `WebAssembly.instantiate(bytes, {})`.

/// Self-contained freestanding C11 runtime header implementing a 4 MiB `tree` bump
/// arena, captured stdout/stderr buffers, string/sort/math primitives, and `printf`/`snprintf`.
pub const PRPL_WASM_FREESTANDING_PREAMBLE: &str = prpl_backend_c11::embedded::BROWSER_RUNTIME;

/// Appended after the emitted C11 program in freestanding browser mode to export
/// `prpl_main` and captured stdout/stderr buffer accessors.
pub const PRPL_WASM_FREESTANDING_EXPORTS: &str = include_str!("../c_src/wasm_exports.c");

/// Bind the compiled program to the browser entry point and the tree arena runtime.
pub fn wrap_freestanding_c11(emitted_c: &str) -> String {
    let mut out = String::with_capacity(
        PRPL_WASM_FREESTANDING_PREAMBLE.len()
            + emitted_c.len()
            + PRPL_WASM_FREESTANDING_EXPORTS.len()
            + 32,
    );
    out.push_str(PRPL_WASM_FREESTANDING_PREAMBLE);
    out.push('\n');
    prpl_backend_c11::push_freestanding_program(&mut out, emitted_c);
    out.push('\n');
    out.push_str(PRPL_WASM_FREESTANDING_EXPORTS);
    out
}
