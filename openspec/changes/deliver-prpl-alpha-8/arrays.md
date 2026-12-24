# Array contracts and checks

## Dimensions and arithmetic

An explicit binding such as `let data: int[2,3] = [[1,2,3],[4,5,6]]` declares two rows and three columns.
A function can use `int[N]` for two parameters to enforce equal lengths. Each invocation binds its own dimensions.
The checker inspects all rows, substitutes result dimensions and checks fixed axes, repeated names and integer literal bounds.
A literal empty axis leaves trailing axes unobservable. The declaration supplies them.
A dynamic list can enter through a typed binding. The VM and C check it before exposing the result.
The generated caller preserves one set of dimension slots across arguments and the result.
Inlining and scalar wrappers previously skipped that check. Both now need a compatible signature.

Arithmetic aligns axes from the right. A missing axis or length one expands to the opposite extent, including zero.
The [executable fixture](../../../tests/language/array_shapes.prpl) includes three ranks, a leading empty axis and two empty rows.
It keeps ordinary integer list concatenation separate from elementwise addition.
The compiler rejects mixed integer and float operands here. Two integer operands divide toward zero.
The packed dtype and mixed promotion contracts remain separate work.
Typed declarations still use list storage. PIR records the byte strides required for dense materialization.

## Local verification

* `cargo test -p prpl-pir --test array_layout` passed three tests.
  A host float shape of [0,3] required byte strides [24,8]. An integer shape of [2,0] required [0,8].
  A kernel retained its symbolic axis and device space. The following host binding retained host space.
* `cargo test -p prpl-check --test argument_contracts` passed 21 tests.
* `python3 -B tests/hooks/test_array_shapes.py target/debug/prpl` passed four tests.
  Python computed the expected rows independently. The VM, default build, optimized build and LLVM matched.
  Runtime length disagreement, integer overflow and division by zero reported the original line.
  GCC with address and undefined behavior sanitizers reproduced the ten outputs without diagnostics.
* `node web/test_array_shapes.mjs` checked E005 and F009 before replaying all ten outputs in Chromium.
* The compatibility replay caught a changed fixed-axis diagnostic. Restoring that diagnostic preserved all 170 alpha.7 commands.
* The eight processor builds changed five text sizes by 850 to 2070 bytes.
  The [firmware receipts](firmware.md) and generated guides record the new measurements. The reset image retained its digest.

## Packed host views

Use signed byte offsets and strides into a typed host owner. Align the byte offset with the element width.
Each nonempty view must contain its first and last addressed element entirely within the allocation.
Reject unrepresentable strides, span products and address sums before reading. Empty views may start one byte past the last byte.
Copy a list during explicit conversion. Borrow compatible packed input unchanged and report that choice.
A read-only broadcast may repeat addresses. Reject repeated or unproven write positions before any mutation.
Use an exclusive owner borrow for writes. Preserve the allocation when taking a transpose or reversing an axis.
Keep the dense host implementation separate from MCU workspace and GPU device qualification.

## Hosted numerical interface

Examples import `std/array` as `num`. These operations accept dimensionless signed 64-bit integers or binary64 floats.
The VM and native C support identical logical element widths. The browser uses the VM.
The host interface excludes firmware and device kernels. Unsupported targets must diagnose those calls.
Inputs and results preserve element order and exact bits. There is no implicit dtype conversion.
An empty list defaults to integer storage. Shapes have at most eight axes.
Validate all metadata when reading a record. Report invalid descriptors and overlapping destinations with F009.

| Interface | Storage and result |
| --- | --- |
| `num.array(values)` | Copy one vector or rectangular matrix. Reject ragged rows before returning an owner. |
| `num.asarray(a)` | Borrow an existing compatible array and report shared storage. |
| `num.view(a, offset, shape, strides)` | Borrow from the allocation base with signed byte strides. |
| `num.transpose(a)` | Exchange two matrix axes and their strides. |
| `num.reverse(a, axis)` | Change the starting offset and negate that stride. |
| `num.broadcast_to(a, shape)` | Align trailing dimensions and use zero strides on expanded axes. |
| `num.values(a)` | Copy logical elements into a list in row order. |
| `num.assign(a, values)` | Validate a flat replacement list and disjoint destination. Copy the owner before scattering into it. |

