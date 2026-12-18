//! Check dependency isolation before running any child compiler.
use super::build_dependency_cache;
use prpl_test_support::TempWorkspace;

#[test]
fn offline_flags_select_the_workspace_cache_only_before_the_separator() {
    let ws = TempWorkspace::new("offline");
    let cache = prpl_pkg::lockfile::dependency_cache(ws.path());
    for flag in ["--offline", "--frozen"] {
        assert_eq!(
            build_dependency_cache(&[flag.into()], ws.path()),
            Ok(Some(cache.clone()))
        );
        assert_eq!(
            build_dependency_cache(&["--".into(), flag.into()], ws.path()),
            Ok(None)
        );
    }
    assert_eq!(build_dependency_cache(&[], ws.path()), Ok(None));
}

#[test]
fn frozen_build_rejects_an_unlocked_package() {
    let ws = TempWorkspace::new("frozen");
    ws.write_manifest(&prpl_test_support::ManifestBuilder::new("app", "1.0.0"));
    assert!(build_dependency_cache(&["--frozen".into(), "--offline".into()], ws.path()).is_err());
    assert!(!ws.path().join("prpl.lock").exists());
}
