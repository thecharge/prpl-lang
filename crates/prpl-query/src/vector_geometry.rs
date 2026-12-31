//! Centered `HyperVec` geometry with Huber-clamped stratified Welford statistics,
//! epsilon dead-zone guarded centered cosine, fault-subspace projection, and diagonal
//! Mahalanobis residual (`Task 4.6`).
//!
//! Resolves Proof 04's `0.998` raw-cosine blind spot by subtracting corpus mean `mu`
//! prior to angular comparison, recovering `-1.0` separation on opposite-safety pairs
//! and `0.0` inside the dead-zone sphere around `mu`.

use prpl_constants::graph::{HYPERVEC_DIM, SQ8_SCALE};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Default dead-zone radius around the corpus mean to prevent quantization noise amplification.
pub const DEFAULT_CENTERED_EPS: f64 = 1e-4;
/// Default Huber clamp radius `delta` for drift-resistant Welford updates.
pub const DEFAULT_HUBER_DELTA: f64 = 2.0;
/// Default minimum per-dimension variance floor for diagonal Mahalanobis distance.
pub const DEFAULT_VAR_FLOOR: f64 = 1e-4;

/// Online 64-dim Welford running mean and variance with Huber-clamped drift protection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WelfordStats {
    /// Number of observations folded into this stratum.
    pub count: u64,
    /// Huber clamp radius (`<= 0.0` disables clamping).
    pub huber_delta: f64,
    /// Running per-dimension mean `mu`.
    pub mean: Vec<f64>,
    /// Running sum of squared deviations `M2`.
    pub m2: Vec<f64>,
}

impl Default for WelfordStats {
    fn default() -> Self {
        Self::new(DEFAULT_HUBER_DELTA)
    }
}

impl WelfordStats {
    /// Create empty Welford statistics with the given Huber clamp radius `huber_delta`.
    #[must_use]
    pub fn new(huber_delta: f64) -> Self {
        Self {
            count: 0,
            huber_delta: huber_delta.max(0.0),
            mean: vec![0.0; HYPERVEC_DIM],
            m2: vec![0.0; HYPERVEC_DIM],
        }
    }

    /// Fold one float vector into running `mu` and `M2` with Huber-clamped residual protection.
    pub fn update_f64(&mut self, x: &[f64; HYPERVEC_DIM]) {
        self.count += 1;
        #[allow(clippy::cast_precision_loss)]
        let inv_n = 1.0 / (self.count as f64);
        let clamp_active = self.count > 1 && self.huber_delta > 0.0;
        for (i, &xi) in x.iter().enumerate() {
            let raw_delta = xi - self.mean[i];
            let delta = if clamp_active {
                raw_delta.clamp(-self.huber_delta, self.huber_delta)
            } else {
                raw_delta
            };
            let effective_x = self.mean[i] + delta;
            let new_mean = self.mean[i] + delta * inv_n;
            let delta2 = effective_x - new_mean;
            self.mean[i] = new_mean;
            self.m2[i] += delta * delta2;
        }
    }

    /// Fold one quantized SQ8 vector into the running statistics.
    pub fn update_sq8(&mut self, q: &[i8; HYPERVEC_DIM]) {
        let x = dequantize_f64(q);
        self.update_f64(&x);
    }

    /// Return the fixed-size 64-dim running mean array `mu`.
    #[must_use]
    pub fn mean_array(&self) -> [f64; HYPERVEC_DIM] {
        let mut out = [0.0f64; HYPERVEC_DIM];
        for (dst, &src) in out.iter_mut().zip(self.mean.iter()) {
            *dst = src;
        }
        out
    }

    /// Return unbiased sample variance `sigma^2` (`1.0` when `count < 2`).
    #[must_use]
    pub fn variance(&self) -> [f64; HYPERVEC_DIM] {
        let mut out = [1.0f64; HYPERVEC_DIM];
        if self.count < 2 {
            return out;
        }
        #[allow(clippy::cast_precision_loss)]
        let denom = (self.count - 1) as f64;
        for (dst, &m2_i) in out.iter_mut().zip(self.m2.iter()) {
            *dst = (m2_i / denom).max(0.0);
        }
        out
    }

