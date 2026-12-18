# Native runtime review for alpha.5

The baseline is `dfc8173`. Reproduce the local checks from the repository root.
Use the same compiler for the package, sanitizer and benchmark commands.

## What the tests measure

The GCC run uses 128 five-dimensional vectors. Independent exhaustive rankings check each result.
The first memory reading follows search 50. The second follows search 200.
The persistent connection test sends another 1,000 queries to a fresh server.
The matrix fixture stores the complete replacement in a Board. Each GET checks the updated final component.
Each upload contains 26,740,759 bytes. Linux RSS samples run every two milliseconds and after each GET.
A sampled peak can miss shorter spikes. The separate VM ingestion test still uses much more memory.

The schema path projects directly when the handler casts its request body on entry.
Handlers inspecting dynamic input before choosing a schema still materialize dynamic records.
Generated programs and standalone Board tests share slot lookup, insertion and deletion code.
The standalone API retains its bounded snapshot policy.
HTTP workers decode concurrently. A mutex serializes callbacks to protect shared mutable state.
Independent scalar maps use the persistent pool. Native compilation reports ordered execution for other bodies.

## Local verification

```sh
cargo test --locked --workspace --no-fail-fast
bash benchmarks/vector_db/verify.sh "$PWD/target/debug/prpl"
target/debug/prpl check examples/vector_db/server/mini_qdrant_server.prpl
target/debug/prpl spell --check --dict prpl.dict examples/vector_db
target/debug/prpl prove examples/vector_db/kernel/hnsw_sq8.prpl
cargo test --locked -p prpl-cli --test cli_p7_checkpoint_resume -- --nocapture
```

The local Cargo run used the verified native Z3 cache and offline dependencies.
The checkpoint test needs Linux, strace and a filesystem supporting unnamed temporary files.
A kill before publication must preserve the previous checkpoint.
A kill after rename must leave the new checkpoint readable.
The test checks every remaining checkpoint file, including private temporary names.
Canary checks cover the injected stage token and a sensitive record field.
A process kill cannot simulate storage hardware losing power.

### Captured output

```text
prpl check: exit 0
Spell check passed: 0 issue(s) across 7 file(s).
PROVED clamp bounds every signed integer: 1 obligation(s)
1 proved, 0 not proved
PASS signed codes saturate and preserve the midpoint
PASS ties use row order even when traversal differs
PASS upper layers guide a selective seven dimensional search
3 passed, 0 failed, in both memory backends
tiers: unit 3, integration 0, e2e 0
PASS signed codes saturate and preserve the midpoint
PASS ties use row order even when traversal differs
PASS upper layers guide a selective seven dimensional search
3 passed, 0 failed (native C11 via zig cc)
14 MiB rejected 3000000 integers and recovered for 1000000
list snapshots and escaped record, Board and Ring values passed
GCC -O2 scoped allocation peak RSS 9356 KiB
128 x 5D, 200 queries, Recall@10 = 1, VmRSS KiB { initial: 5452, final: 5252, delta: -200 }
128 x 5D, 1000 queries, Recall@10 = 1, VmRSS KiB { initial: 3988, final: 3988, delta: 0 }
Connections 1 threads before and after searches 8
                 U __asan_poison_memory_region
                 U __asan_unpoison_memory_region
ASan verified rewind, partial page reuse and untouched parent storage
Ring(16) 100000 pushes, VmRSS 2032 KiB
Ring(16) 1000000 pushes, VmRSS 2032 KiB
Board collisions, growth, replacement and deletion passed
Upload 1 VmRSS KiB { peak: 36984, retained: 14876 }
Upload 2 VmRSS KiB { peak: 39836, retained: 14908 }
Upload 3 VmRSS KiB { peak: 39836, retained: 14908 }
Upload 4 VmRSS KiB { peak: 39808, retained: 14936 }
Upload 5 VmRSS KiB { peak: 39864, retained: 14936 }
Upload 6 VmRSS KiB { peak: 39836, retained: 14936 }
Upload 7 VmRSS KiB { peak: 39896, retained: 14968 }
Upload 8 VmRSS KiB { peak: 39696, retained: 14968 }
Upload 9 VmRSS KiB { peak: 39092, retained: 15000 }
Upload 10 VmRSS KiB { peak: 39928, retained: 15000 }
Board collisions, growth, replacement and deletion passed
Live KiB after each request [ 40308, 40308, 40308 ]
Typed upload 26740759 bytes VmHWM:	  904884 kB
Live KiB after each request [ 448, 448, 456 ]
Typed upload 26740759 bytes VmHWM:	   16900 kB
Concurrent upload, pipelined keep-alive, explicit close and recovery passed.
CLUSTER_C11_OK
Cluster ASan + UBSan passed
All split points, full input, queue limits and setup checks passed.
HTTP transport ASan + UBSan passed
test checkpoint_crash::credential_fields_are_rejected_before_opening_a_checkpoint ... ok
inject=write,writev:signal=SIGKILL:when=1 recovered 21
inject=fsync:signal=SIGKILL:when=1 recovered 21
inject=fsync:signal=SIGKILL:when=2 recovered 21
inject=fsync:signal=SIGKILL:when=3 recovered 22
inject=fsync:error=EIO:when=1 recovered 21
inject=fsync:error=EIO:when=2 recovered 21
inject=rename:error=EIO:when=1 recovered 21
inject=fsync:error=EIO:when=3 recovered 22
4 SIGKILL recoveries, 4 I/O fault recoveries, 0 corrupt files, 0 canary disclosures
test checkpoint_crash::sigkill_and_io_faults_preserve_committed_state ... ok
```

