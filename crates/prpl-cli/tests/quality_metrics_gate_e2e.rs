//! End-to-end integration tests for Built-in Quality/Metrics Engine, `SemVer` Breaking-Change
//! Detector, Unified Supply-Chain Gate, Architectural Layer Rules, and SARIF 2.1.0 / JSON / HTML
//! Scorecards (Tasks 15.12, 15.14, 15.15).

use prpl_test_support::ManifestBuilder;
use std::fs;
use std::process::Command;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

#[test]
#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
fn quality_gate_scorecards() {
    let ws = tempfile::tempdir().unwrap();
    fs::write(
        ws.path().join("pkg.toml"),
        ManifestBuilder::new("clean_svc", "1.0.0")
            .level(2)
            .license("MIT")
            .owner("team@example.com")
            .description("Clean quality gate fixture.")
            .raw_section("[licenses]\nallow = [\"MIT\"]\n\n[quality]\nprofile = \"standard\"")
            .build_toml(),
    )
    .unwrap();
    fs::write(
        ws.path().join("lib.prpl"),
        "export fn add(a: int, b: int): int {\n    return a + b\n}\n",
    )
    .unwrap();

    // 1. JSON scorecard passes gate.
    let json_out = Command::new(prpl_bin())
        .current_dir(ws.path())
        .args(["quality", "--gate", "--format", "json"])
        .output()
        .unwrap();
    assert!(
        json_out.status.success(),
        "json quality gate failed:\n{}",
        String::from_utf8_lossy(&json_out.stderr)
    );
    let card: serde_json::Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(card["package"], "clean_svc");
    assert_eq!(card["gate_passed"], true);
    assert_eq!(card["sqale"]["rating"], "A");

    // 2. SARIF 2.1.0 scorecard validates schema fields.
    let sarif_out = Command::new(prpl_bin())
        .current_dir(ws.path())
        .args(["quality", "--format", "sarif"])
        .output()
        .unwrap();
    assert!(sarif_out.status.success());
    let sarif: serde_json::Value = serde_json::from_slice(&sarif_out.stdout).unwrap();
    assert_eq!(sarif["version"], "2.1.0");
    assert_eq!(
        sarif["$schema"],
        "https://json.schemastore.org/sarif-2.1.0.json"
    );
    assert_eq!(sarif["runs"][0]["tool"]["driver"]["name"], "prpl quality");

    // 3. Self-contained HTML scorecard renders valid HTML5.
    let html_out = Command::new(prpl_bin())
        .current_dir(ws.path())
        .args(["quality", "--format", "html"])
        .output()
        .unwrap();
    assert!(html_out.status.success());
    let html = String::from_utf8_lossy(&html_out.stdout);
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("PRPL Quality Scorecard: clean_svc"));
    assert!(html.contains("PASS"));

    // 4. Threshold breach under --profile safety --gate exits non-zero (1).
    fs::write(
        ws.path().join("complex.prpl"),
        "fn deeply_nested(a: bool, b: bool, c: bool, xs: int[]): int {
    let mut sum = 0
    if a && b || c {
        for x in xs {
            if x > 0 {
                if x > 10 {
                    sum += x
                }
            }
        }
    }
    return sum
}
",
    )
    .unwrap();
    let fail_out = Command::new(prpl_bin())
        .current_dir(ws.path())
        .args([
            "quality",
            "--gate",
            "--profile",
            "safety",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        fail_out.status.code(),
        Some(1),
        "threshold breach must exit 1"
    );
    let fail_card: serde_json::Value = serde_json::from_slice(&fail_out.stdout).unwrap();
    assert_eq!(fail_card["gate_passed"], false);
    assert!(
        fail_card["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule_id"] == "Q001"),
        "expected Q001 cognitive complexity breach"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn semver_and_supply_chain_gate() {
    let ws = tempfile::tempdir().unwrap();
    fs::write(
        ws.path().join("pkg.toml"),
        ManifestBuilder::new("api_pkg", "1.0.0")
            .level(2)
            .license("MIT")
            .owner("team@example.com")
            .description("API semver and supply chain fixture.")
            .raw_section("[licenses]\nallow = [\"MIT\"]")
            .build_toml(),
    )
    .unwrap();
    fs::write(
        ws.path().join("lib.prpl"),
        "export fn greet(name: text): text {\n    return name\n}\n",
    )
    .unwrap();

    // Extract baseline ApiSurface JSON.
    let manifest = prpl_pkg::load_manifest(ws.path()).unwrap();
    let (loaded, _) = prpl_pkg::load_package(ws.path(), "api_pkg", false);
    let baseline = prpl_pkg::extract_api_surface(&loaded, &manifest);
    let baseline_path = ws.path().join("baseline_surface.json");
    fs::write(
        &baseline_path,
        serde_json::to_string_pretty(&baseline).unwrap(),
    )
    .unwrap();

    // Introduce a breaking change: remove `greet` export.
    fs::write(
        ws.path().join("lib.prpl"),
        "export fn greet_v2(name: text, loud: bool): text {\n    return name\n}\n",
    )
    .unwrap();

    let semver_out = Command::new(prpl_bin())
        .current_dir(ws.path())
        .args([
            "quality",
            "--gate",
            "--semver-baseline",
            baseline_path.to_str().unwrap(),
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        semver_out.status.code(),
        Some(1),
        "breaking API change must fail --gate"
    );
    let semver_card: serde_json::Value = serde_json::from_slice(&semver_out.stdout).unwrap();
    assert!(
        semver_card["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule_id"] == "SEMVER001"),
        "expected SEMVER001 breaking change finding: {semver_card}"
    );

    // Supply-chain gate: disallowed license fails closed with SC001.
    fs::write(
        ws.path().join("pkg.toml"),
        ManifestBuilder::new("api_pkg", "1.0.0")
            .level(2)
            .license("GPL-3.0")
            .owner("team@example.com")
            .description("Disallowed license fixture.")
            .raw_section("[licenses]\nallow = [\"MIT\"]\ndeny = [\"GPL-3.0\"]")
            .build_toml(),
    )
    .unwrap();
    let sc_out = Command::new(prpl_bin())
        .current_dir(ws.path())
        .args(["quality", "--gate", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(
        sc_out.status.code(),
        Some(1),
        "disallowed license must fail --gate"
    );
    let sc_card: serde_json::Value = serde_json::from_slice(&sc_out.stdout).unwrap();
    assert_eq!(sc_card["supply_chain"]["passed"], false);
    assert!(
        sc_card["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule_id"] == "SC001"),
        "expected SC001 supply-chain finding"
    );
}