    /// Return per-dimension standard deviation `sigma`.
    #[must_use]
    pub fn std_dev(&self) -> [f64; HYPERVEC_DIM] {
        let var = self.variance();
        let mut out = [1.0f64; HYPERVEC_DIM];
        for (dst, &v) in out.iter_mut().zip(var.iter()) {
            *dst = v.sqrt();
        }
        out
    }
}

/// Stratified Welford statistics keyed by deterministic stratum name (e.g. crate or vec kind).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StratifiedWelford {
    /// Per-stratum Huber-clamped Welford accumulators.
    pub strata: BTreeMap<String, WelfordStats>,
    /// Huber clamp radius applied to newly created strata.
    pub huber_delta: f64,
}

impl StratifiedWelford {
    /// Create an empty stratified Welford tracker.
    #[must_use]
    pub fn new(huber_delta: f64) -> Self {
        Self {
            strata: BTreeMap::new(),
            huber_delta: huber_delta.max(0.0),
        }
    }

    /// Update the named stratum with an SQ8 vector.
    pub fn update_sq8(&mut self, stratum: &str, q: &[i8; HYPERVEC_DIM]) {
        let delta = self.huber_delta;
        self.strata
            .entry(stratum.to_string())
            .or_insert_with(|| WelfordStats::new(delta))
            .update_sq8(q);
    }

    /// Look up statistics for a stratum.
    #[must_use]
    pub fn get(&self, stratum: &str) -> Option<&WelfordStats> {
        self.strata.get(stratum)
    }
}

/// Dequantize an SQ8 vector to `f64` unit coordinates.
#[must_use]
pub fn dequantize_f64(q: &[i8; HYPERVEC_DIM]) -> [f64; HYPERVEC_DIM] {
    let scale = f64::from(SQ8_SCALE);
    let mut out = [0.0f64; HYPERVEC_DIM];
    for (dst, &v) in out.iter_mut().zip(q.iter()) {
        *dst = f64::from(v) / scale;
    }
    out
}

/// Compute mean-centered cosine similarity between two SQ8 vectors with epsilon dead-zone guard.
///
/// Returns `0.0` if either centered vector lies inside the dead-zone sphere (`||x - mu|| <= eps`),
/// preventing quantization jitter near the corpus mean from producing spurious `+/-1.0` scores.
#[must_use]
pub fn centered_cosine_sq8(
    a: &[i8; HYPERVEC_DIM],
    b: &[i8; HYPERVEC_DIM],
    mean: &[f64; HYPERVEC_DIM],
    eps: f64,
) -> f32 {
    let xa = dequantize_f64(a);
    let xb = dequantize_f64(b);
    centered_cosine_f64(&xa, &xb, mean, eps)
}

/// Compute mean-centered cosine similarity on `f64` vectors with epsilon dead-zone guard.
#[must_use]
pub fn centered_cosine_f64(
    a: &[f64; HYPERVEC_DIM],
    b: &[f64; HYPERVEC_DIM],
    mean: &[f64; HYPERVEC_DIM],
    eps: f64,
) -> f32 {
    let eps2 = eps.max(0.0) * eps.max(0.0);
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for i in 0..HYPERVEC_DIM {
        let ca = a[i] - mean[i];
        let cb = b[i] - mean[i];
        dot += ca * cb;
        na += ca * ca;
        nb += cb * cb;
    }
    if na <= eps2 || nb <= eps2 {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation)]
    {
        (dot / (na.sqrt() * nb.sqrt())).clamp(-1.0, 1.0) as f32
    }
}

/// Unit fault-subspace direction `u_f` separating faulty vs safe structural embeddings (`Task 4.6`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FaultSubspace {
    /// Unit direction vector `u_f` pointing from safe centroid toward faulty centroid.
    pub u_f: Vec<f64>,
    /// Whether a non-degenerate separation direction was learned.
    pub valid: bool,
}

