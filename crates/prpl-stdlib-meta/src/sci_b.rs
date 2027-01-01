//! Scientific stdlib metadata (part B: interpolate..plot).

/// Metadata for `std/interpolate`.
pub mod interpolate {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Operations in the native and VM dispatch tables.
    pub const NAMES: &[&str] = &["linear", "pchip"];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "linear",
            "interpolate.linear(x: float[], y: float[], q: float | float[]): float | float[]",
            "Interpolate between neighboring knots in increasing x order. Pass one position or a list of positions within the data range.",
        ),
        std_m(
            "pchip",
            "interpolate.pchip(x: float[], y: float[], q: float | float[]): float | float[]",
            "Use a shape-preserving cubic through the knots. Queries must lie between the first and last x.",
        ),
    ];
}

/// Metadata for `std/linalg`.
pub mod linalg {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Entries handled by the hosted native runtime.
    pub const NAMES: &[&str] = &[
        "solve", "det", "norm", "cholesky", "qr", "svd", "lstsq", "eigh",
    ];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "solve",
            "linalg.solve(a: float[][], b: float[]): float[]",
            "Solve a square system for one right-hand side with partial row pivoting.",
        ),
        std_m(
            "det",
            "linalg.det(a: float[][]): float",
            "Compute a square determinant with pivot sign and a scaled diagonal product.",
        ),
        std_m(
            "norm",
            "linalg.norm(x: float[]): float",
            "Find the Euclidean length without directly squaring the largest entries.",
        ),
        std_m(
            "cholesky",
            "linalg.cholesky(a: float[][]): float[][]",
            "Factor a symmetric positive definite matrix into a lower triangle times its transpose.",
        ),
        std_m(
            "qr",
            "linalg.qr(a: float[][]): record",
            "Return reduced factors q and r. The columns of q are orthonormal, including for rank-deficient inputs.",
        ),
        std_m(
            "svd",
            "linalg.svd(a: float[][]): record",
            "Return reduced u, s and vt, numerical rank and sweeps. Values at or below max(rows, columns) times binary64 epsilon times the largest value become zero.",
        ),
        std_m(
            "lstsq",
            "linalg.lstsq(a: float[][], b: float[]): record",
            "Fit one target vector. Return the minimum norm solution, Euclidean residual, numerical rank and sweeps using the same cutoff as svd.",
        ),
        std_m(
            "eigh",
            "linalg.eigh(a: float[][]): record",
            "Return ascending values, orthonormal vectors in columns and sweeps for a real symmetric matrix.",
        ),
    ];

    /// Exact call arity.
    #[must_use]
    pub fn arity(method: &str) -> Option<usize> {
        match method {
            "solve" | "lstsq" => Some(2),
            "det" | "norm" | "cholesky" | "qr" | "svd" | "eigh" => Some(1),
            _ => None,
        }
    }
}

/// Metadata for `std/ndimage`.
pub mod ndimage {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Public image operations.
    pub const NAMES: &[&str] = &["gaussian_filter", "label"];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "gaussian_filter",
            "ndimage.gaussian_filter(image: float[][], sigma: float, mode: text): float[][]",
            "Smooth rows and columns. Use reflect, mirror, nearest, wrap or constant zero edges. Sigma ranges from 0 to 64.",
        ),
        std_m(
            "label",
            "ndimage.label(image: float[][], connectivity: int): record",
            "Group nonzero pixels by four or eight neighbors. Read labels and count. Background pixels have label zero.",
        ),
    ];
}

/// Metadata for `std/optimize`.
pub mod optimize {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Methods registered for std/optimize.
    pub const NAMES: &[&str] = &["brentq", "minimize", "least_squares", "curve_fit", "root"];
    /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "brentq",
            "optimize.brentq(f: fn(float): float, left: float, right: float, tolerance: float, limit: int): record",
            "Bracket a zero with opposite signs at the endpoints. Read root, value, iterations and evaluations.",
        ),
        std_m(
            "minimize",
            "optimize.minimize(f: fn(float[]): float, gradient: fn(float[]): float[], start: float[], lower: float[], upper: float[], tolerance: float, limit: int): record",
            "Minimize a function inside box bounds with L-BFGS-B. Read solution, value, gradient, optimality, iterations and evaluations.",
        ),
        std_m(
            "least_squares",
            "optimize.least_squares(f: fn(float[]): float[], start: float[], tolerance: float, limit: int): record",
            "Minimize half the sum of squared residuals. Read solution, residuals, cost, optimality, iterations and evaluations.",
        ),
        std_m(
            "curve_fit",
            "optimize.curve_fit(model: fn(float, float[]): float, x: float[], y: float[], start: float[], tolerance: float, limit: int): record",
            "Fit model(x, parameters) to paired samples. Read solution, residuals, cost, optimality, iterations and evaluations.",
        ),
        std_m(
            "root",
            "optimize.root(f: fn(float[]): float[], start: float[], tolerance: float, limit: int): record",
            "Find a simultaneous zero for one residual per unknown. Read solution, residuals, cost, optimality, iterations and evaluations.",
        ),
    ];
}

/// Metadata for `std/path`.
pub mod path {
    use crate::catalog::{StdMemberSpec, std_m};

    /// Canonical method names for `std/path`.
    pub const NAMES: &[&str] = &[
        "join",
        "dirname",
        "basename",
        "ext",
        "stem",
        "normalize",
        "is_abs",
        "relative",
        "split",
        "with_ext",
        "sep",
    ];

