# Plain-English Glossary

This glossary explains PRPL terms without assuming systems-programming background.

- **Arena (Region)**: A scoped memory block freed all at once when its code block ends.
- **Capability**: An explicit permission in `pkg.toml` such as file or network access. Code cannot use unlisted permissions.
- **Checkpoint**: A saved stage snapshot protected by a SHA-256 hash for safe crash recovery.
- **Data (Opaque Data)**: Raw bytes or records read from outside files. You must validate `Data` with `as Type` before accessing fields.
- **Defer**: A cleanup action scheduled to run automatically when a function exits, even if an error occurs.
- **Enum**: A type with a fixed list of named variants, checked safely with `if value is Enum.Variant(x)`.
- **Garbage Collector (GC)**: A background process that pauses programs to reclaim memory. PRPL does not use one.
- **LSP (Language Server Protocol)**: The background engine powering autocomplete, hover docs, go-to-definition, and live diagnostics.
- **OTel Span**: A timed record of one function or stage execution exported in OpenTelemetry JSON format.
- **PIR (PRPL Intermediate Representation)**: The typed, verified internal form optimized before emitting C11, LLVM, GPU, or WASM code.
- **Raw String**: A backtick string like `` `C:\path\{name}` `` with zero escaping or interpolation.
- **SMT Proof (`prove`)**: Mathematical verification with bundled Z3 proving an assertion holds for every 64-bit input.
- **Stream (`yield` / `|>`)**: A lazy sequence that yields one item at a time so gigabyte files run in constant memory.
- **Taint Tracking**: Static analysis blocking untrusted input from reaching SQL, shell, HTML, or file sinks without validation (`E016`).
- **WASM-JIT**: Compiling PRPL into WebAssembly bytecode inside your browser for near-native interactive execution.