impl FaultSubspace {
    /// Construct a fault subspace direction from labeled safe and faulty SQ8 corpora.
    #[must_use]
    pub fn from_labeled_sq8(safe: &[[i8; HYPERVEC_DIM]], faulty: &[[i8; HYPERVEC_DIM]]) -> Self {
        let mut safe_stats = WelfordStats::new(0.0);
        for v in safe {
            safe_stats.update_sq8(v);
        }
        let mut faulty_stats = WelfordStats::new(0.0);
        for v in faulty {
            faulty_stats.update_sq8(v);
        }
        Self::from_centroids(&safe_stats.mean_array(), &faulty_stats.mean_array())
    }

    /// Construct a normalized fault subspace direction `u_f = normalize(faulty_mu - safe_mu)`.
    #[must_use]
    pub fn from_centroids(safe_mu: &[f64; HYPERVEC_DIM], faulty_mu: &[f64; HYPERVEC_DIM]) -> Self {
        let mut dir = vec![0.0f64; HYPERVEC_DIM];
        let mut norm2 = 0.0f64;
        for i in 0..HYPERVEC_DIM {
            let d = faulty_mu[i] - safe_mu[i];
            dir[i] = d;
            norm2 += d * d;
        }
        let norm = norm2.sqrt();
        if norm <= DEFAULT_CENTERED_EPS {
            return Self {
                u_f: vec![0.0; HYPERVEC_DIM],
                valid: false,
            };
        }
        for v in &mut dir {
            *v /= norm;
        }
        Self {
            u_f: dir,
            valid: true,
        }
    }

    /// Compute signed scalar projection `(x - mean) . u_f` along the fault subspace.
    #[must_use]
    pub fn project_sq8(&self, q: &[i8; HYPERVEC_DIM], mean: &[f64; HYPERVEC_DIM]) -> f64 {
        if !self.valid {
            return 0.0;
        }
        let x = dequantize_f64(q);
        x.iter()
            .zip(mean.iter())
            .zip(self.u_f.iter())
            .map(|((&xi, &mi), &ui)| (xi - mi) * ui)
            .sum()
    }

    /// Compute orthogonal residual `(x - mean) - ((x - mean) . u_f) * u_f`.
    #[must_use]
    pub fn orthogonal_residual_sq8(
        &self,
        q: &[i8; HYPERVEC_DIM],
        mean: &[f64; HYPERVEC_DIM],
    ) -> [f64; HYPERVEC_DIM] {
        let x = dequantize_f64(q);
        let proj = self.project_sq8(q, mean);
        let mut out = [0.0f64; HYPERVEC_DIM];
        for i in 0..HYPERVEC_DIM {
            out[i] = (x[i] - mean[i]) - proj * self.u_f[i];
        }
        out
    }
}

/// Compute diagonal Mahalanobis residual `sqrt(sum_i (x_i - mu_i)^2 / max(var_i, var_floor))`.
#[must_use]
pub fn diagonal_mahalanobis_sq8(
    q: &[i8; HYPERVEC_DIM],
    stats: &WelfordStats,
    var_floor: f64,
) -> f64 {
    let x = dequantize_f64(q);
    let mu = stats.mean_array();
    let var = stats.variance();
    let floor = var_floor.max(1e-12);
    let mut sum = 0.0f64;
    for i in 0..HYPERVEC_DIM {
        let d = x[i] - mu[i];
        sum += (d * d) / var[i].max(floor);
    }
    sum.sqrt()
}

/// Map diagonal Mahalanobis residual smoothly into `[0.0, 1.0]` for anomaly ranking.
#[must_use]
pub fn normalized_mahalanobis_anomaly(
    q: &[i8; HYPERVEC_DIM],
    stats: &WelfordStats,
    var_floor: f64,
) -> f32 {
    if stats.count < 2 {
        return 0.0;
    }
    let d = diagonal_mahalanobis_sq8(q, stats, var_floor);
    #[allow(clippy::cast_precision_loss)]
    let scale = (HYPERVEC_DIM as f64).sqrt();
    #[allow(clippy::cast_possible_truncation)]
    {
        (d / (d + scale)).clamp(0.0, 1.0) as f32
    }
}
