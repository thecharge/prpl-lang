//! Portable binary64 dense linear algebra on bounded private copies.
use crate::catalog::{StdMemberSpec, std_m};
use std::ops::{Index, IndexMut};

mod spectral;
pub use spectral::{Eigen, Fit, Svd};

/// Entries handled by the hosted native runtime.
pub const NAMES: &[&str] = &[
    "solve", "det", "norm", "cholesky", "qr", "svd", "lstsq", "eigh",
];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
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

impl Matrix {
    fn reflect(&mut self, vector: &[f64], tau: f64, k: usize, first: usize) -> Result<(), Error> {
        if tau == 0.0 {
            return Ok(());
        }
        for j in first..self.cols {
            let mut dot = self[(k, j)];
            for i in k + 1..self.rows {
                dot += vector[i] * self[(i, j)];
            }
            dot = finite(dot * tau)?;
            self[(k, j)] = finite(self[(k, j)] - dot)?;
            for i in k + 1..self.rows {
                self[(i, j)] = finite(self[(i, j)] - vector[i] * dot)?;
            }
        }
        Ok(())
    }

    fn reflector(&mut self, k: usize, vector: &mut [f64]) -> Result<f64, Error> {
        let length = norm((k..self.rows).map(|i| self[(i, k)]))?;
        if length == 0.0 {
            return Ok(0.0);
        }
        let sign = if self[(k, k)] < 0.0 { -1.0 } else { 1.0 };
        let alpha = self[(k, k)] / length;
        for i in k + 1..self.rows {
            vector[i] = (self[(i, k)] / length) / (alpha + sign);
            self[(i, k)] = vector[i];
        }
        self[(k, k)] = -sign * length;
        let tau = 1.0 + alpha.abs();
        self.reflect(vector, tau, k, k + 1)?;
        Ok(tau)
    }

    /// Reduced Householder QR. Store each reflector in the unused triangle.
    pub fn qr(mut self) -> Result<(Self, Self), Error> {
        let size = self.rows.min(self.cols);
        let mut vector = vec![0.0; self.rows];
        let mut tau = Vec::with_capacity(size);
        for k in 0..size {
            tau.push(self.reflector(k, &mut vector)?);
        }
        let mut q = Self::zeros(self.rows, size);
        for k in (0..size).rev() {
            q[(k, k)] = 1.0;
            for i in k + 1..self.rows {
                vector[i] = self[(i, k)];
                self[(i, k)] = 0.0;
            }
            q.reflect(&vector, tau[k], k, k)?;
        }
        self.rows = size;
        self.data.truncate(size * self.cols);
        Ok((q, self))
    }
}

/// Shape, domain and numerical failures have different repairs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Invalid or unsupported shape or sample.
    Input,
    /// Zero pivot.
    Singular,
    /// Cholesky needs symmetry and positive pivots.
    Positive,
    /// Symmetric eigenproblem needs exact symmetry.
    Symmetry,
    /// Reached the sweep limit.
    Convergence,
    /// Arithmetic outside the finite range.
    Range,
}

/// Bound private matrix storage and the work of one cubic decomposition.
#[must_use]
pub fn allowed(rows: usize, cols: usize) -> bool {
    (1..=1024).contains(&rows)
        && (1..=1024).contains(&cols)
        && rows * cols * rows.min(cols) <= 1 << 26
}

fn finite(x: f64) -> Result<f64, Error> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(Error::Range)
    }
}

/// Scale each square relative to the largest absolute value seen so far.
pub fn norm(values: impl IntoIterator<Item = f64>) -> Result<f64, Error> {
    let mut scale = 0.0;
    let mut sum = 1.0;
    for value in values {
        if !value.is_finite() {
            return Err(Error::Input);
        }
        let x = value.abs();
        if x > scale {
            let ratio = scale / x;
            sum = 1.0 + sum * ratio * ratio;
            scale = x;
        } else if x > 0.0 {
            let ratio = x / scale;
            sum += ratio * ratio;
        }
    }
    finite(scale * libm::sqrt(sum))
}

/// Private row-major workspace. Each public decomposition consumes its input.
#[derive(Clone, Debug)]
pub struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}

