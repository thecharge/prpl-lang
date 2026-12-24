//! Canonical compressed row storage and diagonally preconditioned CG.
use crate::catalog::{StdMemberSpec, std_m};

/// Operations in the native and VM dispatch tables.
pub const NAMES: &[&str] = &["csr", "matvec", "cg"];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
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

/// Maximum row count, column count or number of stored entries.
pub const LIMIT: usize = 1 << 20;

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

/// Errors visible to the caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Invalid coordinates, dimensions or CSR structure.
    Input,
    /// Nonfinite arithmetic.
    Range,
    /// Invalid solver controls.
    Control,
    /// Missing symmetry or nonpositive curvature.
    Breakdown,
    /// Reached the iteration limit.
    Convergence,
}

/// Canonical matrix. Nonempty columns are stored in increasing order for each row.
pub struct Matrix {
    rows: usize,
    cols: usize,
    pointers: Vec<usize>,
    indices: Vec<usize>,
    data: Vec<f64>,
}

/// Validated fit and measured stopping condition.
pub struct Solution {
    /// One number per column.
    pub solution: Vec<f64>,
    /// Complete CG steps.
    pub iterations: usize,
    /// Euclidean length of the explicit residual.
    pub residual: f64,
}

fn finite(x: f64) -> Result<f64, Error> {
    x.is_finite().then_some(x).ok_or(Error::Range)
}
fn size(n: usize) -> bool {
    (1..=LIMIT).contains(&n)
}
fn dot(x: &[f64], y: &[f64]) -> Result<f64, Error> {
    finite(
        x.iter()
            .zip(y)
            .map(|(a, b)| a * b)
            .fold(0.0, |acc, v| acc + v),
    )
}
fn norm(x: &[f64]) -> Result<f64, Error> {
    crate::linalg::norm(x.iter().copied()).map_err(|_| Error::Range)
}

impl Matrix {
    /// Validate and sort one private copy of the input coordinates.
    pub fn from_coordinates(
        rows: usize,
        cols: usize,
        mut items: Vec<(usize, usize, f64)>,
    ) -> Result<Self, Error> {
        if !size(rows)
            || !size(cols)
            || items.len() > LIMIT
            || items
                .iter()
                .any(|&(i, j, v)| i >= rows || j >= cols || !v.is_finite())
        {
            return Err(Error::Input);
        }
        items.sort_by_key(|&(i, j, _)| (i, j));
        let mut pointers = vec![0; rows + 1];
        let mut indices = Vec::with_capacity(items.len());
        let mut data = Vec::with_capacity(items.len());
        let mut previous = None;
        for (i, j, value) in items {
            if previous == Some((i, j)) {
                let last = data.last_mut().expect("previous entry");
                *last = finite(*last + value)?;
            } else {
                pointers[i + 1] += 1;
                indices.push(j);
                data.push(value);
                previous = Some((i, j));
            }
        }
        for i in 0..rows {
            pointers[i + 1] += pointers[i];
        }
        Ok(Self {
            rows,
            cols,
            pointers,
            indices,
            data,
        })
    }

    /// Return the three arrays in CSR order.
    #[must_use]
    pub fn parts(self) -> (Vec<usize>, Vec<usize>, Vec<f64>) {
        (self.pointers, self.indices, self.data)
    }

    /// Never trust a record that could have changed since construction.
    pub fn from_parts(
        rows: usize,
        cols: usize,
        pointers: Vec<usize>,
        indices: Vec<usize>,
        data: Vec<f64>,
    ) -> Result<Self, Error> {
        if !size(rows)
            || !size(cols)
            || data.len() > LIMIT
            || indices.len() != data.len()
            || pointers.len() != rows + 1
            || pointers[0] != 0
            || pointers[rows] != data.len()
        {
            return Err(Error::Input);
        }
        if !data.iter().all(|v| v.is_finite()) || indices.iter().any(|&j| j >= cols) {
            return Err(Error::Input);
        }
        for pair in pointers.windows(2) {
            let row = indices.get(pair[0]..pair[1]).ok_or(Error::Input)?;
            if row.windows(2).any(|p| p[0] >= p[1]) {
                return Err(Error::Input);
            }
        }
        Ok(Self {
            rows,
            cols,
            pointers,
            indices,
            data,
        })
    }

    fn row(&self, i: usize) -> std::ops::Range<usize> {
        self.pointers[i]..self.pointers[i + 1]
    }

    fn product(&self, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        for (i, value) in out.iter_mut().enumerate() {
            let mut total = 0.0;
            for k in self.row(i) {
                total += self.data[k] * x[self.indices[k]];
            }
            *value = finite(total)?;
        }
        Ok(())
    }

