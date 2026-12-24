# Proposed acceptance examples

Each row names one [task](tasks.md). Inputs use mathematical notation, zero-based indices and explicit options where applicable.
These expected observations define small tests for the proposed PRPL interfaces. They make no claim of execution or full upstream parity.
Keep the separate edge case in each task and the [qualification rules](qualification.md).
For approximate values use the frozen error policy. Check exact shapes, order, labels and errors separately.
Use independent reference programs for numerical results and parsed geometry for plots.

## Arrays

| Task | Operation | Input | Expected |
| --- | --- | --- | --- |
| 22.1 | `array` | [[1,2],[3]] | Reject unequal lengths at row 2 |
| 22.2 | `asarray` | Aligned contiguous i32 [1,2] requested as i32 | Same owner and data address |
| 22.3 | `zeros` | Shape (2,0) | Two empty rows and zero elements |
| 22.4 | `ones` | Shape (2,) in u8 | [1,1] in u8 |
| 22.5 | `full` | Fill i8 with 128 | Range error before allocation |
| 22.6 | `zeros_like` | f32 row [7,8] | f32 row [0,0] |
| 22.7 | `arange` | Start 5, stop 0, step -2 | [5,3,1] |
| 22.8 | `linspace` | 0 to 6, three points | [0,3,6] inclusive and [0,2,4] exclusive |
| 22.9 | `meshgrid` | Two x and three y values | xy shape (3,2) and ij shape (2,3) |
| 22.10 | `diag` | [4,5] at offset +1 | 3×3 with 4 at (0,1) and 5 at (1,2) |
| 22.11 | `eye` | Two rows and three columns | [[1,0,0],[0,1,0]] |
| 22.12 | `reshape` | Six elements to (2,-1) | Shape (2,3) |
| 22.13 | `transpose` | Contiguous i32 shape (2,3) | Shape (3,2), byte strides (4,12) |
| 22.14 | `ravel` | Flatten transposed [[1,2],[3,4]] in row order | [1,3,2,4] in new storage |
| 22.15 | `slice` | Reverse [2,3,5] | [5,3,2] with negative stride |
| 22.16 | `take` | Index 2 in [3,4] | Bounds error before access |
| 22.17 | `mask` | [1,2] with [true] | Reject length mismatch |
| 22.18 | `where` | [true,false], scalar 7 and [8,9] | [7,9] |
| 22.19 | `concatenate` | Vector and matrix on axis 0 | Reject rank mismatch |
| 22.20 | `stack` | Two length-three rows stacked at axis 1 | Shape (3,2) |
| 22.21 | `broadcast_to` | One value broadcast to four entries | Zero stride and refused writes |
| 22.22 | `add` | i8 127 plus 1 | Overflow without wrap |
| 22.23 | `subtract` | i8 -128 minus 1 | Overflow without wrap |
| 22.24 | `multiply` | [[2],[3]] times [4,5] | [[8,10],[12,15]] |
| 22.25 | `divide` | [3,5] divided by 2.0 | [1.5,2.5] |
| 22.26 | `power` | i8 base 2 exponent 7 | Overflow |
| 22.27 | `abs` | i8 -128 | Overflow |
| 22.28 | `sqrt` | [0,4,9] | [0,2,3] |
| 22.29 | `sin` | [0,π/2] radians | [0,1] within declared error |
| 22.30 | `cos` | [0,π] radians | [1,-1] within declared error |
| 22.31 | `exp` | [0,1] | [1,e] within declared error |
| 22.32 | `log` | [1,e] | [0,1] within declared error |
| 22.33 | `clip` | [1,3,7] clipped to 2 through 5 | [2,3,5] |
| 22.34 | `isnan` | [NaN,0] | [true,false] |
| 22.35 | `isfinite` | [0,+∞,NaN] | [true,false,false] |
| 22.36 | `sum` | [[1,2],[3,4]] along axis 0 | [4,6] |
| 22.37 | `mean` | i8 [126,127] | Floating result 126.5 |
| 22.38 | `std` | [1,3] with divisor N | 1 |
| 22.39 | `var` | [1000001,1000003] with divisor N | 1 |
| 22.40 | `min` | Empty axis without initial value | Empty reduction error |
| 22.41 | `max` | [-4,-2] | -2 |
| 22.42 | `argmin` | [3,1,1] | Index 1 |
| 22.43 | `argmax` | [3,3,1] | Index 0 |
| 22.44 | `cumsum` | [[1,2],[3,4]] along axis 1 | [[1,3],[3,7]] |
| 22.45 | `quantile` | [1,1,3,3] linear median | 2 |
| 22.46 | `sort` | Equal keys tagged b then a | Stable result keeps b before a |
| 22.47 | `argsort` | [9,2,5] | [1,2,0] |
| 22.48 | `unique` | [4,2,4] sorted with counts | Values [2,4] and counts [1,2] |
| 22.49 | `dot` | [2,3] with [4,5] | 23 |
| 22.50 | `matmul` | Two 2×2 matrices times one 2×2 identity | Both original matrices in order |
| 22.51 | `default_rng` | Two fresh streams seeded 17 | Identical first 64 words against the frozen reference |
| 22.52 | `uniform` | 1024 samples in [0,1) with seed 17 | Every value at least zero and below one |
| 22.53 | `normal` | Two standard streams seeded 17 | Identical first 64 samples against the declared algorithm |
| 22.54 | `save` | Little-endian i32 [3,4] in NPY | Independent reader returns shape (2,) and values [3,4] |
| 22.55 | `load` | Object NPY input | Refuse before decoding object payloads |