Each array exposes `dtype`, `shape`, `strides`, `offset`, `data` and `transfer`.
The data field contains the entire allocation. Use `num.values` to read only the selected logical elements.
The transfer field describes the last operation relative to its immediate input.
An immutable view borrows the owner and allocates only metadata. A returned copy owns independent values.
The tagged VM can use shared input lists. Native compilation packs the initial values into eight-byte slots.
Other widths and the complete §22 examples remain separate acceptance work.

## Simulation samples

The stream is immutable. `num.default_rng(seed)` keeps the exact signed 64-bit seed.
The caller supplies a zero-based starting index and a count for each batch.
Reject a negative start, negative count or signed overflow of the exclusive end before allocating.
An empty batch returns an empty list. An independent index per output makes worker scheduling irrelevant.
Use these streams for simulations. Keep secrets and authentication outside this API.
The VM, browser interpreter and hosted native builds allocate one result list. Firmware and kernels reject the module.

Use the SplitMix64 sequence with unsigned arithmetic modulo 2⁶⁴. Reinterpret the seed bits without reserving a special zero state.
At index i, add `(i+1) * 0x9e3779b97f4a7c15` to the seed.
Mix with xor shifts 30, 27 and 31. Multiply after the first two shifts by `0xbf58476d1ce4e5b9` and `0x94d049bb133111eb` respectively.

* `num.words(rng, start, count)` returns the high 32 bits of each mixed word as a nonnegative integer.
* `num.uniform(rng, start, count)` returns the high 53 bits times 2⁻⁵³ as binary64. Zero is possible and one is excluded.
* `num.normal(rng, start, count)` consumes uniform positions 2i and 2i+1 for result i.
  Evaluate `sqrt(-2 * log(1-u)) * cos((2*pi) * v)` in binary64, using the nearest binary64 value of pi.
  Repeat runs on the same provider must match bitwise. Allow absolute error 2e-14 against a separate scalar implementation.
  Compare the first 64 values at seed 17 before any timing.

All three calls take constant scratch space per output. Integer words and uniforms must match their independent reference exactly.
For seed 17 compare the first 1,024 normal samples to a separate scalar generator.
Use absolute error at most 2e-14 per sample and 5e-14 for the mean and population variance.
Compare against the same finite sequence. Its sample moments need not equal the limiting moments.

## Row order and selection

These calls use the hosted interface above. All indices are zero-based. Each operation preserves dtype and exact element bits.
Reject invalid selections with F009 before reading an element. Copies allocate one dense destination and use constant scratch per axis.

| Interface | Order and ownership |
| --- | --- |
| `num.reshape(a, shape)` | Permit one -1 when the known product is positive and divides the count. Reject count changes. |
| `num.ravel(a)` | Reshape into a vector. Share a contiguous row-order range, including an offset range. Copy other layouts in logical order. |
| `num.slice(a, axis, start, stop, step)` | Share a half-open range on one axis. Use absolute endpoints and allow -1 as the reverse stop. Reject zero steps. |
| `num.take(a, indices)` | Copy valid flat positions in request order. Keep duplicates. Negative positions count from the end. |
| `num.mask(a, flags)` | Supply one boolean per logical element. Copy selected elements into a vector in logical order. |

Reshape follows the same sharing rule as ravel. Ignore strides for singleton axes when checking contiguity.
Any shape with zero elements may share. Each byte stride must fit a signed 64-bit integer.
For a forward slice, both endpoints must lie in [0,length]. A backward slice uses [-1,length).
An empty slice leaves the original offset intact. Its signed stride still needs to fit.

## View and simulation receipts

* Six storage tests passed in `cargo test -p prpl-stdlib --test array_storage`.
  Rust and the [sanitized native probe](../../../tests/hooks/array_owner.c) each checked 10,368 candidate layouts against enumerated addresses.
  The VM owner test verified shared pointers across reversal and independent values after assignment.
* Three tests passed in `cargo test -p prpl-stdlib --test simulation`.
  Schedules using 1, 2, 3, 7 and 16 workers agreed at all 1,025 positions.
  The first 64 little-endian 32-bit words for seed 17 have SHA-256 `456a8cd3cb99b89ddf25ef12f7a7a27270ab008b4ca34ea3b992245f02569e22`.
* Four PIR tests passed. The sample lists retained their element types, source lines, receivers and argument counts.
  Anonymous record fields are checked before lowering. PIR uses its generic unknown type for these records.