## Source map

These lines refer to the end of Sprint 4. Runtime paths start in `crates/prpl-backend-c11/c_src/`.
The baseline figures come from the audit. Rows without a measured baseline describe the previous code.

| Finding | Source | Before | Evidence |
| --- | --- | --- | --- |
| F-01 | `arena_prelude.c:115` | Raw allocations could bypass accounting | 14 MiB trap with recovery |
| F-02 | `promote.c:168`, `arena_scope.c:69`, `rt_core.c:373` | No scope reclamation | Promoted result survives poisoned rewind |
| F-03 | `http_pool.c:52` | Module state blocked rewind | Reclaim after each reply |
| F-04 | `benchmarks/vector_db/live_memory.mjs:78` | 9.48 GiB | 5,252 KiB after search 200 |
| F-05 | `std_data.c:646`, `board_values.c:94` | Linear lookup and retained overwrites | Hashed slots and reusable value storage |
| F-06 | `runtime/c11/prpl_board_core.h:38`, `runtime/c11/prpl_mem.c:123` | Divergent indexing | Shared slot algorithm |
| F-07 | `std_data.c:601` | Retained eviction storage | 2,032 KiB after both push counts |
| F-08 | `http_record.c:43`, `../src/emit_val/http_schema.rs:29` | Generic input tree | Direct schema slots for entry casts |
| F-09 | `http_numbers.c:79` | Boxed vector elements | Contiguous doubles |
| F-10 | `benchmarks/vector_db/matrix_memory.mjs:22` | 326 MiB in earlier ingestion test | 39,928 KiB sampled maximum across ten replacements |
| F-11 | `../src/emit_val/stmt.rs:311` | Unconditional deep clone | Fresh bindings skip clone |
| F-12 | `rt_values.c:226` | Recursive collection copies | Shared backing with snapshot checks |
| F-13 | `rt_builtins.c:227` | Cloned self-appends | Unique backing grows in place |
| F-14 | `http_pool.c:141` | One connection per response | One connection for 1,002 requests |
| F-15 | `cap_pool.c:58`, `../src/emit_val/stmt/loops.rs:299` | Per-loop thread creation | Seven startup clones and stable worker count |
| F-16 | `std_system.c:3` | Synthetic HTTP 200 | Explicit error outside registered mocks |
| F-17 | `std_system.c:46` | Synthetic row | Explicit driver error |
| F-18 | `table_decode.c:92`, `../src/emit_val/stmt.rs:260` | 4,096 bytes and 64 columns | Quoted multiline fields beyond 9,000 bytes and 72 columns |
| F-19 | `checkpoint_io.c:32`, `checkpoint_io.c:75` | Direct overwrite fallback and unchecked rename | Four kills and four failed operations |
| F-20 | `crates/prpl-cli/src/commands_pkg_ops.rs:635` | Ignored native option | Exit 3 and no output file |

## Workspace test excerpts

The workspace command exited successfully. These lines include the independent transport, conformance and recovery gates.

