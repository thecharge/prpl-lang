//! Check dependency isolation before running any child compiler.
use super::build_dependency_cache;
use super::needs_profile_otel;
use super::policy::has_c11_only_hardening;
use super::wasm::check_wasm_cli_gate;
use prpl_syntax::ast::{Item, Program};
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

#[test]
fn needs_profile_otel_covers_full_eight_row_truth_table() {
    for is_native in [false, true] {
        for has_slots in [false, true] {
            for otel_on in [false, true] {
                let profile = if is_native {
                    Some("native")
                } else {
                    Some("embedded")
                };
                let args: Vec<String> = if has_slots {
                    vec!["--slots".into()]
                } else {
                    vec!["--optimize".into()]
                };
                let mode = if otel_on { "stderr" } else { "off" };
                let expected = is_native || has_slots || otel_on;
                assert_eq!(
                    needs_profile_otel(profile, &args, mode),
                    expected,
                    "native={is_native} slots={has_slots} otel={otel_on}"
                );
            }
        }
    }
    assert!(!needs_profile_otel(None, &[], "off"));
}

#[test]
fn has_c11_only_hardening_distinguishes_ordinary_hardening_and_manifest_dirs() {
    let plain_dir = TempWorkspace::new("hardening_plain");
    let ordinary = vec!["--optimize".into(), "--level".into(), "3".into()];
    assert!(!has_c11_only_hardening(plain_dir.path(), &ordinary));

    for flag in [
        "--sandbox",
        "--allow-net",
        "--allow-fs-write",
        "--fips",
        "--slots",
        "--sanitize",
        "--shared",
        "--emit-c",
        "--container",
        "--tls",
        "--mcu",
        "--profile",
    ] {
        let args = vec!["--optimize".into(), flag.into()];
        assert!(has_c11_only_hardening(plain_dir.path(), &args), "{flag}");
    }

    let manifest_dir = TempWorkspace::new("hardening_manifest");
    manifest_dir.write_manifest(&prpl_test_support::ManifestBuilder::new("app", "1.0.0"));
    assert!(has_c11_only_hardening(manifest_dir.path(), &ordinary));
}

#[test]
fn check_wasm_cli_gate_accepts_supported_and_rejects_unsupported_std_imports() {
    let path = std::path::Path::new("wasm_gate.prpl");
    let use_item = |mod_path: &str| Item::Use {
        path: mod_path.into(),
        alias: None,
        line: 1,
        path_span: prpl_diag::Span::default(),
    };
    let valid = Program {
        items: vec![use_item("std/math")],
    };
    assert_eq!(check_wasm_cli_gate(&valid, path, "wasm32-wasip1"), Ok(()));

    let unsupported = Program {
        items: vec![use_item("std/net")],
    };
    assert_eq!(
        check_wasm_cli_gate(&unsupported, path, "wasm32-unknown-unknown"),
        Err(3)
    );
}