* All ten [host tests](../../../tests/hooks/test_array_shapes.py) passed across VM, default, optimized and LLVM runs.
  Both ragged orders failed with F009. Invalid seed, stream and count types failed with E005 under both import names.
  MCU compilation rejected the module with E015. Kernel checks rejected hosted operations with E022.
* [Chromium](../../../web/test_array_shapes.mjs) and Python compared 1,024 uniforms and normals apiece with independent scalar implementations.
  The endpoint checks included exact zero. Every sample, the repeated prefix and both finite moments passed.
  The browser rejected ragged rows, overlapping writes and a negative sample start.
* The [generated lesson](../../../tests/language/modules/array.prpl) replays the stream by index and reads a reversed matrix.
  Eight catalog tests passed during generation. The 617-file build had zero broken links.
  The browser and native editor agreed on all 56 builtin signatures.

## Selection receipts

* Eight Rust storage tests covered offset ranges, 512 signed slices, negative positions, empty dimensions and arithmetic overflow.
  Five PIR tests checked array calls and layout metadata.
* Eleven host checks passed with the [selection program](../../../tests/language/array_selection.prpl).
  Python computed the expected order using ordinary lists. Chromium matched all twelve lines and rejected ten invalid requests.
  The VM, default build, optimized build and LLVM included two negative steps and a noncontiguous reshape.
  Selection errors occurred before output. The MCU and kernels continued to reject the hosted module.
* The sanitized C probe checked allocation identity for a contiguous and reversed ravel.
  The first retained its owner. The reversed vector used independent storage and preserved logical order.
  Address and undefined behavior checks also covered the combined arithmetic, view and selection program.

## Sequences and grids

These are hosted operations. Each dense output owns its storage and needs one logical element per result plus shape metadata.
Empty shapes allocate no elements. Reject invalid parameters and impossible signed byte sizes before reserving storage.
Integer constructors use checked signed 64-bit counts. All integer results and copied floating bits must match exactly.

| Interface | Contents |
| --- | --- |
| `num.zeros(shape)` | A binary64 array of positive zeros. Keep zero axes and the full declared rank. |
| `num.arange(start, stop, step)` | Integers in a half-open range. Negative steps descend. Reject zero steps. |
| `num.linspace(start, stop, count, endpoint)` | Finite binary64 bounds, nonnegative integer count and a boolean endpoint flag. |
| `num.meshgrid(x, y, order)` | Two vectors form a record with x and y views. Each retains its source dtype. |
| `num.diag(a, offset)` | A vector forms a square matrix with zero fill. Positive offsets start above the main diagonal. |
| `num.eye(rows, columns)` | A binary64 rectangular matrix with ones along the main diagonal and positive zero elsewhere. |

For linspace, count zero returns an empty vector and count one returns the start.
Use count minus one intervals for an inclusive stop and count intervals otherwise. Copy each included endpoint exactly.
Interpolate opposite signs with weighted terms to avoid overflow. Bound other absolute errors by eight binary64 epsilons times the larger endpoint magnitude.
Allow two more smallest subnormals near zero. Compare to exact rational interpolation.
The meshgrid order `xy` gives one row per y value. The order `ij` gives one row per x value.
Both use zero strides on repeated axes and need only metadata. Reject unknown orders.

## Sequence and grid receipts

* Nine storage tests and six PIR tests passed. Integer ranges crossed the signed midpoint in both directions.
  The scalar interpolation tests preserved negative and positive zero endpoints by bit pattern.
* Fourteen Python host tests passed. The [constructor fixture](../../../tests/language/array_sequences.prpl) produced sixteen lines.
  Independent Python ranges and Cartesian products agreed on the VM, native, optimized and LLVM runs.
  Five interpolation cases passed the predeclared rational bounds, including opposite endpoints of magnitude 1e308 and subnormal values.
  Ten invalid cases failed before output. A corrected integer range succeeded.
* Chromium matched the sixteen outputs and rejected all ten invalid constructors.
  The combined sanitized program passed. The kernel and firmware checks rejected these hosted calls.
* The generated lesson now uses a time vector and a height vector to show how the coordinates pair.
  All eight catalog tests passed after regeneration.

## Explicit storage widths

The hosted constructors below accept i8, u8, i16, u16, i32, u32, i64, f32 and f64.
Each conversion preserves the integer or floating family. A narrowed value must round trip exactly.
An integer must fit the declared signed or unsigned interval. Binary32 accepts infinities and preserves signed zero.
Reject NaN when converting from binary64 to binary32 because its payload may change.
Reject unsupported types and unrepresentable values with F009 before allocating a destination, including for an empty fill.
The VM uses tagged scalars with logical byte strides. Native owners pack scalars at their declared width.
Full unsigned 64-bit, Boolean and complex numerical owners remain separate work.

