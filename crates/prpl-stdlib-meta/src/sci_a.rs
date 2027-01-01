//! Scientific stdlib metadata (part A: fft..integrate).

/// Metadata for `std/fft`.
pub mod fft {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Public hosted transform operations.
    pub const NAMES: &[&str] = &["fft", "ifft", "rfft", "irfft"];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "fft",
            "fft.fft(real: float[], imag: float[]): record",
            "Transform equal-length real and imaginary channels. Read real and imag in ascending bin order.",
        ),
        std_m(
            "ifft",
            "fft.ifft(real: float[], imag: float[]): record",
            "Invert a full spectrum. Divide both result channels by the number of bins.",
        ),
        std_m(
            "rfft",
            "fft.rfft(values: float[]): record",
            "Transform real samples. Return real and imag from DC through the last nonnegative frequency.",
        ),
        std_m(
            "irfft",
            "fft.irfft(real: float[], imag: float[], n: int): float[]",
            "Recover n real samples. Use the original length to distinguish an odd final pair from Nyquist.",
        ),
    ];

    /// Exact call arity for both compiler and VM checks.
    #[must_use]
    pub fn arity(method: &str) -> Option<usize> {
        match method {
            "rfft" => Some(1),
            "fft" | "ifft" => Some(2),
            "irfft" => Some(3),
            _ => None,
        }
    }
}

/// Metadata for `std/fixed`.
pub mod fixed {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Exported method names for C11 codegen and catalog checks.
    pub const NAMES: &[&str] = &[
        "from_int",
        "from_float",
        "to_int",
        "to_float",
        "add",
        "sub",
        "mul",
        "div",
        "clamp",
        "relu_norm_q16",
    ];

    /// Canonical catalog entries for `std/fixed`.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "from_int",
            "fixed.from_int(n: int): int",
            "Convert an integer to Q16.16 fixed-point (saturating).",
        ),
        std_m(
            "from_float",
            "fixed.from_float(x: float): int",
            "Convert a finite float to Q16.16 fixed-point (round half away from zero).",
        ),
        std_m(
            "to_int",
            "fixed.to_int(q: int): int",
            "Convert Q16.16 fixed-point to integer via floor division by 65536.",
        ),
        std_m(
            "to_float",
            "fixed.to_float(q: int): float",
            "Convert Q16.16 fixed-point to IEEE-754 float.",
        ),
        std_m(
            "add",
            "fixed.add(a: int, b: int): int",
            "Saturating Q16.16 fixed-point addition.",
        ),
        std_m(
            "sub",
            "fixed.sub(a: int, b: int): int",
            "Saturating Q16.16 fixed-point subtraction.",
        ),
        std_m(
            "mul",
            "fixed.mul(a: int, b: int): int",
            "Exact wide Q16.16 fixed-point multiplication `(a * b) >> 16` (saturating).",
        ),
        std_m(
            "div",
            "fixed.div(a: int, b: int): int",
            "Exact wide Q16.16 fixed-point division `(a << 16) / b` (returns 0 on b == 0).",
        ),
        std_m(
            "clamp",
            "fixed.clamp(q: int, lo: int, hi: int): int",
            "Clamp Q16.16 value to closed interval [lo, hi].",
        ),
        std_m(
            "relu_norm_q16",
            "fixed.relu_norm_q16(xs: int[]): int[]",
            "Deterministic Q16.16 ReLU-Norm: clamp negatives to 0 and normalize sum to 65536.",
        ),
    ];
}

/// Metadata for `std/frame`.
pub mod frame {
    use crate::catalog::{StdMemberSpec, std_m};