impl Index<(usize, usize)> for Matrix {
    type Output = f64;
    fn index(&self, (i, j): (usize, usize)) -> &f64 {
        &self.data[i * self.cols + j]
    }
}
impl IndexMut<(usize, usize)> for Matrix {
    fn index_mut(&mut self, (i, j): (usize, usize)) -> &mut f64 {
        &mut self.data[i * self.cols + j]
    }
}

impl Matrix {
    /// Validate the complete shape and payload before factorization.
    pub fn new(rows: usize, cols: usize, data: Vec<f64>) -> Result<Self, Error> {
        if !allowed(rows, cols) || rows * cols != data.len() || !data.iter().all(|v| v.is_finite())
        {
            return Err(Error::Input);
        }
        Ok(Self { rows, cols, data })
    }
    fn zeros(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            data: vec![0.0; rows * cols],
        }
    }
    /// Borrow each result row without allocating a new matrix.
    pub fn rows(&self) -> impl Iterator<Item = &[f64]> {
        self.data.chunks_exact(self.cols)
    }

    fn pivot(&mut self, k: usize) -> usize {
        let mut best = k;
        for row in k + 1..self.rows {
            if self[(row, k)].abs() > self[(best, k)].abs() {
                best = row;
            }
        }
        if k != best {
            for j in 0..self.cols {
                self.data.swap(k * self.cols + j, best * self.cols + j);
            }
        }
        best
    }

    fn eliminate(&mut self, k: usize, mut rhs: Option<&mut [f64]>) -> Result<(), Error> {
        for i in k + 1..self.rows {
            let factor = self[(i, k)] / self[(k, k)];
            self[(i, k)] = factor;
            for j in k + 1..self.cols {
                self[(i, j)] = finite(self[(i, j)] - factor * self[(k, j)])?;
            }
            if let Some(b) = rhs.as_deref_mut() {
                b[i] = finite(b[i] - factor * b[k])?;
            }
        }
        Ok(())
    }

    /// Solve a square system by partial pivoting and back substitution.
    pub fn solve(mut self, mut rhs: Vec<f64>) -> Result<Vec<f64>, Error> {
        if self.rows != self.cols || rhs.len() != self.rows || !rhs.iter().all(|x| x.is_finite()) {
            return Err(Error::Input);
        }
        for k in 0..self.cols {
            rhs.swap(k, self.pivot(k));
            if self[(k, k)] == 0.0 {
                return Err(Error::Singular);
            }
            self.eliminate(k, Some(&mut rhs))?;
        }
        for i in (0..self.rows).rev() {
            let mut value = rhs[i];
            for j in i + 1..self.cols {
                value -= self[(i, j)] * rhs[j];
            }
            rhs[i] = finite(value / self[(i, i)])?;
        }
        Ok(rhs)
    }

    /// Compute the signed LU diagonal product without intermediate exponent overflow.
    pub fn determinant(mut self) -> Result<f64, Error> {
        if self.rows != self.cols {
            return Err(Error::Input);
        }
        let mut product = 1.0;
        let mut exponent = 0;
        for k in 0..self.cols {
            if self.pivot(k) != k {
                product = -product;
            }
            if self[(k, k)] == 0.0 {
                return Ok(0.0);
            }
            let (fraction, shift) = libm::frexp(self[(k, k)]);
            let (next, adjust) = libm::frexp(product * fraction);
            exponent += shift + adjust;
            product = next;
            self.eliminate(k, None)?;
        }
        finite(libm::ldexp(product, exponent))
    }

    /// Return the lower Cholesky factor.
    pub fn cholesky(mut self) -> Result<Self, Error> {
        if self.rows != self.cols {
            return Err(Error::Input);
        }
        for i in 0..self.rows {
            for j in 0..=i {
                if self[(i, j)].partial_cmp(&self[(j, i)]) != Some(std::cmp::Ordering::Equal) {
                    return Err(Error::Positive);
                }
                let mut value = self[(i, j)];
                for k in 0..j {
                    value -= self[(i, k)] * self[(j, k)];
                }
                self[(i, j)] = if i == j {
                    if finite(value)? <= 0.0 {
                        return Err(Error::Positive);
                    }
                    libm::sqrt(value)
                } else {
                    self[(j, i)] = 0.0;
                    finite(value / self[(j, j)])?
                };
            }
        }
        Ok(self)
    }
}
