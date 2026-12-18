# Plain-English glossary

Use this list when you read a command, a diagnostic, or a benchmark report.

- **Arena or region** groups allocations so the runtime can release them together.
- **Capability** means permission to use a resource, such as a file or network connection.
- **Checkpoint** saves progress so a stage can resume work.
- **Data** holds an unvalidated value. Use `as Type` and handle a validation error before reading fields.
- **Defer** schedules cleanup when execution leaves a scope.
- **Enum** lists named alternatives. Match one with `if value is Enum.Variant(x)`.
- **Garbage collection (GC)** reclaims memory that a program can no longer reach.
- **Language Server Protocol (LSP)** lets editors request completions, definitions, and diagnostics from a language server.
- **OpenTelemetry (OTel) span** records the start and duration of an operation.
- **PRPL Intermediate Representation (PIR)** is the compiler's internal description of a program.
- **Raw strings** preserve braces and backslashes. Put backticks around the text.
- **Resident set size (RSS)** measures how much physical memory a process uses.
- **SMT solver** checks whether logical constraints can hold together. PRPL uses Z3 to check proof obligations.
- **Stream** supplies values one at a time. Collecting every value can still use substantial memory.
- **Taint tracking** follows untrusted input to operations that need validation.
- **Virtual machine (VM)** runs a program without building a separate native executable.
- **WebAssembly (WASM)** is a binary format browsers can execute.
- **WASM-JIT** compiles code to WebAssembly while the browser editor runs.
