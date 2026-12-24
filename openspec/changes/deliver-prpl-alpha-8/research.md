# Selecting native APIs and algorithms

## Evidence for selection

The port targets working programs and well-defined numerical operations. It makes no claim of universal API popularity.
I counted calls in the [Scientific Python Lectures snapshot](https://github.com/scipy-lectures/scientific-python-lectures/tree/41f35e9aabec1c2ae741786c317347b589c8e983).
The downloaded [source archive](https://codeload.github.com/scipy-lectures/scientific-python-lectures/tar.gz/41f35e9aabec1c2ae741786c317347b589c8e983) had SHA-256 `c1f455cf72916da64443fe78238beaf300962f7d9cd46c5b3b6e750324d73e08`.
All 191 Python files parsed without execution.
For each file, collect absolute imports and aliases in Python AST order.
Count each call rooted at an imported name, resolving attribute chains and replacing that name with its last imported path.
Exclude wildcard references, instance methods and indirect calls. Shadowing can skew totals.
Teaching material overrepresents plotting. The SciPy sample is small. Repeat on independently selected applications before expanding scope.

| Library | Files with calls | Calls | Examples and counts |
| --- | ---: | ---: | --- |
| NumPy | 138 | 539 | linspace 73, arange 62, default_rng 42, sin 41, array 32, cos 25 |
| Matplotlib | 142 | 1,277 | plot 145, show 137, figure 124, text 83, yticks 70, xticks 70, imshow 39 |
| SciPy | 35 | 64 | minimize 9, curve_fit 4, correlate 2, SVD 2, solve_ivp 2 |
| pandas | 9 | 18 | read_csv 7, scatter_matrix 4, Index 3 |

For frames, [PandasCorpus, Table 4 and section 3](https://arxiv.org/html/2608.14742v1) provides stronger evidence from notebook workflows.
Its leading operations include inspection, grouped reductions, column removal, transformation, casting and joining.
Cover the first fifteen operations with typed counterparts. Test nulls, order and index semantics independently.
Derive a coverage report from executable mappings. Count unsupported methods explicitly.
Exclude Python interpreter hooks, object dtype and arbitrary raw strides from compatibility claims.

## Native modules and independent references

Names below are proposed PRPL modules. The [checklist](tasks.md) names the individual operations.
The [166 small cases](cases.md) give one input and expected outcome per named port.
Each entry needs a signature, result shape, allocation rule, input limits, error, corrected call and measured target support.
Ship portable implementations with the toolchain. Python serves only as an independent test consumer or comparison.

| PRPL module | Contract and limits | Primary reference |
| --- | --- | --- |
| `std/math` | Scalar operations with explicit precision, units and domain rules | [LLVM libc math](https://libc.llvm.org/math/) and [MPFR](https://www.mpfr.org/mpfr-current/mpfr.html) |
| `std/array` | Numeric and Boolean arrays, views, axes, broadcasting, indexing, seeded sampling and reductions | [NumPy routines](https://numpy.org/doc/stable/reference/routines.html), [Array API](https://data-apis.org/array-api/latest/API_specification/index.html) |
| `std/frame` | Typed nullable columns, explicit index, joins, grouping, windows and batch IO | [pandas guide](https://pandas.pydata.org/docs/user_guide/index.html) |
| `std/plot` | Figure and axes, plotted marks, text, legends, layout and deterministic exports | [Matplotlib plot types](https://matplotlib.org/stable/plot_types/index.html) |
| `std/linalg`, `std/fft`, `std/signal`, `std/optimize`, `std/integrate` | Dense real algebra, complex transforms, signals and bounded numerical solvers | [SciPy API](https://docs.scipy.org/doc/scipy/reference/index.html) |
| `std/stats`, `std/sparse`, `std/spatial`, `std/interpolate`, `std/ndimage` | Extend existing statistics. Add sparse operations, distances, interpolation and image filters. | [SciPy API](https://docs.scipy.org/doc/scipy/reference/index.html) |

## Algorithm candidates and how to select them

These are candidates for measurement. Select by precision, latency, throughput, workspace and target availability.
Run the portable implementation against an independent oracle before dispatching to an optimized provider.
Use published algorithms and approved permissive implementations. Check licensing and dependency closure before accepting any provider.
Keep external libraries optional. A provider cannot change the visible dtype, failure semantics or numerical contract.

| Workload | Candidate | Decision test |
| --- | --- | --- |
| Matrix products | Cache blocking and packed microkernels using [BLIS](https://github.com/flame/blis) as a reference | Sweep tall, square, strided and tiny shapes. Include packing cost. |
| Dense solve | Pivoted LU for general matrices and Cholesky for positive definite inputs following [LAPACK](https://netlib.org/lapack/lug/node26.html) | Compare scaled residuals and singularity reports. |
| Least squares and SVD | Householder QR, pivoted rank detection and SVD for deficient inputs using [LAPACK drivers](https://www.netlib.org/lapack/lug/node27) | Check rank, reconstruction, orthogonality and minimum norm. |
| FFT | Mixed radix and Bluestein for awkward lengths following [PocketFFT](https://github.com/mreineck/pocketfft) | Compare direct DFT, inverse normalization, plan memory and prime sizes. |
| Signals | Direct versus [FFT convolution](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.fftconvolve.html) and [second-order sections](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.sosfilt.html) | Check impulses, streaming state and measured crossover. |
| Optimization | [L-BFGS-B](https://docs.scipy.org/doc/scipy/reference/optimize.minimize-lbfgsb.html), [trust-region least squares](https://docs.scipy.org/doc/scipy/reference/generated/scipy.optimize.least_squares.html) and [Brent bracketing](https://docs.scipy.org/doc/scipy/reference/generated/scipy.optimize.brentq.html) | Verify bounds, gradient, residual, evaluation count and failed convergence. |
| Integration | Adaptive Gauss–Kronrod using [QUADPACK behavior](https://docs.scipy.org/doc/scipy/reference/generated/scipy.integrate.quad.html) and nonstiff [RK45](https://docs.scipy.org/doc/scipy/reference/generated/scipy.integrate.solve_ivp.html) | Compare analytic integrals and trajectories. Check step exhaustion. |
| Sparse systems | CSR matrix products and [preconditioned conjugate gradients](https://docs.scipy.org/doc/scipy/reference/generated/scipy.sparse.linalg.cg.html) on symmetric positive definite systems | Check residual, iteration bound and structural zeros. |
| Distances | Exhaustive blocked distances versus an exact [k-d tree](https://docs.scipy.org/doc/scipy/reference/generated/scipy.spatial.cKDTree.html) | Test repeated points and dimension crossover. Keep exact neighbors. |
| Interpolation | Linear segments and [monotone piecewise cubics](https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.PchipInterpolator.html) | Check knots, monotonicity and extrapolation policy. |
| Statistics | Pairwise sums and mergeable centered moments | Compare large offsets against decimal references and fixed reduction trees. |
| Frames | Stable hash groups, partitioned hash join and ordered merge join | Check duplicate multiplicity, output order, skew, spill and cancellation. |
| Tokenization | Ranked adjacent pairs with stale-pair checks versus direct rescanning | Compare every ID and byte span on ties, repeated symbols and long pieces. |

Use [the BPE paper](https://aclanthology.org/P16-1162/) for merge principles and [the tokenizer pipeline](https://huggingface.co/docs/tokenizers/main/en/pipeline) for stage order.
A tokenizer includes normalization, splitting, model behavior, decoding and postprocessing. Parse each stage or reject it explicitly.

## Hardware and interchange references

- [NumPy SIMD dispatch](https://numpy.org/doc/stable/reference/simd/index.html) informs the baseline and specialized kernel split.
- [CUDA modules](https://docs.nvidia.com/cuda/cuda-driver-api/group__CUDA__MODULE.html) and [cuBLAS](https://docs.nvidia.com/cuda/cublas/index.html) guide PTX loading and optional matrix dispatch.
- [HIP modules](https://rocm.docs.amd.com/projects/HIP/en/latest/reference/hip_runtime_api/modules/module_management.html) and [rocBLAS](https://rocm.docs.amd.com/projects/rocBLAS/en/latest/) guide AMD dispatch.
- Check every GPU, host and driver combination against [AMD's compatibility matrix](https://rocm.docs.amd.com/en/latest/compatibility/compatibility-matrix.html) before promising ROCm support.
- [Arrow C Data](https://arrow.apache.org/docs/format/CDataInterface.html) defines release callbacks. [DLPack](https://dmlc.github.io/dlpack/latest/python_spec.html) covers tensor ownership, streams and copy negotiation.

Freeze exact comparison versions, target identifiers, toolchains and input digests before each experiment.
A speed claim needs matching inputs, output contracts, device residency, thread limits, compiler options and full transfer costs.
Keep raw timings and every failed result. Publish scope and uncertainty beside any comparison.

## Numerical review before changing a provider

Use the [accuracy and storage contracts](../../../tests/language/NUMERIC_CONTRACTS.md) for all 257 numerical signatures.
The limits apply to future changes alongside each existing method's stricter tests.
Four inventory checks passed, including duplicate, incomplete, missing and unknown operation cases.
Run `python3 -B tests/hooks/test_numeric_contracts.py` and `cargo test --locked -p prpl-check --lib provider_matrix_matches_reviewed_operations`.
The table SHA-256 is `f94f5e5e6b3bc71c0b9f2d15bbb284daa3be974ad66a358fa52f73e57ebdf280`.
The reviewed matrix digest appears in the [scalar report](../../../benchmarks/scalar_math/qualified.json).
The compiler's provider matrix comparison passed. All 166 distinct cases in sections 22–25 resolve to reviewed entries.
These checks establish coverage of the review table. They supply no new measurements of numerical error or peak storage.

## Math, topology and native calling conventions

- Compare [LLVM libc math](https://libc.llvm.org/math/) and platform libraries against offline [MPFR](https://www.mpfr.org/mpfr-current/mpfr.html) fixtures. Record rounding and precision.
- Use [hwloc](https://www.open-mpi.org/projects/hwloc/) as a topology comparison on supported test hosts. Check the process CPU allowance separately.
- Query [CUDA peer access](https://docs.nvidia.com/cuda/cuda-driver-api/group__CUDA__PEER__ACCESS.html) and [HIP peer access](https://rocm.docs.amd.com/projects/HIP/en/latest/reference/hip_runtime_api/modules/peer_to_peer_device_memory_access.html) per directed pair. Test unavailable routes.
- Review [Windows x64](https://learn.microsoft.com/en-us/cpp/build/x64-calling-convention?view=msvc-170), [AAPCS64](https://github.com/ARM-software/abi-aa/blob/main/aapcs64/aapcs64.rst) and [Apple Arm64](https://developer.apple.com/documentation/xcode/writing-arm64-code-for-apple-platforms) before sharing an assembly object or wrapper.
- Pin toolchain and target ABI revisions per benchmark. Compare the linked hot loop with the selected source and implementation ID.