    /// Multiply without allocating dense matrix storage.
    pub fn matvec(&self, x: &[f64]) -> Result<Vec<f64>, Error> {
        if x.len() != self.cols || !x.iter().all(|v| v.is_finite()) {
            return Err(Error::Input);
        }
        let mut out = vec![0.0; self.rows];
        self.product(x, &mut out)?;
        Ok(out)
    }

    fn diagonal(&self) -> Result<Vec<f64>, Error> {
        let mut diagonal = vec![0.0; self.rows];
        for (i, entry) in diagonal.iter_mut().enumerate() {
            for k in self.row(i) {
                let j = self.indices[k];
                if i == j {
                    *entry = self.data[k];
                    continue;
                }
                let span = self.row(j);
                let other = self.indices[span.clone()]
                    .binary_search(&i)
                    .map_or(0.0, |offset| self.data[span.start + offset]);
                if self.data[k].partial_cmp(&other) != Some(std::cmp::Ordering::Equal) {
                    return Err(Error::Breakdown);
                }
            }
            if *entry <= 0.0 {
                return Err(Error::Breakdown);
            }
        }
        Ok(diagonal)
    }

    fn controls(&self, b: &[f64], rtol: f64, limit: usize) -> Result<(), Error> {
        if self.rows != self.cols || self.rows != b.len() || !b.iter().all(|x| x.is_finite()) {
            return Err(Error::Input);
        }
        if !(rtol > 0.0 && rtol < 1.0 && (1..=65536).contains(&limit))
            || limit > (1 << 26) / (self.rows + self.data.len())
        {
            return Err(Error::Control);
        }
        Ok(())
    }

    /// Preconditioned conjugate gradients. Confirm the true residual before accepting a solution.
    pub fn cg(&self, b: &[f64], rtol: f64, limit: usize) -> Result<Solution, Error> {
        self.controls(b, rtol, limit)?;
        let diagonal = self.diagonal()?;
        let mut solution = vec![0.0; self.rows];
        let initial = norm(b)?;
        if initial == 0.0 {
            return Ok(Solution {
                solution,
                iterations: 0,
                residual: 0.0,
            });
        }
        let mut state = Iteration {
            residual: b.to_vec(),
            scaled: vec![0.0; self.rows],
            direction: vec![0.0; self.rows],
            product: vec![0.0; self.rows],
            previous: 0.0,
        };
        let target = rtol * initial;
        for iterations in 1..=limit {
            state.step(self, &diagonal, &mut solution)?;
            if norm(&state.residual)? <= target {
                let actual = state.restart(self, b, &solution)?;
                if actual <= target {
                    return Ok(Solution {
                        solution,
                        iterations,
                        residual: actual,
                    });
                }
            }
        }
        Err(Error::Convergence)
    }
}

struct Iteration {
    residual: Vec<f64>,
    scaled: Vec<f64>,
    direction: Vec<f64>,
    product: Vec<f64>,
    previous: f64,
}

impl Iteration {
    fn update_direction(&mut self, diagonal: &[f64]) -> Result<f64, Error> {
        for (i, &d) in diagonal.iter().enumerate() {
            self.scaled[i] = finite(self.residual[i] / d)?;
        }
        let weight = dot(&self.residual, &self.scaled)?;
        if weight <= 0.0 {
            return Err(Error::Breakdown);
        }
        let beta = if self.previous == 0.0 {
            0.0
        } else {
            finite(weight / self.previous)?
        };
        for (p, &z) in self.direction.iter_mut().zip(&self.scaled) {
            *p = finite(z + beta * *p)?;
        }
        self.previous = weight;
        Ok(weight)
    }

    fn step(&mut self, a: &Matrix, diagonal: &[f64], solution: &mut [f64]) -> Result<(), Error> {
        let weight = self.update_direction(diagonal)?;
        a.product(&self.direction, &mut self.product)?;
        let curvature = dot(&self.direction, &self.product)?;
        if curvature <= 0.0 {
            return Err(Error::Breakdown);
        }
        let step = finite(weight / curvature)?;
        for (i, x) in solution.iter_mut().enumerate() {
            *x = finite(*x + step * self.direction[i])?;
            self.residual[i] = finite(self.residual[i] - step * self.product[i])?;
        }
        Ok(())
    }

    // Replace the recursive residual when roundoff hides a missed tolerance.
    fn restart(&mut self, a: &Matrix, b: &[f64], solution: &[f64]) -> Result<f64, Error> {
        a.product(solution, &mut self.product)?;
        for (i, &rhs) in b.iter().enumerate() {
            self.residual[i] = finite(rhs - self.product[i])?;
        }
        self.previous = 0.0;
        norm(&self.residual)
    }
}
