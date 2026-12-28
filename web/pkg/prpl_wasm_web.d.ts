/* tslint:disable */
/* eslint-disable */
/**
 * Compile PRPL source through `prpl-syntax` → `prpl-check` → `prpl-pir` → `prpl-backend-wasm-lite`
 * into WebAssembly 1.0 binary bytes (returned as a byte array for `new Uint8Array(...)` → `WebAssembly.compile`).
 */
export function prpl_compile_wasm_lite(source: string, file_name: string, level: number, files_json: string, tree_shake: boolean, optimize: boolean): string;
/**
 * Inspect the active buffer and its package without shifting binding ranges.
 */
export function prpl_project_ast(source: string, file_name: string, level: number, files_json: string): string;
/**
 * Apply all automated `prpl fix` patches from the static checker.
 */
export function prpl_fix(source: string, file_name: string, level: number, files_json: string): string;
/**
 * Index PRPL source into the 3-table `UUIDv7` hypergraph natively inside `wasm32`.
 */
export function prpl_hypergraph(source: string, file_name: string): string;
/**
 * Run `prpl sec` security, taint, secret, and weak-crypto scan.
 */
export function prpl_sec(source: string, file_name: string): string;
/**
 * Run `prpl profile` on the Rust Tier-0 VM.
 */
export function prpl_profile(source: string, file_name: string, files_json: string): string;
/**
 * Run `prpl mutate` AST mutation testing in the browser VM.
 */
export function prpl_mutate(source: string, file_name: string, files_json: string): string;
/**
 * Run `prpl check` static diagnostics at `level` (supporting multi-file `files_json`).
 */
export function prpl_check(source: string, file_name: string, level: number, files_json: string): string;
/**
 * Run `prpl shake` dead-code reachability analysis.
 */
export function prpl_shake(source: string, file_name: string): string;
/**
 * Run a PRPL program on the real Rust Tier-0 VM (`prpl-vm`) with optional virtual files.
 */
export function prpl_run_vm(source: string, file_name: string, level: number, files_json: string, cli_args_json: string, fail_stage: string, trace: boolean): string;
/**
 * Trace reachability across declarations in the current package.
 */
export function prpl_project_shake(source: string, file_name: string, files_json: string): string;
/**
 * Emit `prpl ast --json` structured metadata.
 */
export function prpl_ast(source: string, file_name: string, level: number): string;
/**
 * Check canonical formatting and produce canonical formatted PRPL source (`prpl fmt`).
 */
export function prpl_fmt(source: string): string;
/**
 * Run the VM with tracing (bit 0) and optional tree shaking (bit 1).
 */
export function prpl_run_vm_with_flags(source: string, file_name: string, level: number, files_json: string, cli_args_json: string, fail_stage: string, flags: number): string;
/**
 * Run `prpl test` (with optional tier filter, coverage, and multi-file `files_json`) in the browser VM.
 */
export function prpl_test_vm(source: string, file_name: string, tier: string, show_coverage: boolean, files_json: string, level?: number | null): string;
/**
 * Verify `prove` blocks inside the browser WASM sandbox using bounded trials.
 */
export function prpl_prove(source: string, file_name: string, files_json: string): string;
/**
 * Stateful browser Language Server wrapping the real Rust [`LspServer`].
 */
export class PrplWasmLsp {
  free(): void;
  /**
   * Process one LSP JSON-RPC 2.0 request/notification and return a JSON array of outgoing messages.
   */
  handle_jsonrpc(msg_json: string): string;
  /**
   * Construct a new browser LSP instance optionally preloaded with `kb.json`.
   */
  constructor(kb_json?: string | null);
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
  readonly memory: WebAssembly.Memory;
  readonly __wbg_prplwasmlsp_free: (a: number, b: number) => void;
  readonly prpl_ast: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
  readonly prpl_check: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
  readonly prpl_compile_wasm_lite: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => void;
  readonly prpl_fix: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
  readonly prpl_fmt: (a: number, b: number, c: number) => void;
  readonly prpl_hypergraph: (a: number, b: number, c: number, d: number, e: number) => void;
  readonly prpl_mutate: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
  readonly prpl_profile: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
  readonly prpl_project_ast: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
  readonly prpl_project_shake: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
  readonly prpl_prove: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
  readonly prpl_run_vm: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => void;
  readonly prpl_run_vm_with_flags: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => void;
  readonly prpl_sec: (a: number, b: number, c: number, d: number, e: number) => void;
  readonly prpl_shake: (a: number, b: number, c: number, d: number, e: number) => void;
  readonly prpl_test_vm: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => void;
  readonly prplwasmlsp_handle_jsonrpc: (a: number, b: number, c: number, d: number) => void;
  readonly prplwasmlsp_new: (a: number, b: number) => number;
  readonly __wbindgen_add_to_stack_pointer: (a: number) => number;
  readonly __wbindgen_export_0: (a: number, b: number) => number;
  readonly __wbindgen_export_1: (a: number, b: number, c: number, d: number) => number;
  readonly __wbindgen_export_2: (a: number, b: number, c: number) => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;
/**
* Instantiates the given `module`, which can either be bytes or
* a precompiled `WebAssembly.Module`.
*
* @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
*
* @returns {InitOutput}
*/
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
* If `module_or_path` is {RequestInfo} or {URL}, makes a request and
* for everything else, calls `WebAssembly.instantiate` directly.
*
* @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
*
* @returns {Promise<InitOutput>}
*/
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