## Frames

| Task | Operation | Input | Expected |
| --- | --- | --- | --- |
| 23.3 | `read_csv` | Two quoted lines in one cell across batches | One row with the embedded newline intact |
| 23.4 | `to_csv` | Null and empty text with explicit null marker | Independent reader distinguishes both rows |
| 23.5 | `read_parquet` | Project b from two columns with b=[3,null] | Only b and its original validity bitmap |
| 23.6 | `to_parquet` | Nullable i32 [0,null] | Independent reader sees 0 and missing |
| 23.7 | `Index` | Labels [b,a,b] | Lookup b finds positions 0 and 2 |
| 23.8 | `Categorical` | Values [b,a] with categories [a,b] | Codes [1,0] |
| 23.9 | `head` | Two rows with count 5 | Both rows in order |
| 23.10 | `tail` | [1,2,3] with count -1 | [2,3] |
| 23.11 | `select` | Columns a,b requested as b,a | Columns b,a |
| 23.12 | `loc` | Labels [a,b,c] from a through b | Labels a and b |
| 23.13 | `iloc` | Positions [0,2) in three rows | First two rows |
| 23.14 | `filter` | Mask [true,null] without policy | Refuse ambiguous null |
| 23.15 | `drop` | Remove absent column z in strict mode | Unknown label z |
| 23.16 | `rename` | Rename a to existing b | Duplicate label error |
| 23.17 | `assign` | Add column y=2x for x=[1,3] | y=[2,6] |
| 23.18 | `apply` | Pure square on [2,3] | [4,9] |
| 23.19 | `astype` | Column a with text 2 and x to integer | Error at second row, column a |
| 23.20 | `reset_index` | Index [p,q] kept as a column | Index [0,1] and original labels in order |
| 23.21 | `replace` | Change 2 to 7 in [2,12] | [7,12] |
| 23.22 | `copy` | Deep copy [1,2] then overwrite first value | Original stays [1,2] |
| 23.23 | `unique` | [4,2,4] | [4,2] in appearance order |
| 23.24 | `value_counts` | [a,null,a] including missing | a occurs twice and null once |
| 23.25 | `sort_values` | Tied keys in rows p,q | Stable order p,q |
| 23.26 | `concat` | Rows {a=1} and {b=2} by column union | Rows [1,null] and [null,2] |
| 23.27 | `isna` | [null,empty text] | [true,false] |
| 23.28 | `fillna` | Nullable i32 [null,2] with fill 0 | i32 [0,2] |
| 23.29 | `dropna` | Drop missing a from rows [1,null] and [null,2] | Only [1,null] survives |
| 23.30 | `drop_duplicates` | Keys [b,a,b] keeping last | Surviving positions 1 and 2 |
| 23.31 | `groupby` | Two keys (a,null) including missing | One group with two rows |
| 23.32 | `sum` | Group [2,null,4] skipping missing | 6 |
| 23.33 | `mean` | Group [2,null,4] skipping missing | 3 |
| 23.34 | `min` | Group [2,4] | 2 |
| 23.35 | `max` | Group [null,4] skipping missing | 4 |
| 23.36 | `count` | Group [null,4] | 1 |
| 23.37 | `agg` | Group [2,4] requesting count and sum | One row with 2 and 6 |
| 23.38 | `join` | Two left and two right index labels a | Four matching pairs |
| 23.39 | `merge` | Two left and three right keys x | Six inner pairs |
| 23.40 | `pivot_table` | Duplicate cell values 2 and 4 with mean | One cell containing 3 |
| 23.41 | `melt` | One row with a=2 and b=4 | Pairs (a,2) and (b,4) in order |
| 23.42 | `rolling` | Window two on batches [1,2] and [3], minimum two | [null,1.5,2.5] for mean |
| 23.43 | `resample` | Two instants in a repeated local hour with distinct offsets | Two distinct hourly bins preserving both offsets |
| 23.44 | `describe` | [1,2,3] with linear quartiles | Count 3 and quartiles 1.5, 2 and 2.5 |

