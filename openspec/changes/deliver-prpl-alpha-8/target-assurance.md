# Runtime and target assurance for alpha.8.6

This source review covers local e8763bfa and the pending native batch changes.
Each row describes source evidence and the proof still required. No row records a new passing test.
Paths beginning with a C filename refer to crates/prpl-backend-c11/c_src.
Keep the source revision, compiler digest, tool versions, flags, target, fixture, expected result and observed result together.
Run unit, integration and end-to-end controls through the candidate. Keep every failure, recovery and elapsed time.
Reject skipped or mismatched evidence. Record the proof beside the corresponding task before closing it.

## Evidence limits

Cargo.toml:32 identifies 1.0.0-alpha.8.6. crates/prpl-stdlib/src/pure_modules.rs:553 derives the version from the package.
scripts/pack_cli_archive.sh:8–22 stages four Linux commands. A version banner alone cannot qualify their targets.
All 158 local site/ide files matched their web sources during review.
The browser binary SHA-256 was `c2f2e85ef76ed74772f1306a9f9d4162a57e09b0ad3607e347f274a190dea734`.
Commit 6d3f75e2 already contained these bytes. Later edits touched search.rs, float_row.rs, value.rs and value/sets.rs.
Source drift requires verification. The digest alone cannot establish a changed browser result.

The sibling audit directory prpl-alpha-8-6-audit-5d5bfd99/recovery contains historical evidence.
gates8.log:2638–2641 records 14 LLVM WASM cases on Wasmtime and Chromium.
Lines 2707–2787 record QEMU user-mode comparisons. Lines 2796–2814 cover the older SIMD run.
final-test_web.log records 22 Node checks. final-test_portal.log records 90 pages at three widths and two zoom settings.
Neither log identifies this candidate. No matching complete ten-step IDE Playwright receipt surfaced.
web/test_portal.mjs:37–65 exercises four examples and Hello. Its backend assertion checks displayed text.
tests/hooks/test_cuda_loader.py:1 uses a driver double. test_vulkan_dispatch.py:1 uses Mesa software rendering.
web/test_webgpu_math.mjs:140–151 requires a fallback adapter. None establishes physical GPU throughput.

## Follow-up checks on the local working tree

These observations postdate the source review. Recheck the release candidate after freezing all inputs.

- **49.1–4**. With `PRPL_NO_CACHE=1` and a writable Zig cache, `cargo test --locked -p prpl-backend-c11 --test sort_and_search` passed nine tests.
  The generated C harness injected launch, barrier, allocation and read failures. After tightening caller inspection
  and enabling typed float search, both tests selected by `unboxed` passed again.
- **49.8–15**. `cargo test --locked -p prpl-wasm-web --lib` passed 12 tests.
  The local browser binary at `web/pkg` and `site/ide/pkg` had SHA-256
  `b347bed818e771582df4cf6b85683207882d0bfd65225fd591a9380b3bde5c2f`.
  `node --test web/test_web.mjs` passed 22 checks with zero skips in 16.80 seconds.
  `node web/test_ide_panes.mjs` passed against the staged site in Chromium. It exercised an interrupted
  WASM download and retry, stale formatting and run replies, draft recovery, Unicode snippet and level
  sharing with clipboard disabled, stop and rerun, and mobile editing. Archive extraction and live delivery
  require independent checks.
- **49.19**. The first adapter attempt with `wit-component` 0.214 failed to decode the WIT world.
  With 0.221.3 and command adapter 29.0.1, the LLVM tests
  `file_access_changes_wasi_imports_but_never_browser_imports` and
  `llvm_wasi_and_browser_wasm_execute_with_vm_parity` passed. The latter validates component structure
  and runs its inner core on Node. Full commands ran separately through Wasmtime.
  Local debug CLI SHA-256 `4a85ae5c99bc54e7e949886183d51cea420a0999b3b2845b8f9ab9b0e3a910ad`
  passed `PRPL_NO_CACHE=1 NEXTEST_TEST_THREADS=3 scripts/verify_wasm_targets.sh` in 59.96 seconds.
  Wasmtime 52.0.1 ran 14 Preview 1 modules and 14 Preview 2 components. Chromium ran 14 zero-import browser modules.
  `python3 -B tests/security/test_site_inputs.py` rejected a missing fixture.

