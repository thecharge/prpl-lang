//! Exact Euclidean operations on ordered rows of points.
use crate::catalog::{StdMemberSpec, std_m};
use crate::grid::{CELLS, Grid, WORK};

/// Public distance operations.
pub const NAMES: &[&str] = &["cdist", "kdtree"];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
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

/// Reject mismatches and unrepresentable distances separately.
#[derive(Debug)]
pub enum Error {
    /// Incompatible shapes or excessive work.
    Shape,
    /// Euclidean distance overflowed.
    Range,
}

/// Validate both grid dimensions before reserving output or building an index.
pub fn allowed(n: usize, m: usize, d: usize, other: usize, tree: bool) -> bool {
    crate::grid::allowed(n, d)
        && crate::grid::allowed(m, other)
        && d == other
        && d <= 256
        && n <= WORK / d / m
        && (tree || n <= CELLS / m)
}

fn distance(a: &[f64], b: &[f64]) -> Result<f64, Error> {
    crate::linalg::norm(a.iter().zip(b).map(|(x, y)| x - y)).map_err(|_| Error::Range)
}

/// Produce the flattened distance matrix in left row order.
pub fn cdist(left: &Grid, right: &Grid) -> Result<Vec<f64>, Error> {
    let (n, m) = (left.rows, right.rows);
    if !allowed(n, m, left.cols, right.cols, false) {
        return Err(Error::Shape);
    }
    let mut out = vec![0.0; n * m];
    for start in (0..n).step_by(16) {
        for block in (0..m).step_by(16) {
            for i in start..n.min(start + 16) {
                for j in block..m.min(block + 16) {
                    out[i * m + j] = distance(left.row(i), right.row(j))?;
                }
            }
        }
    }
    Ok(out)
}

// Each median owns two contiguous subtrees. Recursion depth is bounded by the row limit.
fn partition(points: &Grid, indices: &mut [usize], axis: usize) {
    if indices.len() <= 1 {
        return;
    }
    let mid = indices.len() / 2;
    indices.select_nth_unstable_by(mid, |&i, &j| {
        points.row(i)[axis]
            .partial_cmp(&points.row(j)[axis])
            .expect("finite coordinates")
            .then(i.cmp(&j))
    });
    let next = (axis + 1) % points.cols;
    partition(points, &mut indices[..mid], next);
    partition(points, &mut indices[mid + 1..], next);
}

struct Neighbor {
    index: usize,
    distance: f64,
}

impl Neighbor {
    fn visit(&mut self, points: &Grid, order: &[usize], axis: usize, q: &[f64]) {
        if order.is_empty() {
            return;
        }
        let mid = order.len() / 2;
        let index = order[mid];
        let row = points.row(index);
        // An unrepresentable distance cannot beat a finite candidate.
        let d = distance(row, q).unwrap_or(f64::INFINITY);
        if d.total_cmp(&self.distance)
            .then(index.cmp(&self.index))
            .is_lt()
        {
            self.index = index;
            self.distance = d;
        }
        let delta = q[axis] - row[axis];
        let (left, right) = (&order[..mid], &order[mid + 1..]);
        let (near, far) = if delta < 0.0 {
            (left, right)
        } else {
            (right, left)
        };
        let next = (axis + 1) % points.cols;
        self.visit(points, near, next, q);
        if delta.abs() <= self.distance {
            self.visit(points, far, next, q);
        }
    }
}

/// Search the balanced index with exact split-plane pruning and stable ties.
pub fn kdtree(points: &Grid, queries: &Grid) -> Result<(Vec<usize>, Vec<f64>), Error> {
    if !allowed(points.rows, queries.rows, points.cols, queries.cols, true) {
        return Err(Error::Shape);
    }
    let mut order: Vec<_> = (0..points.rows).collect();
    partition(points, &mut order, 0);
    let mut indices = Vec::with_capacity(queries.rows);
    let mut distances = Vec::with_capacity(queries.rows);
    for i in 0..queries.rows {
        let mut best = Neighbor {
            index: usize::MAX,
            distance: f64::INFINITY,
        };
        best.visit(points, &order, 0, queries.row(i));
        if !best.distance.is_finite() {
            return Err(Error::Range);
        }
        indices.push(best.index);
        distances.push(best.distance);
    }
    Ok((indices, distances))
}