| Interface | Contents and allocation |
| --- | --- |
| `num.astype(a, dtype)` | Check every logical value and return a dense copy in row order. |
| `num.ones(shape, dtype)` | Allocate a dense result with every element equal to one. |
| `num.full(shape, value, dtype)` | Check the value once and allocate a dense result filled with that value. |
| `num.zeros_like(a)` | Allocate positive zeros with the original dtype and shape in row order. |

Use `num.asarray` to share an already compatible owner. Transposition also retains the allocation.
An assignment must fit the destination dtype. Reading with `num.values` widens elements into ordinary PRPL scalar lists.

## Elementwise operations

The [first arithmetic program](../../../tests/language/array_arithmetic.prpl) failed with E002 for each missing operation.
Use the hosted providers and storage widths above. Allocate a dense result in row order plus at most eight axes of metadata.
Broadcast trailing axes using shared reads. Never expand an input into a temporary array.
Keep the following rules separate from list arithmetic and typed integer division.

* With two array arguments, preserve the common dtype. Reject different dtypes with F009 unless the operation specifies a conversion.
  A scalar must fit the other argument's dtype exactly. Two scalars use their ordinary 64-bit representations.
* `add`, `subtract`, `multiply`, `power` and unary `abs` keep the selected dtype. Integer overflow raises F002.
  Integer powers reject negative exponents. Binary32 operations round once per operation. Cast each input before arithmetic.
* `divide` produces binary64 and needs all used integer operands to fit exactly in binary64.
  Positive and negative zero divisors both raise F004. Other floating arithmetic follows the scalar IEEE rules.
* Unary `sqrt`, `sin`, `cos`, `exp` and `log` use the [scalar tolerances](math.md) for floating vectors.
  Accept integer inputs exactly convertible to binary64. Keep binary32 operations at their declared precision.
  Angles use radians. Negative roots and logarithms yield NaN. Exponential overflow yields positive infinity.
* `clip(a, low, high)` checks both scalars before reading. Reject NaN bounds and inverted intervals. Preserve NaN input elements.
  `isnan` and `isfinite` return flat boolean lists. Null values cannot enter numerical storage.
* `where(flags, yes, no)` expands a boolean vector on the last axis and applies the same dtype rules to both branches.
  `stack(a, b, axis)` inserts a length-two axis into equal shapes.
  `concatenate(a, b, axis)` joins matching ranks with equal lengths outside the chosen axis.
  Both joins use zero-based axes and matching dtypes. They preserve exact element bits.
* Preserve empty axes. Zero results involve no element arithmetic. A mismatched shape or dtype still fails before allocation.
  The firmware profile and device kernels reject this module.

## Width receipts

* The [width fixture](../../../tests/language/array_widths.prpl) passed eighteen output checks.
  The VM, native, optimized, LLVM and Chromium runs rejected fourteen invalid requests.
  The i8 fill rejected 128 and -129. A corrected fill stored -128.
  A binary32 zero array retained the source shape and four-byte stride.
* The [sanitizer probe](../../../tests/hooks/array_owner.c) checked an aligned i32 pair containing 1 and 2.
  Its array conversion reused both the list and the underlying address.
  The mutable scalar list detached before writing and retained the original pair.
  The transposed matrix had shape [3,2], strides [4,12] and logical elements [1,4,2,5,3,6].
* All fifteen host checks, six PIR tests and eight catalog checks passed.
  The generated example uses each width operation. Firmware and kernels diagnosed the unsupported calls.

## Local input identities

Use `sha256sum tests/language/array*.prpl tests/language/simulation.prpl` to check the fixtures before replay.
The host and browser tests contain the expected results. Each runs the same source directly.

