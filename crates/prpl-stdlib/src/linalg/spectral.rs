//! Real Jacobi rotations for reduced singular systems and symmetric eigenproblems.
use super::{Error, Matrix, finite, norm};

/// Reduced factors. Discarded singular directions have value zero.
pub struct Svd {
    /// Columns of the left orthogonal factor.
    pub u: Matrix,
    /// Singular values in descending order.
    pub s: Vec<f64>,
    /// Rows of the transposed right orthogonal factor.
    pub vt: Matrix,
    /// Number of singular values above the numerical cutoff.
    pub rank: usize,
    /// Complete sweeps including the last convergence check.
    pub sweeps: usize,
}

/// Minimum norm solution and residual for one right-hand side.
pub struct Fit {
    /// Coefficients in original column order.
    pub solution: Vec<f64>,
    /// Euclidean length of the residual.
    pub residual: f64,
    /// Number of retained directions.
    pub rank: usize,
    /// Jacobi sweeps in the decomposition.
    pub sweeps: usize,
}

/// Symmetric eigensystem.
pub struct Eigen {
    /// Eigenvalues in ascending order.
    pub values: Vec<f64>,
    /// Orthonormal eigenvectors in corresponding columns.
    pub vectors: Matrix,
    /// Complete sweeps including the last convergence check.
    pub sweeps: usize,
}

fn rotation(delta: f64, cross: f64) -> (f64, f64, f64) {
    let sign = if delta < 0.0 { -1.0 } else { 1.0 };
    let t = sign * cross / (delta.abs() + libm::sqrt(delta * delta + cross * cross));
    let c = 1.0 / libm::sqrt(1.0 + t * t);
    (c, c * t, t)
}

impl Matrix {
    fn transpose(&self) -> Self {
        let mut out = Self::zeros(self.cols, self.rows);
        for i in 0..self.rows {
            for j in 0..self.cols {
                out[(j, i)] = self[(i, j)];
            }
        }
        out
    }

    fn identity(n: usize) -> Self {
        let mut out = Self::zeros(n, n);
        for j in 0..n {
            out[(j, j)] = 1.0;
        }
        out
    }

    fn scale(&mut self) -> f64 {
        let scale = self.data.iter().fold(0.0_f64, |a, x| a.max(x.abs()));
        if scale > 0.0 {
            for x in &mut self.data {
                *x /= scale;
            }
        }
        scale
    }

    fn dot(&self, p: usize, q: usize) -> f64 {
        (0..self.rows).map(|i| self[(i, p)] * self[(i, q)]).sum()
    }

    fn swap_cols(&mut self, p: usize, q: usize) {
        for i in 0..self.rows {
            self.data.swap(i * self.cols + p, i * self.cols + q);
        }
    }

    fn rotate(&mut self, p: usize, q: usize, cosine: f64, sine: f64) {
        for i in 0..self.rows {
            let (left, other) = (self[(i, p)], self[(i, q)]);
            self[(i, p)] = cosine * left - sine * other;
            self[(i, q)] = sine * left + cosine * other;
        }
    }

    fn jacobi_pair(&mut self, right: &mut Self, p: usize, q: usize) -> bool {
        let (a, b) = (self.dot(p, p), self.dot(q, q));
        let cross = self.dot(p, q);
        if a.min(b) <= f64::EPSILON * f64::EPSILON
            || cross.abs() <= 4.0 * f64::EPSILON * libm::sqrt(a * b)
        {
            return false;
        }
        let (cosine, sine, _) = rotation((b - a) * 0.5, cross);
        self.rotate(p, q, cosine, sine);
        right.rotate(p, q, cosine, sine);
        true
    }

    fn symmetric_pair(&mut self, right: &mut Self, p: usize, q: usize) -> bool {
        let cross = self[(p, q)];
        if cross.abs() <= f64::EPSILON {
            return false;
        }
        let (cosine, sine, tangent) = rotation((self[(q, q)] - self[(p, p)]) * 0.5, cross);
        self[(p, p)] -= tangent * cross;
        self[(q, q)] += tangent * cross;
        self[(p, q)] = 0.0;
        self[(q, p)] = 0.0;
        for i in 0..self.rows {
            if i != p && i != q {
                let (left, other) = (self[(i, p)], self[(i, q)]);
                self[(i, p)] = cosine * left - sine * other;
                self[(p, i)] = self[(i, p)];
                self[(i, q)] = sine * left + cosine * other;
                self[(q, i)] = self[(i, q)];
            }
        }
        right.rotate(p, q, cosine, sine);
        true
    }

    fn sweeps(&mut self, right: &mut Self, symmetric: bool, limit: usize) -> Result<usize, Error> {
        for step in 1..=limit {
            let mut changed = false;
            for p in 0..self.cols {
                for q in p + 1..self.cols {
                    changed |= if symmetric {
                        self.symmetric_pair(right, p, q)
                    } else {
                        self.jacobi_pair(right, p, q)
                    };
                }
            }
            if !changed {
                return Ok(step);
            }
        }
        Err(Error::Convergence)
    }

