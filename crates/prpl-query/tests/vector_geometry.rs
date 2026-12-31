//! Integration tests for Centered `HyperVec` geometry (`Task 4.6`).

use prpl_constants::graph::HYPERVEC_DIM;
use prpl_query::vector_embed::{cosine_sq8, quantize_sq8};
use prpl_query::vector_geometry::{
    DEFAULT_CENTERED_EPS, DEFAULT_HUBER_DELTA, DEFAULT_VAR_FLOOR, FaultSubspace, StratifiedWelford,
    WelfordStats, centered_cosine_sq8, diagonal_mahalanobis_sq8, normalized_mahalanobis_anomaly,
};

fn proof04_pair() -> ([i8; HYPERVEC_DIM], [i8; HYPERVEC_DIM]) {
    let mut u_raw = [0.0f32; HYPERVEC_DIM];
    let mut v_raw = [0.0f32; HYPERVEC_DIM];
    let shared = [10.0, 8.0, 6.0, 5.0, 4.0, 3.0, 2.0];
    for (i, &val) in shared.iter().enumerate() {
        u_raw[i] = val;
        v_raw[i] = val;
    }
    // Dimension 7: null-check guard present (1.0) vs absent (0.0)
    u_raw[7] = 1.0;
    v_raw[7] = 0.0;
    (quantize_sq8(&u_raw), quantize_sq8(&v_raw))
}

#[test]
fn vector_geometry_recovers_proof04_blind_spot_and_enforces_dead_zone() {
    let (u_safe, v_segfault) = proof04_pair();
    let raw_cos = cosine_sq8(&u_safe, &v_segfault);
    assert!(
        raw_cos > 0.99,
        "Proof 04 raw cosine must exceed 0.99, got {raw_cos}"
    );

    let mut stats = WelfordStats::new(DEFAULT_HUBER_DELTA);
    stats.update_sq8(&u_safe);
    stats.update_sq8(&v_segfault);
    let mu = stats.mean_array();

    let centered = centered_cosine_sq8(&u_safe, &v_segfault, &mu, DEFAULT_CENTERED_EPS);
    assert!(
        (centered - (-1.0)).abs() < 1e-3,
        "centered cosine on Proof 04 pair must recover -1.0, got {centered}"
    );

    // Dead-zone safety: a vector sitting at the corpus mean must return exactly 0.0
    let mut single_stats = WelfordStats::new(DEFAULT_HUBER_DELTA);
    single_stats.update_sq8(&u_safe);
    let mu_u = single_stats.mean_array();
    let dead = centered_cosine_sq8(&u_safe, &v_segfault, &mu_u, DEFAULT_CENTERED_EPS);
    assert!(
        dead.abs() < f32::EPSILON,
        "dead-zone guard must return 0.0 at mean, got {dead}"
    );
}

#[test]
fn vector_geometry_huber_clamp_protects_against_outlier_drift() {
    let mut clamped = WelfordStats::new(0.25);
    let mut unclamped = WelfordStats::new(0.0);

    let base = [0.0f64; HYPERVEC_DIM];
    for _ in 0..10 {
        clamped.update_f64(&base);
        unclamped.update_f64(&base);
    }
    let mut outlier = [0.0f64; HYPERVEC_DIM];
    outlier[0] = 100.0;
    clamped.update_f64(&outlier);
    unclamped.update_f64(&outlier);

    assert!(
        clamped.mean[0] < 0.05,
        "Huber clamp should bound mean shift, got {}",
        clamped.mean[0]
    );
    assert!(
        unclamped.mean[0] > 8.0,
        "unclamped mean should drift strongly, got {}",
        unclamped.mean[0]
    );
}

#[test]
fn vector_geometry_fault_subspace_and_mahalanobis_separate_faulty_nodes() {
    let (u_safe, v_segfault) = proof04_pair();
    let mut stratified = StratifiedWelford::new(DEFAULT_HUBER_DELTA);
    for _ in 0..4 {
        stratified.update_sq8("fn_struct_v1", &u_safe);
    }
    stratified.update_sq8("fn_struct_v1", &v_segfault);

    let stats = stratified.get("fn_struct_v1").expect("stratum present");
    let mu = stats.mean_array();

    let subspace = FaultSubspace::from_labeled_sq8(&[u_safe], &[v_segfault]);
    assert!(subspace.valid);
    let p_safe = subspace.project_sq8(&u_safe, &mu);
    let p_fault = subspace.project_sq8(&v_segfault, &mu);
    assert!(
        p_fault > p_safe,
        "faulty vector must project higher along u_f ({p_fault} vs {p_safe})"
    );

    let d_safe = diagonal_mahalanobis_sq8(&u_safe, stats, DEFAULT_VAR_FLOOR);
    let d_fault = diagonal_mahalanobis_sq8(&v_segfault, stats, DEFAULT_VAR_FLOOR);
    assert!(
        d_fault > d_safe,
        "rare faulty vector must have higher Mahalanobis residual ({d_fault} vs {d_safe})"
    );

    let anom = normalized_mahalanobis_anomaly(&v_segfault, stats, DEFAULT_VAR_FLOOR);
    assert!((0.0..=1.0).contains(&anom));
}
