# Dense linear algebra

## Acceptance bounds before measurement

Use finite binary64 vectors and rectangular lists of rows. Reject ragged or empty matrices.
Limit each dimension to 1,024 and use at most 67,108,864 row-column products for a factorization.
Use one private row-major copy, plus output and a vector per right-hand side or reflector.
Include the cost of output matrices. Never modify inputs after failed validation or a failed pivot.

* [Linear equations](https://www.netlib.org/lapack/lug/node26.html) use partial row pivoting for LU.
  Pick the first largest magnitude pivot. A zero pivot gives a singular solve and determinant zero.
  Keep a separate exponent for determinant products. Check row exchange parity.
  Check the infinity norm residual against 32 binary64 epsilons times the scale in [qualification](qualification.md).
  Include an ill-conditioned Hilbert matrix. Test backward error independently of solution error.
* Cholesky needs a symmetric positive definite matrix. Check matching triangles before factorization and positive diagonal updates.
  Return the lower triangle. Check reconstruction within 64 epsilons times matrix order times the maximum absolute input.
* [Reduced QR](https://numpy.org/doc/stable/reference/generated/numpy.linalg.qr.html) uses Householder reflectors.
  Let k be the smaller dimension. Return Q with k columns and R with k rows.
  Bound maximum entrywise reconstruction error by 128 epsilons times the larger dimension and maximum input magnitude.
  Bound orthogonality error by the same factor with unit magnitude. Include rank loss, wide and tall matrices.
* Use a scaled Euclidean norm even for tiny and large vectors. The empty norm is zero.
  Allow relative error 2e-14 or two minimum binary64 subnormals. Reject a result outside the finite range.
  Compare determinants within relative error 2e-12 for the small well-conditioned samples. Check exact zero separately.

## Spectral bounds before measurement

* [Reduced SVD](https://numpy.org/doc/stable/reference/generated/numpy.linalg.svd.html) returns descending nonnegative values.
  Use cyclic one-sided Jacobi rotations on a scaled copy. Transpose wide inputs first.
  Cap the iteration count at 64 sweeps and report failure if the rotations do not settle.
  Set the numerical cutoff to the leading value times the larger dimension times binary64 epsilon.
  Complete an orthonormal basis for discarded directions. Report their values as zero.
  Check both orthogonality errors within 256 epsilons times the larger dimension.
  Scale this bound by the largest singular value for reconstruction and singular value comparisons.
* [Least squares](https://www.netlib.org/lapack/lug/node27.html) uses the retained singular directions.
  Compare the minimum norm solution with NumPy using its matching cutoff.
  Allow 2e-11 relative or absolute error for well-separated retained directions.
  Check rank and residual length. Project the solution onto an independently computed null space.
* [Symmetric eigensystems](https://numpy.org/doc/stable/reference/generated/numpy.linalg.eigh.html) need matching triangles.
  Return ascending eigenvalues and eigenvectors in columns. Limit cyclic Jacobi to 64 sweeps.
  Use the SVD error factors for orthogonality, reconstruction and eigenvalues.
  Check repeated eigenvalue projectors within 2e-12 per entry on the separated fixture.
  Include zero matrices, single entries and a nonsymmetric rejection.

## Dense multiplication comparison before timing

Compare the full scalar operation against a packed right panel on one host and one thread.
Use contiguous rank-two binary64 inputs. Keep the scalar path for other layouts and inner lengths above 4,096.
Keep the original order of each dot product and separate product rounding.
Tile the right input into 32 by 16 doubles using 4,096 bytes of stack workspace.
Include descriptor checks, output allocation, packing and result construction for both paths where applicable.

Check bitwise equality including cancellation, tail rows, tail columns and signed zero.
Run ten seeded random order pairs for square sizes 4, 16, 64, 128 and a rectangular tail case.
Report process memory separately from extra panel space. Record all batches including slow ones.
Enable only measured size classes where both the median and the slowest batch improve.
Avoid a performance claim for unmeasured shapes, processors or memory engines.

## Provider and dependency evidence for 24.1

The [Linux provider check](../../../tests/hooks/test_science_providers.py) runs after the scalar math gate.
The direct dependencies of the standard library are an explicit allowlist.
Cargo's locked checksum pins [libm 0.2.16](https://docs.rs/crate/libm/0.2.16) for the VM, including browser builds.
PRPL's own kernels use the [project MIT license](../../../LICENSE).
The native release check verifies [Zig 0.14.0](https://github.com/ziglang/zig/blob/0.14.0/LICENSE) and its bundled musl 1.2.5.
Keep the complete [musl copyright and third-party notices](https://github.com/ziglang/zig/blob/0.14.0/lib/libc/musl/COPYRIGHT).
The check verifies the four notice digests and package metadata. Packaging still needs its own review.

Run `PRPL_NO_CACHE=1 python3 -B tests/hooks/test_science_providers.py target/debug/prpl -v`.
All three checks passed. Both backends rejected an ELF linked with an undeclared probe library.
The optimized C11 array, math, linalg, FFT and signal lessons ran without dynamic dependencies.
The LLVM comparison binaries used the host's libc.so.6 and libm.so.6 from glibc 2.39.
These are system dependencies on this Linux host. No external BLAS, LAPACK or Python runtime ships with these programs.
Other hosts, future numerical modules and packaging need separate dependency review.

## Dense algebra evidence for 24.2–9 and 24.44

These operations build on the §22 numeric tests. The original catalog had no `std/linalg` module.
The [library](../../../crates/prpl-stdlib/src/linalg.rs) and [spectral kernels](../../../crates/prpl-stdlib/src/linalg/spectral.rs)
share [checker signatures](../../../crates/prpl-check/src/soundness/linalg.rs) with the [VM](../../../crates/prpl-vm/src/builtins_rt/linalg.rs).
The [native dense](../../../crates/prpl-backend-c11/c_src/std_linalg.c) and [spectral](../../../crates/prpl-backend-c11/c_src/std_spectral.c)
kernels use binary64 throughout. The native arena rewinds temporary storage after writing the output.
Matrix calls accept lists of rows. The vector norm accepts at most 1,048,576 entries.

Let n count rows, m count columns and k be the smaller dimension.
SVD adds a square basis of order k, k values and a transposed factor.
Wide input may need a second n by m copy. Least squares also retains the original input and target.
Symmetric iteration stores the input, an identity basis and one eigenvalue per row.
The workspace charge counts numeric buffers. It does not predict total process memory or list metadata.

| Program | SHA-256 |
| --- | --- |
| [Inputs](../../../tests/language/linalg.prpl) | `b3bc6e616a2145ec4a6cb37ce7ed5624755716e39ecd11d6665f776dfb6ee312` |
| [Rejections](../../../tests/language/linalg.json) | `c4cd3bcb8ce3342606e9acf2c23e3b077fc2a3dc2baba26fa43a8963cf91a1c3` |
| [Lesson](../../../tests/language/modules/linalg.prpl) | `30557cbdc2dd208a728dafd9960bf6013762a24994b0f0a9b31cb8bd008f78dc` |
| [Matrix benchmark input](../../../tests/language/modules/array.prpl) | `af3a7815a06f2ba57aeedbae1846802e27a075bbe73d7b83ce804c6ca1ba79a0` |

Run the following checks after building the CLI and the browser VM.

```sh
cargo test --locked -p prpl-stdlib --lib
PRPL_NO_CACHE=1 UBSAN_OPTIONS=halt_on_error=1 uv run --no-project --with numpy==2.2.6 python -B tests/hooks/test_linalg.py target/debug/prpl -v
PRPL_NO_CACHE=1 PRPL_BIN="$PWD/target/debug/prpl" cargo test --locked -p prpl-cli --test builtin_reference
```

The [independent comparisons](../../../tests/hooks/test_linalg.py) read 123 lines per engine and 25 diagnostic cases.
The VM, default C11, optimized C11, LLVM and [Chromium](../../../web/test_linalg.mjs) met the bounds above.
The numeric program passed GCC ASan and UBSan. Both Jacobi variants rejected a one-sweep limit on unfinished work.
All eight module reference checks passed, including tree shaking. An ESP32-C61 build rejected the module with E015.
All eight GPU calls failed with E022. A valid scalar GPU function passed next.

Pivoting gave [1,2], swapping two rows gave determinant −1 and a zero pivot rejected the dependent system.
The Hilbert solve passed the backward error test. Its forward error has no separate accuracy guarantee.
Cholesky returned rows [2,0] and [1,1]. Seven QR decompositions passed including a zero column.
The scaled norms reached 5e150 and 5e−300. Diagonal singular values were [3,2].
The one-row fit returned [1,1] within tolerance. The repeated eigenspace projector matched the independent basis.

The release gate recomputes the scaled solve residual with exact fractions before accepting a provider.
For rows [0,2] and [3,1] with target [4,7], it rejected the single-precision LAPACK candidate promoted to binary64.
The binary64 candidate passed with scaled residual 1.4802973661668754e−17.
A nonfinite output and an overflowing scale control failed. Exact zero scale passed.
This checks candidate admission on the tested equations. The runtime has no automatic LAPACK selection.

## Paired measurements for 24.41

Use the [generated operation](../../../crates/prpl-backend-c11/c_src/std_array_product.c) with the [benchmark](../../../tests/hooks/matmul_time.c).
The AMD Ryzen 7 PRO 8840HS ran Linux x86-64 with the tree allocator. Both compilers used one thread.
The [raw pairs](matmul.csv) record elapsed nanoseconds per operation. The seed was 19,483.
The table reports minimum, median and maximum. With ten pairs the nearest-rank 95th percentile equals the maximum.

```sh
target/debug/prpl build --level 2 --emit-c tests/language/modules/array.prpl -o target/main.c
gcc -O3 -ffp-contract=off -Itarget tests/hooks/matmul_time.c -lm -pthread -o target/probe
zig cc -target x86_64-linux-musl -O3 -ffp-contract=off -Itarget tests/hooks/matmul_time.c -lm -pthread -o target/probe_zig
/usr/bin/time -f 'RSS %M' target/probe_zig
/usr/bin/time -f 'RSS %M' target/probe
```

| Compiler | Rows × inner × columns | Calls per batch | Scalar ns | Packed ns | Median ratio |
| --- | --- | ---: | --- | --- | ---: |
| Zig | 4 × 4 × 4 | 1000 | 1026.30 / 1046.15 / 1114.40 | 434.90 / 441.10 / 456.30 | 2.37 |
| Zig | 16 × 16 × 16 | 100 | 40157.90 / 40457.45 / 42368.30 | 2497.70 / 2534.40 / 2742.80 | 15.96 |
| Zig | 64 × 64 × 64 | 5 | 2410734.80 / 2571596.90 / 3003928.20 | 128644.40 / 138068.10 / 144219.60 | 18.63 |
| Zig | 128 × 128 × 128 | 1 | 20225166.00 / 20580836.50 / 22469444.00 | 1065116.00 / 1082849.50 / 2970906.00 | 19.01 |
| Zig | 31 × 83 × 47 | 10 | 1113068.60 / 1147575.55 / 1430264.00 | 57169.60 / 60686.85 / 63525.70 | 18.91 |
| GCC | 4 × 4 × 4 | 1000 | 1110.20 / 1209.30 / 1288.10 | 465.50 / 505.45 / 636.00 | 2.39 |
| GCC | 16 × 16 × 16 | 100 | 41442.10 / 42623.50 / 63838.20 | 2277.10 / 2391.95 / 2537.00 | 17.82 |
| GCC | 64 × 64 × 64 | 5 | 2564067.80 / 2585036.40 / 2947251.60 | 121883.60 / 123854.30 / 127750.60 | 20.87 |
| GCC | 128 × 128 × 128 | 1 | 20317652.00 / 20440298.00 / 20491579.00 | 976128.00 / 985416.50 / 1048775.00 | 20.74 |
| GCC | 31 × 83 × 47 | 10 | 1176160.50 / 1182260.55 / 1211616.30 | 56619.60 / 57188.25 / 58151.60 | 20.67 |

Peak RSS was 1,024 KiB with Zig 0.14.0 and 3,112 KiB with GCC 13.3.0 across both algorithms.
The emitted C digest was `d43154a6e6e87979fcff01ac6f3e88a7f46eb89deede965cb732956ff55e67ad`.
The harness digest was `1cd58f030bede2cd54d77ebe987ea437dfad25c4d5f0a80011297503d11a7254`.
The GCC executable digest was `d23444ffa6f130b85a81b680a1c408bfea00ef727268dc3c4be19927fde2d0ad`.
The Zig executable digest was `16c713dc4a0c182639bde18fe82ae0e404549ecfcc48418acb97691ee1383bf3`.

Earlier runs remain in the CSV. Initial GCC probes exposed a potential null list after allocation failure.
The guarded run checked the allocation before writing its shared flag.
One early four-square panel batch took 1,968 ns against a scalar maximum of 1,555.1 ns.
Automatic selection keeps the scalar implementation below 16 and above 128 on any axis.
The packed path accepts only contiguous binary64 matrices with the Linux x86-64 tree allocator.
There is no speed claim for other shapes or hosts.

Generic musl compilation initially failed because Clang 19 needs the EVEX512 target feature on wide intrinsics.
The [kernel attributes](../../../crates/prpl-backend-c11/c_src/packed_product.c) now match the installed headers inside the CPU checks.
The first optimized Zig timing run produced fifty invalid zero pairs because assertions removed clock reads.
The revised harness always executes the clock and rejects nonpositive intervals.
The earlier Zig dispatch run compared two scalar paths for size four. The final runs force both algorithms separately.
The harness checks offset views, 67 tails, cancellation, negative zero and lengths around 4,096.
The [release test](../../../tests/hooks/test_array_simd.py) checks generic musl execution, instructions and sanitizer behavior.