## Numerical methods

| Task | Operation | Input | Expected |
| --- | --- | --- | --- |
| 24.2 | `linalg.solve` | Rows [0,2] and [1,3], right side [4,7] | Solution [1,2] |
| 24.3 | `linalg.cholesky` | [[4,2],[2,2]] | Lower factor [[2,0],[1,1]] |
| 24.4 | `linalg.qr` | [[1,1],[0,1]] | Orthogonal Q and QR reconstructs the input |
| 24.5 | `linalg.svd` | Diagonal [3,-2] | Singular values [3,2] |
| 24.6 | `linalg.lstsq` | One row [1,1], target 2 | Minimum norm solution [1,1] |
| 24.7 | `linalg.eigh` | Identity of order two | Eigenvalues [1,1] and full eigenspace projector I |
| 24.8 | `linalg.norm` | [3e150,4e150] | 5e150 without overflow |
| 24.9 | `linalg.det` | [[0,1],[1,0]] | -1 |
| 24.10 | `fft.fft` | Five-point unit impulse at zero | Five complex ones |
| 24.11 | `fft.ifft` | Four complex ones with inverse scaling | [1,0,0,0] |
| 24.12 | `fft.rfft` | Length-five impulse at zero | Three complex ones |
| 24.13 | `fft.irfft` | Three complex ones with original length five | [1,0,0,0,0] |
| 24.14 | `signal.convolve` | [1,2] with [1,1] in full mode | [1,3,2] |
| 24.15 | `signal.fftconvolve` | [1,2] with [1,1] in full mode | [1,3,2] without circular wrap |
| 24.16 | `signal.correlate` | [1,2] against [3,4] in full mode | [4,11,6] at lags -1,0,1 |
| 24.17 | `signal.sosfilt` | Identity second-order section across [1] and [2,3] | [1,2,3] and zero final state |
| 24.18 | `signal.find_peaks` | [0,2,2,2,0] | Peak at index 2 |
| 24.19 | `optimize.brentq` | x²−2 on [1,2] | Positive square root of 2 within tolerance |
| 24.20 | `optimize.minimize` | Minimize (x−3)² over [0,2] | Bound solution 2 |
| 24.21 | `optimize.least_squares` | Residuals x−1 and x−3 | Minimizer 2 |
| 24.22 | `optimize.curve_fit` | Fit ax+b to (0,1),(1,3),(2,5) | a=2 and b=1 |
| 24.23 | `optimize.root` | Residuals x+y−3 and x−y−1 | x=2 and y=1 |
| 24.24 | `integrate.quad` | Integral of x² from 0 to 1 | One third within tolerance |
| 24.25 | `integrate.solve_ivp` | Derivative −y with initial value 1 at time 0 | At time 1 recover exp(−1) within tolerance |
| 24.26 | `interpolate.linear` | Knots (0,2),(2,6) queried at 1 | 4 |
| 24.27 | `interpolate.pchip` | Knots (0,0),(1,2),(2,3) | Exact knots and no overshoot on either segment |
| 24.28 | `sparse.csr` | Duplicate entries 2 and 3 at (0,1) | One entry 5 after coalescing |
| 24.29 | `sparse.matvec` | Rows [0,0] and [2,3] times [1,2] | [0,8] |
| 24.30 | `sparse.cg` | Positive diagonal [2,3], right side [4,9] | Solution [2,3] within residual bound |
| 24.31 | `spatial.cdist` | Euclidean distance from (0,0) to (3,4) | 5 |
| 24.32 | `spatial.kdtree` | Points [0,2,7] queried at 3 | Index 1 at distance 1 |
| 24.33 | `ndimage.gaussian_filter` | Constant image of 3 with reflected edges | All pixels remain 3 within tolerance |
| 24.34 | `ndimage.label` | Two diagonal foreground pixels | Two components under four-neighbor connectivity and one under eight |
| 24.35 | `stats.median` | [4,1,3,2] | 2.5 |
| 24.36 | `stats.pearsonr` | [1,2,3] with [3,2,1] | Coefficient -1 |
| 24.37 | `stats.ttest_ind` | [1,3] versus [0,2,4] under Welch | Statistic 0 and two-sided p=1 |
| 24.38 | `stats.normal_cdf` | Standard normal at 0 | 0.5 |
| 24.39 | `stats.zscore` | [1,3] with divisor N | [-1,1] |
| 24.40 | `stats.linregress` | x=[0,1,2] and y=[1,3,5] | Slope 2 and intercept 1 |