| Input under tests/language | SHA-256 |
| --- | --- |
| array_shapes.prpl | `d7accc597e6415f1114270bfe35c426dc8ff0899723d74a4a5ea1c756f504cc7` |
| array_views.prpl | `f623bdaa044fce0ed6823d0e57b911bcc76f20ec1c8dfe9a7177c69c58ed3c06` |
| simulation.prpl | `4540fb8abe50c0bf63067ec1e31def42ca1cd1f8fa52db44d4b3d8ce47251277` |
| array_selection.prpl | `579126772bce9172251efea6126285cdc71a5eb81e92156cc9640ed0545e8c5c` |
| array_sequences.prpl | `331b1b46f33ac4f970681d2345f3e7f7b6e4c03a215b1697ab0f4fe65a11ab52` |
| array_widths.prpl | `3e6c755b49aed601426b69d03c7416c237148de06baecaa32ac4c5f5321cd39e` |
| array_arithmetic.prpl | `7c7b563db75e4523b7867b4be124e7a358b2a187c0eed65289c9448029b476d3` |
| array_odd.prpl | `acb09701b809fc9bbaa9306d3d4d33d5abbb77a19fcc64faffd987ceb4353e4f` |

## Arithmetic receipts

Sections 16.2 through 16.7 supply shape and storage checks. Section 35 supplies scalar arithmetic and precision checks.
The [VM loops](../../../crates/prpl-vm/src/builtins_rt/num/arithmetic.rs) and [C loops](../../../crates/prpl-backend-c11/c_src/std_array_ops.c) use the same checked descriptors.
The checker rejects mixed numerical families outside explicit conversion operations.
An integer divided by a float can produce binary64. Dividing 9007199254740993 by one failed the exact conversion check.

* Seven PIR tests passed. The arithmetic test checked operand counts and source lines for seventeen operations.
  Classification retained its boolean list type. Eight generated catalog tests and all 56 editor checks passed.
* Run `python3 -B tests/hooks/test_array_shapes.py target/debug/prpl -v Arrays.test_arithmetic Arrays.test_arithmetic_rejection Arrays.test_odd_math`.
  The VM, native, optimized, LLVM and Chromium paths matched thirty outputs and rejected seventeen invalid cases.
  These included four i8 overflows, an inexact integer division input, a zero divisor, nulls and incompatible joins.
  Both neighbours of one passed the logarithm bound. The exponential of one differed by one binary64 step across providers.
  GCC with address and undefined behavior checks passed the arithmetic program.
* A negative binary32 root initially triggered F009 on a later read.
  The VM now accepts a stored NaN from a kernel. Explicit narrowing still checks representability.
* The [odd fixture](../../../tests/language/array_odd.prpl) compared seven-element arrays to individual scalar calls.
  Absolute value, square root, sine, cosine, exponential, logarithm and power matched at both widths on all five paths.
  The first math program produced [1,4,9,16,25,36,49] then [1,2,3,4,5,6,7].
* Board replay initially added four bytes to CH32V307 text.
  Excluding the hosted width check restored 25603 text bytes. All three preset checks passed with the original eight guides.

## Scalar lists and axis reductions

The original VM returned zero for `sum([1.0<m>, 2.0<m>])`. Generated C returned 9218868437227405312.
The VM also rejected the mean of [1,2,3] as empty. Native C returned 2.0.
Both accepted a result declared in seconds when adding metres.

Use the established 4,096-element binary64 tree. Start each block at positive zero and add in logical order.
Combine adjacent blocks from left to right. Carry each unpaired rightmost block unchanged to the next level.
Keep at most one pending sum per binary level. Compare the final bits to a separate materialized tree.
An empty or all-negative-zero floating sum gives positive zero. Opposite infinities give NaN.
For nonempty quantities keep one common dimension across the input and result of sum and mean. Reject differing dimensions.

Plain list sum keeps the existing empty identity 0. Empty mean fails with F004.
Integer sum checks each addition in signed 64-bit arithmetic. Integer mean converts each input to binary64 before summing.
Preserve the checks on the list method and the free function. Neither treats decimal representations as machine integers.

The [unit fixture](../../../tests/language/array_units.prpl) has SHA-256 `fbeac3b73e16e18de5e4627abb5b09de0550d1f8698198c7be175e8ac50f3c4d`.
Run `python3 -B tests/hooks/test_array_shapes.py target/debug/prpl -v Arrays.test_quantity_reductions` and `node web/test_array_shapes.mjs`.
The VM, default, optimized, LLVM and Chromium paths returned 3.0 metres and 1.5 metres.
Duration and velocity results preserved their units. Five incompatible expressions produced E012 before execution.
The [storage suite](../../../crates/prpl-stdlib/tests/array_storage.rs) passed ten tests.
The indexed sum matched a separately materialized tree at each block boundary through block 33 and both neighbours.
The VM and native paths now read list elements directly, without copying them to a floating buffer.