    /// Canonical catalog entries for `std/path`.
    pub const MEMBERS: &[StdMemberSpec] = &[
        std_m(
            "join",
            "path.join(a: text, b: text): text",
            "Join two path segments; returns b if b is absolute.",
        ),
        std_m(
            "dirname",
            "path.dirname(p: text): text",
            "Return the parent directory of path p.",
        ),
        std_m(
            "basename",
            "path.basename(p: text): text",
            "Return the final path component of p.",
        ),
        std_m(
            "ext",
            "path.ext(p: text): text",
            "Return the file extension without leading dot, or empty text.",
        ),
        std_m(
            "stem",
            "path.stem(p: text): text",
            "Return the filename without its final extension.",
        ),
        std_m(
            "normalize",
            "path.normalize(p: text): text",
            "Lexically normalize slashes, '.' and '..' components.",
        ),
        std_m(
            "is_abs",
            "path.is_abs(p: text): bool",
            "Return true when p starts with '/'.",
        ),
        std_m(
            "relative",
            "path.relative(base: text, target: text): text",
            "Compute the relative path from base to target.",
        ),
        std_m(
            "split",
            "path.split(p: text): text[]",
            "Split a path into its non-empty components.",
        ),
        std_m(
            "with_ext",
            "path.with_ext(p: text, ext: text): text",
            "Return p with its file extension replaced (or removed if ext is empty).",
        ),
        std_m(
            "sep",
            "path.sep(): text",
            "Return the canonical path separator ('/').",
        ),
    ];
}

/// Metadata for `std/plot`.
pub mod plot {
    use crate::catalog::{StdMemberSpec, std_m};

    macro_rules! members {
        ($(($name:ident, $arity:literal, $signature:literal, $help:literal)),* $(,)?) => {
            /// Entry points for the native emitter.
            pub const NAMES: &[&str] = &[$(stringify!($name)),*];
            /// Catalog member specifications.
    pub const MEMBERS: &[StdMemberSpec] = &[
                $(std_m(stringify!($name), concat!("plot.", stringify!($name), $signature), $help)),*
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
        (figure,4, "(width: float, height: float, dpi: int, background: text): record", "Convert inches to pixels at the requested resolution. Supply a background such as #ffffff."),
        (subplots,3, "(scene: record, rows: int, columns: int): record", "Divide a blank canvas into panels in row order."),
        (axes,2, "(scene: record, index: int): record", "Select a panel by zero-based position. Subsequent marks use its viewport."),
        (axis,2, "(scene: record, mode: text): record", "Choose equal for square data units or auto for independent scales."),
        (xlim,3, "(scene: record, start: float, end: float): record", "Set the x domain. Reverse limits to flip it. A constant expands symmetrically."),
        (xticks,3, "(scene: record, positions: float[], labels: text[]): record", "Give one label for each x tick in display order."),
        (xlabel,2, "(scene: record, label: text): record", "Name the x axis and include its units."),
        (ylim,3, "(scene: record, start: float, end: float): record", "Set the y domain. Reverse limits to flip it. A constant expands symmetrically."),
        (yticks,3, "(scene: record, positions: float[], labels: text[]): record", "Give one label for each y tick in display order."),
        (ylabel,2, "(scene: record, label: text): record", "Name the y axis and include its units."),
        (title,2, "(scene: record, label: text): record", "Give the current panel a heading and accessible name."),
        (text,4, "(scene: record, x: float, y: float, label: text): record", "Center a note at a data coordinate."),
        (legend,1, "(scene: record): record", "List named series in drawing order."),
        (tight_layout,1, "(scene: record): record", "Reserve margins for adjacent panel labels."),
        (plot,5, "(scene: record, x: float[], y: float?[], name: text, color: text): record", "Connect samples in order. A null value breaks the line."),
        (scatter,5, "(scene: record, x: float[], y: float[], name: text, colors: text[]): record", "Color each point individually."),
        (bar,5, "(scene: record, x: float[], y: float[], name: text, color: text): record", "Draw bars from zero to signed heights."),
        (hist,5, "(scene: record, samples: float[], edges: float[], name: text, color: text): record", "Count samples between consecutive edges. Include the last endpoint."),
        (boxplot,4, "(scene: record, samples: float[], name: text, color: text): record", "Show linear quartiles and points beyond the 1.5 IQR fences."),
        (imshow,4, "(scene: record, grid: float[][], low: float, high: float): record", "Paint a rectangular grid from its top row down."),
        (contour,5, "(scene: record, grid: float[][], level: float, name: text, color: text): record", "Trace one level through a rectangular grid with linear edge interpolation."),
        (errorbar,6, "(scene: record, x: float[], y: float[], error: float[], name: text, color: text): record", "Draw symmetric vertical errors. Supply a nonnegative amount per point."),
        (fill_between,6, "(scene: record, x: float[], lower: float?[], upper: float?[], name: text, color: text): record", "Fill consecutive valid intervals. A missing bound starts a gap."),
        (scatter_matrix,3, "(scene: record, table: record, names: text[]): record", "Compare numeric columns in the requested order. Skip missing pairs."),
        (linear_scale,6, "(value: float, low: float, high: float, start: float, end: float, inverse: bool): float", "Map between data and screen coordinates linearly. Pass true to invert."),
        (log_scale,6, "(value: float, low: float, high: float, start: float, end: float, inverse: bool): float", "Map between data and screen coordinates using positive logarithmic domains. Pass true to invert."),
        (colorbar,1, "(scene: record): record", "Label the image color scale at both endpoints."),
        (save_svg,1, "(scene: record): text", "Return a standalone accessible vector drawing as text."),
        (save_png,1, "(scene: record): int[]", "Return a lossless RGBA image as PNG bytes."),
        (show,1, "(scene: record): text", "Prepare an interactive HTML viewer with a keyboard control and data table."),
    }
}