## Plots

| Task | Operation | Input | Expected |
| --- | --- | --- | --- |
| 25.2 | `figure` | Two by one inches at 100 dpi | Raster canvas 200×100 |
| 25.3 | `axes` | Viewport x=[0,1] with line from -1 to 2 | Visible segment clipped at 0 and 1 |
| 25.4 | `subplots` | Two rows and two columns | Four panels in row-major order |
| 25.5 | `axis` | Equal aspect with unit x and y displacements | Equal screen lengths |
| 25.6 | `xlim` | Domain [2,0] on a 100-pixel axis | x=2 maps to the left edge |
| 25.7 | `ylim` | Limits [4,4] | Expanded finite span containing 4 |
| 25.8 | `xticks` | Positions 0 and 2 labeled A and C | Exactly two matching ticks |
| 25.9 | `yticks` | Positions 1 and 2 labeled едно and две | Both labels preserved |
| 25.10 | `xlabel` | Label Time (s) | Exact text on horizontal axis and accessible description |
| 25.11 | `ylabel` | Label Height (m) | Vertical label stays within the exported bounds |
| 25.12 | `title` | Title Sofia | One visible title and matching accessible text |
| 25.13 | `text` | Centered text at data point (2,3) in the qualification viewport | Anchor at (20,70) |
| 25.14 | `legend` | Two series named A and B | Two entries in series order with correct marks |
| 25.15 | `tight_layout` | Long labels on adjacent panels | No clipping or overlap in a sufficiently large viewport |
| 25.16 | `plot` | [1,2,null,4,5] | Two disconnected line segments |
| 25.17 | `scatter` | Two points colored red and blue | Two centers with matching colors |
| 25.18 | `bar` | Heights [-2,3] | Bars on opposite sides of zero |
| 25.19 | `hist` | [0,1,2] and edges [0,1,2] | Bin counts [1,2] |
| 25.20 | `boxplot` | [0,1,2,3,100] with linear quartiles and 1.5 IQR | Whiskers 0 and 3 with outlier 100 |
| 25.21 | `imshow` | Two rows with upper origin | Row zero appears above row one |
| 25.22 | `contour` | Rows [0,1] and [0,1] at level 0.5 | One vertical segment halfway across |
| 25.23 | `errorbar` | Value 3 with error 1 | Endpoints at 2 and 4 |
| 25.24 | `fill_between` | Two valid intervals separated by missing samples | Two disjoint polygons |
| 25.25 | `scatter_matrix` | Numeric columns b and a | Four panels in b,a order |
| 25.26 | `linear_scale` | Domain [0,10] mapped to [0,100] | 3 maps to 30 and back to 3 |
| 25.27 | `log_scale` | Base ten with 1,10,100 | Equal spacing between adjacent decades |
| 25.28 | `colorbar` | Image range [1,9] | Color endpoints agree with image limits |
| 25.29 | `save_svg` | One labeled line and two samples | Parsed SVG exposes label and both coordinates |
| 25.30 | `save_png` | Uniform opaque red canvas 10×10 | Decoded image contains 100 opaque red pixels |
| 25.31 | `show` | Keyboard-opened plot followed by resize | One focused viewer with original data coordinates |
