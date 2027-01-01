//! Scientific stdlib metadata (part C: search..spatial).

/// Metadata for `std/search`.
pub mod search {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Catalog member signatures for `std/search`.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "binary",
            "search.binary(xs: int[] | float[] | text[], target: int | float | text): int",
            "Run branchless binary search on a sorted list and return index or -1.",
        ),
        std_m(
            "lower_bound",
            "search.lower_bound(xs: int[] | float[] | text[], target: int | float | text): int",
            "Return the first index where an element is at least target.",
        ),
        std_m(
            "upper_bound",
            "search.upper_bound(xs: int[] | float[] | text[], target: int | float | text): int",
            "Return the first index where an element is greater than target.",
        ),
        std_m(
            "interp",
            "search.interp(xs: int[] | float[], target: int | float): int",
            "Run guarded interpolation search with binary fallback and return index or -1.",
        ),
        std_m(
            "eytzinger_build",
            "search.eytzinger_build(xs: int[]): int[]",
            "Rearrange a sorted int list into a prefetched Eytzinger BFS search tree.",
        ),
        std_m(
            "eytzinger",
            "search.eytzinger(tree: int[], target: int): int",
            "Search an Eytzinger tree with software prefetching and return slot index or -1.",
        ),
        std_m(
            "btree_build",
            "search.btree_build(xs: int[]): int[]",
            "Pack a sorted int list into a 64-byte cache-line 8-way static B-tree.",
        ),
        std_m(
            "btree",
            "search.btree(tree: int[], target: int): int",
            "Search an 8-way static B-tree using SIMD block compares and return slot index or -1.",
        ),
        std_m(
            "min_heap_push",
            "search.min_heap_push(heap: int[], val: int): int[]",
            "Push an integer onto a binary min-heap and return the updated heap.",
        ),
        std_m(
            "min_heap_pop",
            "search.min_heap_pop(heap: int[]): { value: int, heap: int[] }",
            "Pop the minimum integer from a binary min-heap (returns value 0 and empty heap if empty).",
        ),
        std_m(
            "topk",
            "search.topk(xs: int[], k: int): int[]",
            "Return the k largest integers in descending order using a bounded min-heap.",
        ),
    ];

    /// Exported method names for C11 codegen and catalog checks.
    pub const NAMES: &[&str] = &[
        "binary",
        "lower_bound",
        "upper_bound",
        "interp",
        "eytzinger_build",
        "eytzinger",
        "btree_build",
        "btree",
        "min_heap_push",
        "min_heap_pop",
        "topk",
    ];
}

/// Metadata for `std/signal`.
pub mod signal {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Standard method names for native code generation.
    pub const NAMES: &[&str] = &[
        "convolve",
        "fftconvolve",
        "correlate",
        "sosfilt",
        "find_peaks",
    ];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "convolve",
            "signal.convolve(x: float[], kernel: float[], mode: text): float[]",
            "Sum products directly. Choose full, same as the first input, or valid overlap.",
        ),
        std_m(
            "fftconvolve",
            "signal.fftconvolve(x: float[], kernel: float[], mode: text): float[]",
            "Use zero-padded Fourier transforms for linear convolution in full, same or valid mode.",
        ),
        std_m(
            "correlate",
            "signal.correlate(x: float[], y: float[], mode: text): float[]",
            "Reverse the second series before convolution. Full output starts at lag one minus its length.",
        ),
        std_m(
            "sosfilt",
            "signal.sosfilt(sos: float[][], x: float[], state: float[][]): record",
            "Provide six coefficients with a0 equal to one and two delays per section. Carry state into the next call and read values.",
        ),
        std_m(
            "find_peaks",
            "signal.find_peaks(x: float[]): int[]",
            "Locate interior maxima. Flat peaks use their middle index rounded down.",
        ),
    ];

    /// Exact call arity.
    #[must_use]
    pub fn arity(method: &str) -> Option<usize> {
        match method {
            "find_peaks" => Some(1),
            "convolve" | "fftconvolve" | "correlate" | "sosfilt" => Some(3),
            _ => None,
        }
    }
}

/// Metadata for `std/sort`.
pub mod sort {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Catalog member signatures for `std/sort`.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "radix",
            "sort.radix(xs: int[] | float[]): int[] | float[]",
            "Sort numbers in linear time with auto-narrowing LSD radix sort.",
        ),
        std_m(
            "radix_parallel",
            "sort.radix_parallel(xs: int[] | float[]): int[] | float[]",
            "Sort large numeric lists across multiple CPU cores with parallel radix sort.",
        ),
        std_m(
            "unstable",
            "sort.unstable(xs: int[] | float[] | text[]): int[] | float[] | text[]",
            "Sort a list in ascending order using branchless introsort.",
        ),
        std_m(
            "stable",
            "sort.stable(xs: int[] | float[] | text[]): int[] | float[] | text[]",
            "Sort a list stably while preserving equal element order.",
        ),
        std_m(
            "argsort",
            "sort.argsort(xs: int[] | float[] | text[]): int[]",
            "Return the ascending index permutation with stable tie-breaking.",
        ),
        std_m(
            "nth",
            "sort.nth(xs: int[] | float[], k: int): int | float",
            "Select the zero-indexed k-th smallest element in linear time.",
        ),
        std_m(
            "topk",
            "sort.topk(xs: int[] | float[], k: int): int[] | float[]",
            "Return the k largest elements in descending order.",
        ),
        std_m(
            "is_sorted",
            "sort.is_sorted(xs: int[] | float[] | text[]): bool",
            "Return true when a list is in non-decreasing order.",
        ),
    ];

    /// Exported method names for C11 codegen and catalog checks.
    pub const NAMES: &[&str] = &[
        "radix",
        "radix_parallel",
        "unstable",
        "stable",
        "argsort",
        "nth",
        "topk",
        "is_sorted",
    ];
}

/// Metadata for `std/sparse`.
pub mod sparse {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Operations in the native and VM dispatch tables.
    pub const NAMES: &[&str] = &["csr", "matvec", "cg"];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "csr",
            "sparse.csr(rows: int, cols: int, row: int[], col: int[], data: float[]): record",
            "Group zero-based coordinates by row. Add duplicate entries in input order. Return rows, cols, indptr, indices and data.",
        ),
        std_m(
            "matvec",
            "sparse.matvec(matrix: record, vector: float[]): float[]",
            "Multiply compressed rows by a vector with one value per column. Empty rows give zero.",
        ),
        std_m(
            "cg",
            "sparse.cg(matrix: record, b: float[], rtol: float, maxiter: int): record",
            "Solve a symmetric positive definite system with a diagonal preconditioner. Return solution, iterations and residual.",
        ),
    ];

    /// Exact positional call arity.
    #[must_use]
    pub fn arity(method: &str) -> Option<usize> {
        match method {
            "csr" => Some(5),
            "matvec" => Some(2),
            "cg" => Some(4),
            _ => None,
        }
    }
}

/// Metadata for `std/spatial`.
pub mod spatial {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Public distance operations.
    pub const NAMES: &[&str] = &["cdist", "kdtree"];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "cdist",
            "spatial.cdist(left: float[][], right: float[][]): float[][]",
            "Measure Euclidean distance from each left row to each right row. Use matching dimensions from 1 to 256.",
        ),
        std_m(
            "kdtree",
            "spatial.kdtree(points: float[][], queries: float[][]): record",
            "Find the closest point to each query. Read indices and distances in query order. Ties choose the first input row.",
        ),
    ];
}