    // Choose the coordinate axis with the smallest projection, then reorthogonalize.
    fn complete(&mut self, j: usize) -> Result<(), Error> {
        let mut best = f64::INFINITY;
        let mut axis = 0;
        for i in 0..self.rows {
            let weight: f64 = (0..j).map(|k| self[(i, k)] * self[(i, k)]).sum();
            if weight < best {
                best = weight;
                axis = i;
            }
            self[(i, j)] = 0.0;
        }
        self[(axis, j)] = 1.0;
        for _ in 0..2 {
            for k in 0..j {
                let projection = self.dot(k, j);
                for i in 0..self.rows {
                    self[(i, j)] -= projection * self[(i, k)];
                }
            }
        }
        let length = libm::sqrt(self.dot(j, j));
        if length == 0.0 {
            return Err(Error::Convergence);
        }
        for i in 0..self.rows {
            self[(i, j)] /= length;
        }
        Ok(())
    }

    fn singular_columns(
        &mut self,
        right: &mut Self,
        scale: f64,
    ) -> Result<(Vec<f64>, usize), Error> {
        let mut s: Vec<_> = (0..self.cols).map(|j| libm::sqrt(self.dot(j, j))).collect();
        let size = f64::from(u32::try_from(self.rows).expect("bounded matrix"));
        let cutoff = s.iter().copied().fold(0.0_f64, f64::max) * size * f64::EPSILON;
        let mut rank = 0;
        for j in 0..self.cols {
            let mut best = j;
            for k in j + 1..self.cols {
                if s[k] > s[best] {
                    best = k;
                }
            }
            s.swap(best, j);
            self.swap_cols(best, j);
            right.swap_cols(best, j);
            if s[j] > cutoff {
                for i in 0..self.rows {
                    self[(i, j)] /= s[j];
                }
                s[j] = finite(s[j] * scale)?;
                rank += 1;
            } else {
                self.complete(j)?;
                s[j] = 0.0;
            }
        }
        Ok((s, rank))
    }

    /// Compute reduced factors without forming the normal equations.
    pub fn svd(mut self) -> Result<Svd, Error> {
        let wide = self.rows < self.cols;
        if wide {
            self = self.transpose();
        }
        let scale = self.scale();
        let mut right = Self::identity(self.cols);
        let sweeps = self.sweeps(&mut right, false, 64)?;
        let (s, rank) = self.singular_columns(&mut right, scale)?;
        let (u, vt) = if wide {
            (right, self.transpose())
        } else {
            (self, right.transpose())
        };
        Ok(Svd {
            u,
            s,
            vt,
            rank,
            sweeps,
        })
    }

    /// Minimum Euclidean norm fit with a relative singular value cutoff.
    pub fn lstsq(&self, b: &[f64]) -> Result<Fit, Error> {
        if b.len() != self.rows || !b.iter().all(|x| x.is_finite()) {
            return Err(Error::Input);
        }
        let svd = self.clone().svd()?;
        let mut solution = vec![0.0; self.cols];
        for j in 0..svd.rank {
            let projection: f64 = b.iter().enumerate().map(|(i, x)| x * svd.u[(i, j)]).sum();
            let weight = finite(projection / svd.s[j])?;
            for (i, x) in solution.iter_mut().enumerate() {
                *x = finite(*x + weight * svd.vt[(j, i)])?;
            }
        }
        let errors = self
            .rows()
            .zip(b)
            .map(|(row, y)| row.iter().zip(&solution).map(|(a, x)| a * x).sum::<f64>() - y);
        let residual = norm(errors).map_err(|_| Error::Range)?;
        Ok(Fit {
            solution,
            residual,
            rank: svd.rank,
            sweeps: svd.sweeps,
        })
    }

    /// Return a complete orthonormal basis of a real symmetric matrix.
    pub fn eigh(mut self) -> Result<Eigen, Error> {
        if self.rows != self.cols {
            return Err(Error::Input);
        }
        for i in 0..self.rows {
            if (0..i)
                .any(|j| self[(i, j)].partial_cmp(&self[(j, i)]) != Some(std::cmp::Ordering::Equal))
            {
                return Err(Error::Symmetry);
            }
        }
        let scale = self.scale();
        let mut vectors = Self::identity(self.cols);
        let sweeps = self.sweeps(&mut vectors, true, 64)?;
        let mut values: Vec<_> = (0..self.rows).map(|j| self[(j, j)]).collect();
        for j in 0..self.cols {
            let mut best = j;
            for k in j + 1..self.cols {
                if values[k] < values[best] {
                    best = k;
                }
            }
            vectors.swap_cols(j, best);
            values.swap(j, best);
            values[j] = finite(values[j] * scale)?;
        }
        Ok(Eigen {
            values,
            vectors,
            sweeps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_sweeps_reject_unfinished_rotations() {
        for symmetric in [true, false] {
            let mut a = Matrix::new(2, 2, vec![2.0, 1.0, 1.0, 2.0]).unwrap();
            let mut v = Matrix::identity(2);
            assert_eq!(a.sweeps(&mut v, symmetric, 1), Err(Error::Convergence));
        }
    }
}