## Hosted array reductions

Every reduction takes an array and a zero-based axis. Remove that axis from the result.
Reducing a vector produces a rank-zero descriptor with one element. Use `num.values` to read it.
Only `cumsum` retains the axis. Inputs may be reversed, transposed or broadcast.
Validate axes, options and output byte counts before allocation. Allocate one dense result.
Reject empty reduced axes with F009 except for sum and cumulative sum.

* `sum` and `cumsum` promote integers to checked i64 and floating inputs to f64.
  Sum follows the same fixed tree as scalar lists. Cumulative sum follows a left fold starting at positive zero.
* `mean`, `var` and `std` return f64. Convert integer samples exactly before calculation.
  Use the tree mean and a second pass over squared deviations. Divide by the axis length minus the supplied integer correction.
  Reject negative corrections and nonpositive divisors. Compare finite fixture results within two binary64 steps.
  A nonfinite sample yields NaN variance and standard deviation. Mean follows IEEE addition and division.
* `min` and `max` keep the input dtype and propagate NaN. Minimum prefers negative zero and maximum prefers positive zero.
  `argmin` and `argmax` return i64 positions. Keep the first equal value or the first NaN.
* Each output reads its lane in logical order. The sum tree needs logarithmic stack space and no heap workspace.
  Cumulative sums and extrema use constant scratch per lane. Integer overflow raises F002.

## Ordering and products

Sections 22.45 through 22.50 depend on the descriptor, width and reduction contracts above.
All six read logical order through strides. They produce dense copies on hosted VM, Chromium, C11, optimized C11 and LLVM.
Device kernels and microcontroller builds reject these calls before execution.
Use separate checks for metadata and PIR, VM execution, native execution, browser replay and target refusals.

* `sort(a, axis)` retains dtype and shape. `argsort(a, axis)` returns i64 positions in the same shape.
  Order by ascending value then original position. Treat both zero signs as equal and put NaNs together last.
  Reuse one permutation buffer sized to the selected axis across all lanes.
* `unique(a)` flattens in logical order. Return two vectors named `values` and `counts`.
  Keep the first representative of each sorted group and use i64 counts. Allocate one permutation across the input.
* `quantile(a, q, axis)` removes one nonempty axis. Use a finite binary64 fraction in the closed interval [0,1].
  Interpolate sorted neighbours at q times the last position. Propagate NaN. Convert the selected endpoints exactly to f64.
  Opposite infinities interpolate to NaN. Compare finite answers within two binary64 steps.
* `dot(a, b)` takes equal length vectors and returns a scalar descriptor.
  `matmul(a, b)` multiplies the last two dimensions and broadcasts matching or singleton leading dimensions from the right.
  Both inputs need identical dtypes. Promote integers to checked i64 and floats to binary64 before multiplication.
  Sum products in the same fixed tree as reductions. An empty inner dimension gives positive zero.
  Use one dense result and no expanded inputs. Check dimensions before allocation.

Before implementation the ordering and product fixtures failed with E002 for missing methods.
Run `target/debug/prpl check --level 3` on each fixture.

## Numeric NPY exchange