The [WASI 0.2.3 exit interface](https://github.com/WebAssembly/wasi-cli/blob/v0.2.3/wit/exit.wit)
defines stable success and failure. Numeric `exit-with-code` remains unstable in that version.
The [official adapter](https://github.com/bytecodealliance/wasmtime/blob/v29.0.1/crates/wasi-preview1-component-adapter/src/lib.rs#L2133-L2142)
maps every nonzero code to failure. The reduction fault produced identical F003 stderr on all three targets,
exit 2 on the VM, Preview 1 and browser, and exit 1 on Wasmtime Preview 2.
The gate compares both WASI output streams as bytes and checks each target's exact status.
This implements the output requirement in openspec/specs/backend-facade-and-targets/spec.md:42–43.
These 14 fixtures are a subset of the full conformance suite.

## Primary references

[Thread creation](https://man7.org/linux/man-pages/man3/pthread_create.3.html) can fail before [barrier participation](https://man7.org/linux/man-pages/man3/pthread_barrier_wait.3p.html).
[Positioned reads](https://man7.org/linux/man-pages/man2/pread.2.html) distinguish errors from EOF.
[Worker messaging](https://developer.mozilla.org/en-US/docs/Web/API/Worker/postMessage) queues replies. [Termination](https://developer.mozilla.org/en-US/docs/Web/API/Worker/terminate) stops the worker immediately.
[Wasmtime](https://docs.wasmtime.dev/cli-options.html) executes both core modules and components.
[Preview 2](https://doc.rust-lang.org/rustc/platform-support/wasm32-wasip2.html) uses components.
[WebGPU](https://www.w3.org/TR/webgpu/#dom-gpuadapterinfo-isfallbackadapter) identifies fallback adapters.

## Native runtime

| Task | Source observation | Acceptance and recovery |
| --- | --- | --- |
| 49.1 | std_sort.c:349–378 uses an eight-party barrier without checking initialization or thread creation. Missing workers can stall the entire operation. | Exercise 65,535 and 65,536 keys. Fail barrier initialization and each worker launch separately. Require sorted results, joined workers and another successful call. |
| 49.2 | std_sort.c:890–903 returns identity indices on scratch allocation failure. Integer argsort faults at 759–764. | Fail only the temporary allocation on [3.0,1.0,1.0]. Require F008, then indices [1,2,0]. |
| 49.3 | file_window.c:274–298,464–479 treats negative pread results like EOF. The stream path ignores ferror. | Inject EINTR then EIO during initial alignment and refill. Compare repaired shards with independently split lines, including CRLF and unterminated UTF-8. |
| 49.4 | crates/prpl-backend-c11/tests/sort_and_search.rs:187–235,291–352 searches whole generated files for names also present in helper definitions. | Inspect generated callers and run edge cases against stable sort and linear search. Include duplicate keys, partial B-tree nodes and signed limits. |
| 49.5 | crates/prpl-backend-c11/src/emit_val/stmt/rewind.rs:13–138 handles live values. A source comparison cannot establish lifetime safety. | Retain aliased records and nested lists across iterations in tree and slab. Poison freed memory and check values under ASan and UBSan. |
| 49.6 | Dirty tests/p2_exit_gate.rs:217–253 batches book cases only. crates/prpl-cli/src/test_runner/native.rs:22–73 still compiles by case and memory engine. | Compare process counts, compiler invocations, bytes written and elapsed time. Reject wrong selectors and preserve names, arguments, faults, snapshots and backend counts. |
| 49.7 | crates/prpl-backend-c11/tests/p2_exit_gate.rs:1–5,138–162,205–251 claims TSan and complete parity. It selects sanitizers without TSan and compares selected outputs. | Keep separate TSan coverage in c11_p2_e2e.rs:618–662. Record symbols, status, both streams and fault locations by case. Restore instrumentation and exact output. |

## Web IDE

| Task | Source observation | Acceptance and recovery |
| --- | --- | --- |
| 49.8 | crates/prpl-test/src/runner/package.rs:449–478 chooses one trial. crates/prpl-wasm-web/src/lib.rs:475–479,528–546 prints both and omits drift from status. | Count actual tree and slab trials. Inject divergence and require a visible failure. Then match both counts in the packaged browser. |
| 49.9 | web/wasm-bridge.js:166–170 discards the level on Test and other tools. The Rust test entry takes no level. | Run identical source at two levels. Compare diagnostics to the candidate CLI. Reject unsupported choices explicitly and rerun after switching back. |
| 49.10 | crates/prpl-wasm-web/src/lib.rs:485–495,585–609 scores empty populations at 100%. web/e2e_playwright.mjs:297–311 checks the mutation heading. | Check zero cases, survivors, kills and a deliberately missed statement. Repair the fixture and verify exact counts. Separate browser mutation from release qualification. |
| 49.11 | web/app.js:443–468,798 replaces the workspace and disposes unsaved models. | Edit two files and create a third. Switch twice, verify contents or cancellation, then confirm explicit reset. |
| 49.12 | web/commands.js:57–70,107–129 writes to current models after awaiting results. web/app.js:432 already protects background indexing. | Delay responses while typing and switching between projects sharing a filename. Verify no stale output or writes. Retry on the new revision. |
| 49.13 | web/prpl-worker.js:11–23 caches a rejected promise. web/wasm-bridge.js:197–209 rejects the request. web/commands.js:154–162 only clears busy state. | Fail the first WASM load. Restore the response and repeat Run. Also verify Stop and timeout recovery separately. |
| 49.14 | web/app.js:756–772 encodes the active file alone. Lines 106–128 and 546–569 decode scratch content. New virtual files do not import workspaces. | Round-trip Unicode, sibling references, level and arguments. Report omissions before sharing. Deny clipboard access, then reopen the address manually. |
| 49.15 | scripts/package_release.sh:95–106 copies site/ide. scripts/release_worker.sh:200–202 makes rebuilding optional. The same WASM digest predates four VM and library source changes. | Rebuild from pinned inputs. Compare source, website and extracted archive digests. Reject an older bundle. Replay changed B-tree behavior plus all IDE tests. |

## Compiler targets

| Task | Source observation | Acceptance and recovery |
| --- | --- | --- |
| 49.16 | crates/prpl-cli/src/commands_build.rs:178–206 prioritizes target, then backend, then MCU. commands_build/llvm.rs:7–12 sets stage_backend to None. | Combine --target with --backend gpu and --mcu with --backend llvm. Reject conflicts before writing. Verify corrected artifacts and requested telemetry. |
| 49.17 | crates/prpl-backend-llvm/src/lib.rs:344–350,372–390 hashes emitted C and flags. The flags include the profile path alone. | Replace the profile at one path and change compiler builds separately. Require misses, then exact hits after stable repeats. Keep conformance cache bypass. |
| 49.18 | Task 46.12 claims direct IR. crates/prpl-backend-llvm/src/lib.rs:214–220 emits IR separately. Lines 232–250 and 356–396 compile C. | Capture the compiler input and resulting object. Change the claimed IR and require changed behavior before crediting that path. Restore and verify. |
| 49.19 | crates/prpl-backend-llvm/src/lib.rs:28–48,232–294 sends both targets through wasm32-wasi without component conversion. scripts/verify_wasm_targets.sh:78–95 checks behavior alone. | Inspect component encoding and wasi:cli/run before Wasmtime execution. Check Preview 1 independently. Reject unsupported requests and retain previous valid artifacts. |
| 49.20 | crates/prpl-cli/src/commands_build.rs:256–266 maps wasm-lite to LLVM WASI Preview 1. crates/prpl-wasm-web/src/lib.rs:166 uses the separate browser encoder. | Compare exact imports and results for a supported program. Reject an unsupported operation. Require explicit VM selection and a successful JIT retry. |
| 49.21 | scripts/verify_tier2_simd.sh:27–61 runs NEON under QEMU and PGO via Clang. crates/prpl-backend-llvm/src/lib.rs:418–439 emits a handwritten C probe. | Disassemble generated PRPL callers. Exercise AVX2, AVX-512, VNNI, NEON and SVE where supported. Mask features, verify scalar fallback, restore and repeat. |
| 49.22 | crates/prpl-backend-c11/src/cross.rs:37–84 accepts several OS and architecture pairs. scripts/package_release.sh:48,84–106 ships Linux x86-64 tools and browser assets. | Inspect headers and ABI for every advertised target. Record execution separately. Reject missing sysroots or unsupported targets and recover without corrupting outputs. |

## GPU and boards

| Task | Source observation | Acceptance and recovery |
| --- | --- | --- |
| 49.23 | crates/prpl-backend-gpu/src/lib.rs:69–86,199–214 supports four kernel families. crates/prpl-cli/src/commands_build/gpu.rs:24–66 restricts WebMath to WGSL. | Use PTX 7.0/sm_52 and 8.0/sm_80, HIP gfx90a/gfx1100, SPIR-V validation and WGSL readback. Reject bad architectures and corrupted shaders before retrying. |
| 49.24 | std_gpu.c:3–46 conditionally supports CUDA and Vulkan. crates/prpl-vm/src/eval/stmt.rs:734–758 accepts CPU and auto. Automatic execution selects CPU. | Verify provider, readback and fallback reason. Reject unavailable explicit providers before argument effects. Restore drivers and compare independent results. Record hardware identifiers for physical claims. |
| 49.25 | crates/prpl-cli/src/commands_build/embedded.rs:39–79 checks board and slab settings. docs/guides/gpu-and-embedded.md:63–83 distinguishes objects from bootable firmware. | Check all eight presets. Reject mismatched chips, reserved pins, oversized slabs and damaged images. Restore and validate link, reset and UART outputs separately. |
| 49.26 | benchmarks/embedded/c61/uart.json:1–43,80–86 records 6,000 and 70,000 samples with zero gaps. console.json:2 identifies the historical compiler. | Compare bootloader, partition table, app and ELF hashes. Replay both traces. Reject missing frames. Require separate authorization and fresh physical evidence for changed images. |
| 49.27 | runtime/esp32c61/README.md:122–157 distinguishes lamp requests from observed colours. scripts/verify_delivery.sh:172–195 builds and emulates without flashing. | Check simulated bounce and malformed frames. Restore inputs. Require separate authorization and recorded BOOT, LED, bus or radio observations for each physical claim. |