```text
test emit_val::tests::csv_handles_wide_quoted_records_and_rejects_malformed_input ... ok
test may_wait_state_machine_unwinds_defer_mask_in_lifo_order_under_asan ... ok
test sync_c11_matches_prpl_vm_and_is_asan_ubsan_clean ... ok
test unavailable_transports_never_fabricate_success_and_mocks_recover ... ok
test task_17_1_ergonomics_c11_vm_parity_under_asan_ubsan ... ok
test task_6_6_sync_conformance_suite_matches_vm_byte_for_byte_under_asan_ubsan ... ok
test task_6_7_may_wait_defer_cap_generator_mem_limit_parity_under_asan_ubsan_tsan ... ok
test task_6_9_both_books_compile_and_pass_natively_under_asan_ubsan ... ok
test task_6_9_all_runnable_conformance_cases_match_vm_byte_for_byte_under_asan_ubsan ... ok
test libprpl_rt_passes_tsan_on_multi_worker_schedulers ... ok
test libprpl_rt_passes_strict_c11_asan_ubsan_and_cbmc_harness ... ok
test task_14_1_scoped_arena_flat_rss_over_200k_iterations_asan_clean ... ok
test task_16_2_zero_dom_json_projection_parity_vm_c11_asan_and_jq ... ok
test spirv_ptx_and_lavapipe_vulkan_affine_and_saxpy_match_vm ... ok
test executable_builtin_catalog ... ok
test rejects_native_flamegraph_before_writing_and_accepts_vm_profile ... ok
test checkpoint_crash::credential_fields_are_rejected_before_opening_a_checkpoint ... ok
test checkpoint_crash::sigkill_and_io_faults_preserve_committed_state ... ok
test e2e_verifies_live_http_server ... ok
test generated_trees_match_the_vm_native_and_instrumented_c ... ok
test prpl_smith_differential_parity_native_vs_rust_vm ... ok
135 test groups 761 passed 0 failed 0 ignored 0 filtered out
```

## Upstream REST and syscall evidence

Follow `benchmarks/vector_db/README.md` for the pinned runner and client.
All 78 Python files matched upstream revision `5ab2a9a4ec1c4a9f1a8191b491ba6213c5cfd4af`.
The unmodified qdrant_native adapter ran 32 queries per dimension. The fixture contains 128 points per dimension.
These are short tests. They cannot establish production throughput or recall at larger scales.

The separate trace used one persistent connection for collection creation, upload and 1,000 five-dimensional searches.
The trace includes startup and graph construction. Its memory peak differs from the matrix replacement workload.
Memory mappings remain measurable. Seven clone calls account for the seven threads in addition to the main thread.

```text
315431912e1492d1bb713fadac817e386fc56a177f71137fa8ee986451083c0a  target/gauntlet/optimized
prpl-cosine-5d {
  total_time: 0.027036963030695915,
  mean_time: 0.0008314102233271115,
  mean_precisions: 1,
  std_time: 0.00032820988197146227,
  min_time: 0.0006170379929244518,
  max_time: 0.001949563156813383,
  rps: 1183.5648835140764,
  p95_time: 0.0015795534243807194,
  p99_time: 0.001925202962011099
}
prpl-cosine-7d {
  total_time: 0.027104908134788275,
  mean_time: 0.0008354454839718528,
  mean_precisions: 1,
  std_time: 0.00040602366490568177,
  min_time: 0.0006360139232128859,
  max_time: 0.002605665009468794,
  rps: 1180.5979876732742,
  p95_time: 0.0016875103581696748,
  p99_time: 0.002345409186091275
}
threads before upload 8
before ['VmHWM:\t     332 kB', 'VmRSS:\t     332 kB']
after upload ['VmHWM:\t   56468 kB', 'VmRSS:\t   56468 kB']
1 ['VmHWM:\t   56116 kB', 'VmRSS:\t    1500 kB'] 0.00971096009016037
10 ['VmHWM:\t   56116 kB', 'VmRSS:\t    1500 kB'] 0.017302501015365124
25 ['VmHWM:\t   56116 kB', 'VmRSS:\t    1500 kB'] 0.02973242406733334
50 ['VmHWM:\t   56116 kB', 'VmRSS:\t    1504 kB'] 0.052161622093990445
75 ['VmHWM:\t   56116 kB', 'VmRSS:\t    1508 kB'] 0.07289449498057365
100 ['VmHWM:\t   56116 kB', 'VmRSS:\t    1528 kB'] 0.093667445005849
150 ['VmHWM:\t   56116 kB', 'VmRSS:\t    1532 kB'] 0.1324211321771145
200 ['VmHWM:\t   56116 kB', 'VmRSS:\t    1532 kB'] 0.17665800219401717
recall 1.0 total 0.817160643171519 avg server 0.000584134372 median server 0.000559137
threads after searches 8
% time     seconds  usecs/call     calls    errors syscall
------ ----------- ----------- --------- --------- ----------------
 45.32    0.010799           8      1268           munmap
 25.09    0.005979           1      3006           recvfrom
 16.66    0.003969           3      1002           sendmsg
 11.68    0.002783           2      1296           mmap
  0.84    0.000199          49         4         3 accept
  0.42    0.000101          14         7           clone
  0.00    0.000000           0         1           close
------ ----------- ----------- --------- --------- ----------------
100.00    0.023830           3      6584         3 total

```