Sections 22.54 and 22.55 build on the width and layout checks.
Use the [NumPy format](https://numpy.org/doc/stable/reference/generated/numpy.lib.format.html) for a byte buffer in memory.
The array module is pure. File permissions stay with the caller.
Test compiler metadata, PIR, hosted VM, Chromium and native C11, optimized C11 and LLVM separately.
Firmware and device compilation must reject both operations.

* `save(a)` returns a list of integers from 0 to 255. Write NPY 1.0 in logical row order.
  Emit a little-endian numeric descriptor, a tuple of at most eight dimensions and a header aligned to 64 bytes.
  Allocate one byte list. Traverse the source without copying its rows.
* `load(bytes)` returns a fresh dense array. Accept NPY 1.0 in row order, including big-endian numeric input.
  Check the three header fields in any order. Limit header text to 4096 bytes.
  Check the payload size against every dimension and the element width before allocating the output.
  Reject object arrays, structured records, extra bytes, unknown versions and invalid input with F009.
* Support the nine existing storage types. Preserve integers, signed zeros and finite float values exactly.
  Keep NaN classification. Use one output array and bounded header scratch.
  Compare independent NumPy reads and writes with object loading disabled.

## Axis, sorting and product checks

Sections 16.8 and 22.36 through 22.50 use [all four host modes](../../../tests/hooks/test_array_shapes.py).
The first versions reported E002 for each absent export.
The first ordering build also collided with the C dictionary comparator. The array comparator now has a distinct name.
Rebuild with `cargo build --locked -p prpl-cli`. Run `python3 -B tests/hooks/test_array_shapes.py target/debug/prpl -v`.
Compiler SHA-256 `d9307580781fe787b97d4dac3a13272c09468cc97d098209957e8b6a36487e4c` passed all 23 tests in 472.938 seconds.
The run includes generated C under ASan and UBSan, device refusals and operator recovery.

| Input under tests/language | SHA-256 | Observations |
| --- | --- | --- |
| [array_reductions.prpl](../../../tests/language/array_reductions.prpl) | `d399f2b89e30b1bd3bd679635d8e6a674576b609f3bab3ed64c6848ea585ef91` | 18 results and 14 error cases |
| [array_order.prpl](../../../tests/language/array_order.prpl) | `639c56d3a2a32727ceed2340ed8ce2bf631277a0ff1a74a74c23d5507635b8db` | 14 results including inverse indices and stable ties |
| [array_products.prpl](../../../tests/language/array_products.prpl) | `fd0499d655b950575fd2c5f8a4fa80293fe4ff8ee72724adeb46490700f2582f` | 11 results including a 2 by 3 broadcast batch |

The checker, [VM](../../../crates/prpl-vm/src/builtins_rt/num) and [C runtime](../../../crates/prpl-backend-c11/c_src) use the same public signatures.
Run `cargo test --locked -p prpl-pir --test array_layout` for the seven lowering checks.
Run `cargo test -p prpl-vm --lib extrema_pick` for signed zeros.
The [C probe](../../../tests/hooks/array_owner.c) checked both signs, first ties and the cancellation result over 4,098 elements.
Python computed reference results with statistics, prefix sums, stable indices and integer row products.
Observed median 2, counts [1,2], vector product 23 and both unchanged identity products.
The 21 ordering and product failures include invalid axes, ranks, promotions, inner sizes, batch sizes and integer overflow.
Run `node web/test_array_shapes.mjs` after rebuilding the browser module.
Chromium matched all 43 results and 35 errors. The eight catalog tests passed with the generated [lesson](../../../tests/language/modules/array.prpl).
These scalar loops establish semantics. Vector performance needs separate measurements.

## NPY checks

The [NPY fixture](../../../tests/language/array_npy.prpl) first reported E002 for both missing methods.
Its SHA-256 is `37b21690132cd8df92e368dd21b1ffb40a869bfbf28b6a87c5557c49f6eb1e2e`.
Compiler SHA-256 `a4df5a3d28711878f8a796bffc3ce61c2d1069e5e3f92c60f9c3acd4dc16af4d` passed the following checks.

* Run `cargo test --locked -p prpl-stdlib --test npy -p prpl-pir --test array_layout`.
  Both header tests and seven PIR tests passed. The compiler records the integer list result of save.
* Run `uv run --no-project --with numpy==2.2.6 python -B tests/hooks/test_array_npy.py target/debug/prpl -v`.
  Six tests passed in 110.884 seconds. The VM, native, optimized and LLVM runs matched NumPy on nine dtypes.
  The native writer returned 136 bytes with a 128-byte prefix and two little-endian i32 values [3,4].
  NumPy loaded the results with pickle disabled. Opposite byte order, signed zero, empty and scalar arrays passed.
  All four modes rejected 13 malformed inputs and then accepted the valid fixture. ASan and UBSan passed.
  The tests cover E005 static errors, E015 on firmware and E022 in device code.
* Run `node web/test_array_shapes.mjs`. Chromium read big-endian [-2,3], refused object and truncated arrays and passed the fixture.
  The generated module lesson passed the eight catalog checks. The alpha.7 replay matched all 170 commands.
* [Header validation](../../../crates/prpl-stdlib/src/array/npy.rs) and [VM exchange](../../../crates/prpl-vm/src/builtins_rt/num/npy.rs) run without NumPy.
  The [C implementation](../../../crates/prpl-backend-c11/c_src/std_array_npy.c) uses packed bytes. The VM uses integer list elements.

## 21 and 38 · Signed-byte product kernels

Two independent local builds matched at `bd229249d642072747cbc90e42df47c973491ef743f5dde21586cd342346e059`.
They still identify as alpha.7. The [fixture](../../../tests/language/product_lanes.prpl) printed `3820 658889` in the VM,
forced scalar C and all three browser modules. The normal client and both comparison modules imported zero functions.

The [Linux host replay](../../../tests/hooks/test_product_host.py) inspected `vpmaddwd` on YMM and ZMM registers and `vpdpbusd` on ZMM.
The independent loop used `imul`. The auto-vectorized object used `vpmovsxbw` and `vpmullw`.
An AMD Ryzen 7 PRO 8840HS ran [500 single-threaded pairs](../../../benchmarks/products/host.json).
The scalar reference and alternate took turns going first. Each kernel and size has ten samples.
Even lengths used 64-byte alignment. Odd lengths used offsets one and three. Times exclude process startup and input generation.

| Length | GCC host vectorization (ns) | AVX2 (ns) | AVX-512 (ns) | VNNI (ns) | Dispatch (ns) | Scalar paired with dispatch (ns) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 33 | 3.3 | 3.3 | 2.6 | 16.8 | 4.3 | 16.0 |
| 4096 | 347.1 | 113.7 | 72.5 | 46.1 | 48.0 | 1979.2 |
| 4097 | 344.4 | 118.3 | 72.2 | 75.5 | 75.9 | 1969.8 |
| 65537 | 5519.3 | 1803.3 | 1149.7 | 1222.5 | 1195.6 | 31096.4 |

These are median times per call. The wide kernel beat VNNI at both long odd sizes shown.
No dispatch threshold was changed from these local observations.
Each [guard run](../../../tests/hooks/product_host.c) checked 1,560 randomized layouts per variant against widened multiplication.
It placed both read-only buffers at opposite or matching page edges. Adjacent pages denied all access.
The caller retained downward rounding, the inexact flag and MXCSR bits. Forced scalar dispatch passed the same checks.
The separate [arithmetic checks](../../../tests/hooks/array_simd.c) passed all 417 integer and 260 ordered floating cases including accumulator boundaries.

The [cross-target replay](../../../tests/hooks/test_product_lanes.py) found NEON `smull`, `smull2`, `sadalp` and `saddlv` in the selected function.
SVE emitted `whilelo`, signed widening loads, predicated `mla` and `saddv`. These are inspection results only.
The [opt-in implementations](../../../crates/prpl-backend-c11/c_src/portable_product.c) use the declared target features. Baseline Arm keeps its portable loop.
SIMD128 emitted both halves of `i16x8.extmul` and `i32x4.extadd_pairwise_i16x8_s`.
Chromium verified 408 cases per build, including 131,073 products of −128 by −128.
The [30 browser pairs](../../../benchmarks/products/wasm.json) include ten single-threaded comparisons at each size.
At 4097 pairs the scalar median was 2925.4 ns and SIMD128 took 243.2 ns on the subsequent browser build.
Those are isolated kernel timings in a browser. They exclude preparing the arrays and entering the PRPL interpreter.

Standalone `wasm32-unknown-unknown` compilation of `tests/language/array_simd.prpl` exposed a missing `pv_std_array` definition.
The [compiled array replay](../../../web/test_compiled_arrays.mjs) now covers all fourteen array fixtures on Chromium.
Each standalone binary had zero imports and produced the VM output on two consecutive runs.
The freestanding formatter initially lost the last digits of logarithms near one.
The [decimal test](../../../crates/prpl-backend-c11/tests/wasm_digits.rs) matched Rust on 22,520 finite binary64 values under ASan and UBSan.
The next Linux builds matched at `36e6802d425f0924b44698f6e7460edf71da9bd0dc1073b587939d08ce7751b0`.
The SIMD128 replay and all five 816-case scalar providers passed on that compiler.
The scalar browser provider remains the WebAssembly VM. Compiled arrays use standalone code and Zig compiler-rt.

The [OS-state probe](../../../tests/hooks/product_os.c) injected a missing OSXSAVE flag and a missing YMM state bit.
The first case never read XCR0. Neither case entered a specialized function. Both returned −2097024.
The ordinary build recovered tier three. The [lesson](../../../docs/guides/targets-and-os.md) shows how to force the portable reference.
The Linux archives matched at `cc010fdb20fd33c93ee2ab7f3c2f88e242f087e7518bb8ae9e5d6ab42f990daa`.
The first offline check caught missing OTLP text in `docs/llms.txt`. Regeneration and the full Linux archive replay passed.
