//! Unit/integration tests for Gate #10 (Anti-Regression & Security Invariants).

use prpl_query::gates::gate_anti_regression_invariants;
use std::fs;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let p = std::env::temp_dir().join(format!("{prefix}-{}", prpl_query::uuid_v7()));
        fs::create_dir_all(&p).expect("create tempdir");
        Self(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_file(root: &Path, rel: &str, content: &str) {
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(full, content).expect("write fixture");
}

fn valid_baseline_json() -> &'static str {
    r#"{
  "baseline_version": "1.0.0-alpha.8.8",
  "tolerances": { "rss_max_ratio": 1.05 },
  "metrics": { "gateway_peak_rss_kib": 1104.0 }
}"#
}

#[test]
fn gate10_flags_all_five_regression_classes() {
    let dir = TempDir::new("gate10-flags");
    write_file(
        dir.path(),
        "crates/prpl-backend-c11/c_src/bad.c",
        "int f(long a, long b) {\n  __int128 x = (__int128)a * b;\n  return (int)vmaxvq_u8(x);\n}\n",
    );
    write_file(
        dir.path(),
        "crates/prpl-backend-hdl/src/lower_prpl.rs",
        "let expr = lower().unwrap_or_else(|| \"1'b1\".to_owned());\n",
    );
    write_file(
        dir.path(),
        "scripts/build_pages.py",
        "try:\n    int(x)\nexcept ValueError:\n    pass\n",
    );
    write_file(
        dir.path(),
        "crates/prpl-pkg/src/fetch/signature.rs",
        "match algo {\n  \"ml-dsa-87\" => verify_mldsa(doc),\n  _ => Ok(()),\n}\n",
    );

    let mut violations = Vec::new();
    gate_anti_regression_invariants(dir.path(), &mut violations);
    let rules: Vec<&str> = violations.iter().map(|v| v.rule.as_str()).collect();
    assert!(rules.contains(&"c11_unguarded_int128"), "{rules:?}");
    assert!(
        rules.contains(&"c11_unguarded_aarch64_intrinsic"),
        "{rules:?}"
    );
    assert!(rules.contains(&"hdl_vacuous_sva_fallback"), "{rules:?}");
    assert!(rules.contains(&"pages_silent_value_error"), "{rules:?}");
    assert!(
        rules.contains(&"signature_missing_trusted_pubkeys"),
        "{rules:?}"
    );
    assert!(rules.contains(&"release_baseline_missing"), "{rules:?}");
}

#[test]
fn gate10_passes_when_all_guards_and_baseline_are_clean() {
    let dir = TempDir::new("gate10-flags");
    write_file(
        dir.path(),
        "crates/prpl-backend-c11/c_src/good.c",
        "#if defined(__SIZEOF_INT128__)\ntypedef __int128 prpl_i128;\n#endif\n#if defined(__aarch64__)\nint g(int v) { return vmaxvq_u8(v); }\n#endif\n",
    );
    write_file(
        dir.path(),
        "crates/prpl-backend-hdl/src/lower_prpl.rs",
        "let bit = if flag { \"1'b1\" } else { \"1'b0\" };\n",
    );
    write_file(dir.path(), "scripts/build_pages.py", "val = float(raw)\n");
    write_file(
        dir.path(),
        "crates/prpl-pkg/src/fetch/signature.rs",
        "match algo {\n  \"ed25519\" => verify_ed(doc, trusted_pubkeys),\n  \"ml-dsa-87\" => verify_pq(doc, trusted_pubkeys),\n  \"ed25519+ml-dsa-87\" => verify_hyb(doc, trusted_pubkeys),\n}\n",
    );
    write_file(
        dir.path(),
        "security/release_baseline.json",
        valid_baseline_json(),
    );

    let mut violations = Vec::new();
    gate_anti_regression_invariants(dir.path(), &mut violations);
    assert!(
        violations.is_empty(),
        "expected 0 violations, got: {violations:?}"
    );
}