    macro_rules! members {
        ($(($name:ident, $arity:literal, $signature:literal, $help:literal)),* $(,)?) => {
            /// Entry points for the native emitter.
            pub const NAMES: &[&str] = &[$(stringify!($name)),*];
            /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
                $(std_m(stringify!($name), concat!("frame.", stringify!($name), $signature), $help)),*
            ];
            /// Exact operand count checked before execution.
            pub fn arity(method: &str) -> Option<usize> {
                match method {
                    $(stringify!($name) => Some($arity),)*
                    _ => None,
                }
            }
        };
    }

    members! {
        (group_fixed,3,"(block: text, separator: text, places: int): record","Group unquoted key and fixed-point rows in first-seen order. Get groups of key, low, high, total and count in scaled integers. A bad row returns empty groups and its one-based error_row."),
        (read_parquet,2,"(bytes: int[], names: text[]): record","Read flat uncompressed Parquet with plain v1 pages. List columns in output order or use [] for all columns."),
        (to_parquet,1,"(table: record): int[]","Encode nullable columns as uncompressed Parquet bytes. Use reset_index to include row labels."),
        (rolling,6,"(table: record, name: text, width: int, min_periods: int, op: text, previous: record): record","Return result and carry frames for a trailing window. Start with head(table, 0). Pass carry to the next chunk."),
        (describe,2,"(table: record, names: text[]): record","Summarize present finite numbers with count, mean, sample deviation, minimum, quartiles and maximum."),
        (resample,6,"(table: record, time: text, name: text, unit: text, zone: text, op: text): record","Group UTC milliseconds by hour, day or month. Hour labels include the UTC offset. Give a zone name and sum, count, mean, min or max."),
        (pivot_table,5,"(table: record, index: text, columns: text, values: text, op: text): record","Turn distinct text keys into columns. Reduce repeated cells by sum, mean, min, max or count. Skip missing keys."),
        (melt,3,"(table: record, ids: text[], values: text[]): record","Stack columns with the same type in request order. Keep the identifier columns and add variable and value."),
        (apply,5,"(table: record, name: text, input_type: text, output_type: text, f: fn): record","Apply a pure scalar function to each present value in one column. Give literal input and output types."),
        (astype,3,"(table: record, name: text, dtype: text): record","Convert one column. A failed conversion identifies the column and the first bad row, counting from one."),
        (read_csv,3,"(chunks: text[], dtypes: text[], null_marker: text): record","Read CSV text chunks with a header. Give one dtype per column. Quoted newlines stay inside the field."),
        (to_csv,2,"(table: record, null_marker: text): text","Write CSV text with a header. Use reset_index to keep row labels. Pick a marker distinct from every present value."),
        (join, 3, "(left: record, right: record, how: text): record", "Match duplicate row labels using inner, left, right or outer join."),
        (merge, 4, "(left: record, right: record, names: text[], how: text): record", "Match rows on one or more columns. Rename overlapping non-key columns first."),
        (groupby, 3, "(table: record, names: text[], include_null: bool): record", "Keep first group order. Return key rows, group sizes and the grouped table."),
        (agg, 3, "(groups: record, name: text, operations: text[]): record", "Return the key columns and requested group reductions in order."),
        (sum, 2, "(groups: record, name: text): record", "Sum present entries per group with checked i64 or binary64 tree addition."),
        (mean, 2, "(groups: record, name: text): record", "Average present values as binary64. Empty groups have no mean."),
        (min, 2, "(groups: record, name: text): record", "Keep the smallest present numeric entry in each group or mark it missing."),
        (max, 2, "(groups: record, name: text): record", "Keep the largest present numeric entry in each group or mark it missing."),
        (count, 2, "(groups: record, name: text): record", "Count present entries in each group, including valid NaNs and empty text."),
        (positions, 2, "(labels: T[], key: T): int[]", "Find all positions of an index label, even across separated runs."),
        (unique, 2, "(table: record, name: text): record", "Keep each first occurrence with its original index, including one missing value."),
        (value_counts, 3, "(table: record, name: text, include_null: bool): record", "Count each value and order by decreasing count, then first appearance."),
        (sort_values, 3, "(table: record, name: text, ascending: bool): record", "Sort rows stably by one column, leaving missing values last."),
        (drop_duplicates, 3, "(table: record, names: text[], keep: text): record", "Keep first, last or none for repeated keys. Preserve input order."),
        (concat, 2, "(left: record, right: record): record", "Append rows and align columns by name. Mark absent columns missing."),
        (Index, 1, "(labels: T[]): T[]", "Keep ordered integer or text row labels, including repeats."),
        (Categorical, 2, "(values: text[], categories: text[]): record", "Encode labels as zero-based positions in the given unique category order."),
        (column, 4, "(name: text, dtype: text, data: T[], valid: bool[]): record", "Pack validity bits separately from i32, i64, f64, text or bool data. A true bit means present."),
        (new, 3, "(index: T[], names: text[], columns: record[]): record", "Align columns to the requested names and check every length against the index."),
        (values, 2, "(table: record, name: text): T[]", "Read the raw column, including placeholders. Check isna for missing rows."),
        (isna, 2, "(table: record, name: text): bool[]", "Return true for absent cells. Valid NaNs and empty strings stay present."),
        (head, 2, "(table: record, n: int): record", "Take the first n rows. A negative count excludes the last rows."),
        (tail, 2, "(table: record, n: int): record", "Take the last n rows. A negative count excludes the first rows."),
        (iloc, 3, "(table: record, start: int, stop: int): record", "Slice by position, excluding stop. Negative positions count from the end."),
        (loc, 3, "(table: record, start: T, stop: T): record", "Include both labels and contiguous repeats. Reject missing or ambiguous endpoints."),
        (filter, 2, "(table: record, mask: bool[]): record", "Keep true rows in order. Resolve missing mask entries before filtering."),
        (select, 2, "(table: record, names: text[]): record", "Project distinct columns in the requested order."),
        (drop, 2, "(table: record, name: text): record", "Remove a named column. Missing names are errors."),
        (rename, 3, "(table: record, old: text, name: text): record", "Change a column name while preserving position. Reject conflicting names."),
        (assign, 2, "(table: record, column: record): record", "Replace a column by name or append it. Match the row count."),
        (reset_index, 2, "(table: record, name: text): record", "Move labels into a new first column and renumber from zero."),
        (copy, 1, "(table: record): record", "Copy row labels, values and validity bits into a separate frame."),
        (dropna, 2, "(table: record, names: text[]): record", "Keep rows present in every selected column."),
        (fillna, 3, "(table: record, name: text, value: T): record", "Fill absent entries with a value of the column type."),
        (replace, 4, "(table: record, name: text, from: T, to: T): record", "Replace exact matches in present cells only."),
    }
}

