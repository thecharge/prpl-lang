# Numerical acceptance before optimization

Use this table with the [provider matrix](provider_matrix.tsv). Match each method to its signature and declared targets there.
A declaration alone gives no execution or performance evidence. Each math row covers both binary64 and its `_f32` variant.
Use round-to-nearest with ties to even. Cast operands to the declared width before arithmetic. Preserve input order, units and failure behavior.
Require exact shapes, dtypes, labels, null masks, indices and order even when numerical tolerances apply.

An ulp bound counts representable steps in the target format. Require matching NaN classification and signed infinities and zeros.
For inexact nonzero subnormals preserve sign and a nonzero result within two minimum subnormals.
An exact result includes the subnormal bits. Compare finite values against independently rounded reference values.
Apply the stated error tests to the declared fixtures. They do not prove accuracy on every input.

Storage includes the result unless listed separately. Check size arithmetic before allocation.
Linear storage counts logical elements, including validity flags and referenced variable-length data.
Include runtime metadata, allocator rounding, callbacks, cached plans and provider workspace separately in measurements.
Preserve stricter limits from the individual method tests.

| Module | Operations | Accuracy or comparison | Storage and work |
| --- | --- | --- | --- |
| math | abs copysign floor ceil trunc round_even sqrt fma nextafter ldexp frexp | Exact bits and decomposition exponent. Round fused operations once. | Constant per scalar, including the two-field decomposition. |
| math | acos acosh asin asinh atan atan2 atanh cbrt cos cosh erf erfc exp exp2 expm1 gamma hypot lgamma log log10 log1p log2 pow sin sinh tan tanh | Two ulps on normal results. Use radians and preserve argument order. | Constant per scalar. Account for linked math code separately. |
| array | array zeros ones full zeros_like astype arange diag eye | Exact copied bits and integers. Reject inexact narrowing and overflow. | One dense result. Empty shapes need no payload. |
| array | asarray view reverse transpose slice meshgrid broadcast_to | Exact indexed values. Allow negative and repeated strides after bounds checks. | Share backing data. Only descriptors and axis metadata grow. |
| array | reshape ravel | Exact logical order with unchanged element count. | Share contiguous rows. Otherwise allocate one reordered buffer. |
| array | assign | Exact replacement into disjoint destinations. | Validate layout first and copy the owner once. |
| array | values take mask where concatenate stack | Exact selected values, positions and branch order. | One dense output or flat list. Avoid expanded broadcast operands. |
| array | linspace | Exact included endpoints. Absolute error at most eight epsilons times maximum endpoint magnitude plus two minimum subnormals. | One binary64 vector, constant scratch per element. |
| array | add subtract multiply abs divide | Checked integer operations, correctly rounded floating primitives. Division uses binary64 and rejects zero divisors. | One dense result and constant arithmetic scratch per element. |
| array | power sqrt sin cos exp log | Exact integer powers with overflow checks. Apply the corresponding scalar rule to floats. | One dense result, constant scratch per element. |
| array | clip isnan isfinite | Exact bounds and predicates. Preserve NaN when clipping. | One dense result or Boolean list. |
| array | sum mean var std | Fixed sum tree. Exact checked integers. Compare derived finite statistics within two binary64 steps. | One output, logarithmic reduction stack and at most 64 native partials per lane. |
| array | min max argmin argmax cumsum | First equal index or first NaN. Preserve extremal zero signs. Cumulative sums use an ordered left fold. | One output and constant scratch per lane. |
| array | sort argsort unique quantile | Stable ties and NaNs last. Exact counts and positions. Quantiles within two binary64 steps. | One permutation per active axis or entire flattened input for unique, plus outputs. |
| array | dot matmul | Checked integer products and sums. Round binary64 products separately and preserve the sum tree. | Dense result without expanded inputs. Portable panel uses 4,096 bytes. Account for optional library buffers separately. |
| array | default_rng words uniform normal | Exact seed, words and uniform bits. Normal sample error at most 2e-14 absolute, same-provider repeats bitwise. | Counter-based state, constant per output, one result vector per sample request. |
| array | quantize_sq8 | Exact saturated codes from −127 through 127. Reject invalid scales. | One output list, constant scratch per code. |
| array | save load | Exact supported NPY shape, type and payload bits including byte order. | Encoded bytes and one dense payload, plus checked header storage. |
| frame | new Index Categorical column values positions | Exact labels, types, ordering, category codes and missing positions. | Linear in labels, retained cells and requested output positions. |
| frame | read_csv to_csv | Round-trip every typed field and null position. Preserve quotes and embedded line breaks. | Input chunks, current field and row, typed output or encoded text. |
| frame | read_parquet to_parquet | Match decoded values, validity, projection and dtypes exactly. | Limit materialization to 4,194,304 cells and files to 64 MiB. |
| frame | head tail select loc iloc filter drop rename assign apply astype reset_index replace copy concat | Exact row and column order, conversions and callback results. | Linear row positions and output cells. Charge callback allocations separately. |
| frame | unique value_counts sort_values isna fillna dropna drop_duplicates | Exact stable positions, counts and missing masks. Keep present NaN separate from absence. | Linear indices, group state and output cells. |
| frame | group_fixed | Exact scaled totals and first invalid row. Reject final signed overflow. | At most 16 input partitions with linear maps and one merge map. |
| frame | groupby sum mean min max count agg | Exact group order, counts, checked sums and extrema. Use fixed tree sums and divide by present count. | Linear positions, runs and output, plus one floating vector per active group. |
| frame | join merge | Exact ordered row pairs including duplicate and missing keys. | Count matches before materializing output. Linear lookup indices plus all matches. |
| frame | pivot_table melt rolling resample describe | Exact keys, bins, boundaries, null placement and counts. Check floating summaries against the ordered scalar calculation. | Output cells plus linear positions, bins and active window. |
| plot | figure axes subplots axis xlim ylim xticks yticks xlabel ylabel title text legend tight_layout | Exact text, panel order, limits and labels. Compare parsed positions to the reference viewport. | At most 4,096 pixels per side, 64 panels, 1,024 layers and 1,048,576 entries. |
| plot | plot scatter bar hist boxplot imshow contour errorbar fill_between scatter_matrix | Exact mark counts, gaps, channel values and ordering. Check coordinates, edge intersections and tick positions on fixture canvases. | Linear retained data and emitted geometry. Use at most eight scatter-matrix columns. |
| plot | linear_scale log_scale colorbar | Match scale endpoints and inversion. Equal log intervals for consecutive decades. | Linear ticks and legend entries. |
| plot | save_svg show | Parse and compare scene geometry and accessible labels. Preserve coordinates on resize. | One serialized scene and document. Open no external viewer process. |
| plot | save_png | Exact decoded pixels and identical output bytes on declared hosts. | One RGBA canvas. Limit pixels and encoded bytes separately to 4,194,304. |
| linalg | solve | Residual infinity norm at most 32 epsilons times the sum of matrix-times-solution norms and target norm. | Private dense factor and right-hand side. Limit axes to 1,024 and products to 67,108,864. |
| linalg | det norm | Determinant relative error 2e-12 on conditioned fixtures. Exact singular zero. Norm relative error 2e-14 or two minimum subnormals. | Dense factor for determinant. Scaled norm uses constant accumulator state per pass. |
| linalg | cholesky qr | Reconstruction within 64 and 128 epsilons respectively times largest axis and largest absolute input. Check QR orthogonality at unit scale. | Private dense workspace plus reduced factors and one reflector vector. |
| linalg | svd lstsq eigh | Reconstruction and orthogonality within 256 epsilons times dimension at matching scale. Check minimum-norm solutions within 2e-11 absolute or relative. | Dense copies and factors. At most 64 sweeps. |
| fft | fft ifft rfft irfft | For input magnitude through 10,000 allow 2e-10 times max(1, input one-norm) plus 2e-12 relative per component. | Length through 1,048,576. Original vector plus two complex vectors padded to the next power covering 2n−1 and output. |
| signal | convolve correlate fftconvolve | For magnitudes through 100 and lengths through 4,096 allow 2e-8 absolute plus 2e-10 relative. | Limit full output to 1,048,576 entries and direct work to 67,108,864 products. FFT adds two padded vectors. |
| signal | sosfilt find_peaks | Samples and delays within 2e-12 absolute plus relative error. Exact plateau indices. | Two delays per section through 1,024 sections. At most half the input length in peak positions. |
| optimize | brentq | Scalar root error within 1e-9. Preserve the bracket and requested stopping tolerance. | Constant state plus callbacks, at most 1,024 iterations. |
| optimize | minimize least_squares curve_fit root | Known solutions within 1e-6 and check method-specific termination independently. Require residual convergence for roots. | At most 32 parameters, 256 residuals and 1,024 iterations. Bound dense models and five correction pairs. |
| integrate | quad solve_ivp | Analytic integral error within 1e-10. Trajectory error within 1e-8 at tolerance 1e-11. | At most 4,096 intervals or step attempts. Store interval estimates or accepted time and value pairs. |
| interpolate | linear pchip | Exact knots. Absolute error through 5e-13 times max(1, peak sample magnitude). Reject extrapolation. | Private inputs, query and result, plus one derivative per cubic knot. Limit series and queries to 1,048,576 each. |
| sparse | csr matvec | Exact indices and duplicate order. Matrix-vector error within 5e-13 absolute plus relative, integer fixtures exact. | At most 1,048,576 input entries. Sortable tuples, row pointers and output. |
| sparse | cg | Recompute true residual against the requested relative bound. Check the tridiagonal fixture at 1e-12. | Six extra vectors, at most 65,536 iterations and 67,108,864 visits. |
| spatial | cdist kdtree | Exact nearest indices with smallest-index ties. Distance error within 5e-13 absolute plus relative. | Linear private inputs and indices. Limit distances to 1,048,576 cells and coordinate visits to 67,108,864. |
| ndimage | gaussian_filter label | Filter error within 5e-13 absolute plus relative. Exact component labels and count. | Up to 1,048,576 cells, linear workspace, one separable kernel and at most 67,108,864 tap visits. |
| stats | median mean stddev variance | Exact median midpoints at range boundaries. Preserve the reference reduction order and empty results. | One private sortable copy for median. Linear inputs and reduction workspace for moments. |
| stats | pearsonr ttest_ind zscore linregress | Statistics within 5e-12 absolute or relative. Two-sided probabilities within 5e-11 relative or 1e-14 absolute. | Private copies up to 1,048,576 samples each. Limit continued fractions to 256 steps. |
| stats | normal_cdf | Relative tail error at most 5e-13 through −37. | Constant scalar workspace. |
