//! Private contiguous storage for bounded, two-dimensional numerical inputs.

/// Maximum cells per input or output.
pub const CELLS: usize = 1 << 20;
/// Maximum work for a hosted grid operation.
pub const WORK: usize = 1 << 26;

/// Validate the allocation shape before copying any row.
pub fn allowed(rows: usize, cols: usize) -> bool {
    (1..=65536).contains(&rows) && (1..=65536).contains(&cols) && rows * cols <= CELLS
}

/// Rectangular row-major binary64 samples.
pub struct Grid {
    pub(crate) rows: usize,
    pub(crate) cols: usize,
    pub(crate) data: Vec<f64>,
}

impl Grid {
    /// Reject mismatched shapes, empty axes, infinities and NaNs.
    pub fn new(rows: usize, cols: usize, data: Vec<f64>) -> Option<Self> {
        if !allowed(rows, cols) || data.len() != rows * cols || data.iter().any(|x| !x.is_finite())
        {
            return None;
        }
        Some(Self { rows, cols, data })
    }
    pub(crate) fn row(&self, i: usize) -> &[f64] {
        &self.data[i * self.cols..(i + 1) * self.cols]
    }
}
