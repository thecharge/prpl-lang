# Which operations run on each provider?

## Contracts and evidence

The [matrix](../../../tests/language/provider_matrix.tsv) freezes 600 signatures, including 56 builtins and 544 members in 45 modules.
The latest addition, `frame.group_fixed`, runs on hosted and browser engines.
The [checker](../../../crates/prpl-check/src/compliance/gpu/providers.rs) compares declarations, target profiles and the permitted GPU operations.
It rejects missing WebAssembly support for `math.sqrt`, unexpected rows and truncated input.
Review exposed five hosted inference methods in the embedded catalog. Target checks, documentation and catalog tests now exclude those combinations.
These declarations do not establish device performance or board support.

The [delivery recorder](../../../scripts/delivery_evidence.sh) compares each clean revision and tree before and after each gate.
Its [identity record](../../../scripts/qualification_identity.py) includes the compiler hash, host, CPU, kernel, libc and tool versions.
The ten ordered gates must match before sealing the text and JSON Lines receipts.
The [negative tests](../../../tests/hooks/check_receipts.sh) remove identity fields, alter inputs and substitute compilers.
Full clean checkout qualification remains open.

## Scalar operations

Run `PRPL_NO_CACHE=1 python3 -B scripts/math_evidence.py path/to/prpl result.json` with the rebuilt web package.
The [reviewed report](../../../benchmarks/scalar_math/qualified.json) records 28 inputs, tool versions, compiler and browser identity.
The [table generator](../../../scripts/math_results.py) checks the digest and individual counts before publishing cells.
The [browser test](../../../web/test_math_results.mjs) checked 38 operation pairs at 320, 390 and 1440 pixels.
All five providers passed 816 cases each across 76 signatures on Linux x86-64.
The providers were the VM, C11, optimized C11, LLVM and Chromium 156.0.8078.47 with the WebAssembly VM.
The linked report supersedes earlier provider counts. Other targets need independent qualification.

### WebGPU binary32 execution for 35.58

After 18.4, 18.14 and 35.54, the [catalog](../../../crates/prpl-stdlib/src/math.rs) now permits eight binary32 array operations.
The previous catalog refused all device math. The [WGSL emitter](../../../crates/prpl-backend-gpu/src/web_math.wgsl) operates on encoded binary32 words.
It preserves signed zero and subnormal input bits. For square roots it computes the final rounding decision from the integer remainder.
See the [WGSL integer operations](https://www.w3.org/TR/WGSL/#countLeadingZeros-builtin) and the [walkthrough](../../../docs/guides/gpu-and-embedded.md#check-binary32-math).

Run `node web/test_webgpu_math.mjs path/to/prpl --report`. The three source files and reference cases have digests in the report.
The compiler SHA-256 was `e0457b2befe84c4486393c8a2db593f3323325dc4e7e383fed9a57ef67c69e5f`.
Google SwiftShader returned all 65,544 expected results in Chromium 156.0.8078.47. The fallback adapter flag was true.
Each method passed ten frozen cases, 225 boundary pairs and 7,958 reproducible input pairs.
Every encoded result matched exactly except NaNs, checked by class. All input and guard words survived.
Explicit f64, a different lane and non-WGSL builds failed before the valid replay. Four receipt checks passed.
This tests software WebGPU separately from the five full scalar paths. It provides no physical timing or device qualification.

Two defects surfaced during executable replay.

* The run command used C11 even when asked for LLVM. Both commands now use the same backend selection and optimization settings.
  The replay traces compiler invocations and checks flags. CLI tests cover conflicting, repeated, missing and unsupported options.
* Static musl binaries missed the two-ULP gamma budget for two inputs by two and one ULP respectively.
  The native implementation now evaluates gamma at extended precision when the target provides it. The budget stayed unchanged.

## Linux installation checkpoint before output streaming

Two clean builds produced `33c8e4d62238f2620b6eb644fd6c173ec255320ab59f35ec9124d83672cf1116`.
Both archives hashed to `e208e7c6c8c6e0b7fc36567114a9ec4e1af1935ba210cd0d976424724d1a1188`.
The offline installation passed station, meter, taxi and journal replay. The truncated series and changed job specification were rejected.
Compatibility replay covered 59 catalog entries and 170 commands.
These results cover a local development compiler. Repeat qualification against the eventual release revision.

## Linux installation after output streaming and regex changes

The next two clean builds matched at `4c4db3e591dcca5d6cfe6ba13ddf2b1dc36ffd1ea26dc02717f095441d976a7a`.
Both compressed packages matched at `c64de49f55929e80bfa455cdf1e62e610fda1d166dec9b1239cea6a944a1c941`.
The installed tools replayed station, meter, taxi, journal and vector checks. Compatibility replay again matched 170 commands.
The [memory report](memory.md) covers this compiler. The CLI still carries the alpha.7 version.