/// Metadata for `std/inference`.
pub mod inference {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Standard statistics operations.
    pub const NAMES: &[&str] = &[
        "mean",
        "median",
        "variance",
        "stddev",
        "normal_cdf",
        "zscore",
        "pearsonr",
        "ttest_ind",
        "linregress",
        "welford",
        "mahalanobis_diag",
        "centered_cos_i8",
    ];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "mean",
            "stats.mean(xs: float[]): float",
            "Arithmetic mean using deterministic tree sum.",
        ),
        std_m(
            "median",
            "stats.median(xs: float[]): float",
            "Median value using total float ordering.",
        ),
        std_m(
            "variance",
            "stats.variance(xs: float[]): float",
            "Population variance.",
        ),
        std_m(
            "stddev",
            "stats.stddev(xs: float[]): float",
            "Population standard deviation.",
        ),
        std_m(
            "normal_cdf",
            "stats.normal_cdf(x: float): float",
            "Probability that a standard normal sample is at most x.",
        ),
        std_m(
            "zscore",
            "stats.zscore(samples: float[]): float[]",
            "Subtract the mean and divide by population standard deviation. Use at least two varying values.",
        ),
        std_m(
            "pearsonr",
            "stats.pearsonr(x: float[], y: float[]): record",
            "Compare two varying series. Return statistic, two-sided pvalue and iterations.",
        ),
        std_m(
            "ttest_ind",
            "stats.ttest_ind(x: float[], y: float[]): record",
            "Compare two independent means using Welch's test. Return statistic, df, two-sided pvalue and iterations.",
        ),
        std_m(
            "linregress",
            "stats.linregress(x: float[], y: float[]): record",
            "Fit a line. Return slope, intercept, rvalue, two-sided pvalue, stderr, intercept_stderr and iterations.",
        ),
        std_m(
            "welford",
            "stats.welford(xs: float[]): { count: int, mean: float, variance: float, stddev: float }",
            "Single-pass Welford online mean, population variance, and standard deviation.",
        ),
        std_m(
            "mahalanobis_diag",
            "stats.mahalanobis_diag(x: float[], mean: float[], var: float[]): float",
            "Diagonal Mahalanobis distance with variance floor 1e-12.",
        ),
        std_m(
            "centered_cos_i8",
            "stats.centered_cos_i8(a: int[], b: int[], mean: int[]): float",
            "Centered SQ8 cosine similarity with zero-norm dead-zone guard.",
        ),
    ];
    /// Number of inputs to a hosted operation. Earlier reductions remain available separately.
    #[must_use]
    pub fn arity(method: &str) -> Option<usize> {
        match method {
            "normal_cdf" | "zscore" | "welford" => Some(1),
            "pearsonr" | "ttest_ind" | "linregress" => Some(2),
            "mahalanobis_diag" | "centered_cos_i8" => Some(3),
            _ => None,
        }
    }
}

/// Metadata for `std/integrate`.
pub mod integrate {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Hosted integration functions.
    pub const NAMES: &[&str] = &["quad", "solve_ivp"];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "quad",
            "integrate.quad(f: fn(float): float, a: float, b: float, tolerance: float, limit: int): record",
            "Integrate f between a and b. Limit subintervals to 1 through 4096. Read value, error, intervals and evaluations.",
        ),
        std_m(
            "solve_ivp",
            "integrate.solve_ivp(f: fn(float, float): float, start: float, end: float, initial: float, tolerance: float, limit: int): record",
            "Solve y' = f(t,y) with adaptive RK45. Limit attempts to 1 through 4096. Read times, values, steps, attempts and evaluations.",
        ),
    ];
}
