use super::*;

#[test]
fn crate_worker_count_bounds_concurrency() {
    assert_eq!(crate_worker_count(0), 0);
    assert_eq!(crate_worker_count(1), 1);
    assert!(crate_worker_count(20) <= 2);
    assert!(crate_worker_count(20) >= 1);
}

#[test]
fn dynamic_mutastic_workers_scales_up_when_one_crate_remains() {
    assert_eq!(dynamic_mutastic_workers(8, 1, 2), 8);
    assert_eq!(dynamic_mutastic_workers(8, 2, 2), 4);
    assert_eq!(dynamic_mutastic_workers(8, 10, 2), 4);
    assert_eq!(dynamic_mutastic_workers(1, 4, 2), 1);
}

#[test]
fn temp_dir_guard_cleans_only_ephemeral_dirs() {
    let eph = std::env::temp_dir().join(format!("prpl_mut_guard_eph_{}", crate::uuid_v7()));
    let keep = std::env::temp_dir().join(format!("prpl_mut_guard_keep_{}", crate::uuid_v7()));
    std::fs::create_dir_all(&eph).unwrap();
    std::fs::create_dir_all(&keep).unwrap();
    {
        let _g1 = TempDirGuard {
            path: Some(eph.clone()),
            ephemeral: true,
        };
        let _g2 = TempDirGuard {
            path: Some(keep.clone()),
            ephemeral: false,
        };
    }
    assert!(!eph.exists());
    assert!(keep.exists());
    let _ = std::fs::remove_dir_all(&keep);
}
