//! Integration tests for `CycloneDX` 1.6 CBOM (`prpl audit --cbom <out.cdx.json>`, Task 11.16).

use std::path::Path;
use std::process::Command;

fn write_cbom_fixture(dir: &Path) {
    let manifest_lines = [
        "[package]",
        "name = \"cbom_demo\"",
        "version = \"1.2.3\"",
        "license = \"MIT\"",
        "owner = \"sec@prpl.dev\"",
        "description = \"Demo package for CBOM testing.\"",
        "[security]",
        "crypto_profile = \"pqc-hybrid\"",
        "[capabilities]",
        "net = true",
    ];
    std::fs::write(dir.join("pkg.toml"), manifest_lines.join("\n") + "\n").expect("write pkg.toml");
    let src_lines = [
        "use `std/pqc`",
        "use `std/crypto`",
        "use `std/http`",
        "fn main(): int {",
        "    let k = pqc.mlkem1024_keygen(`00`, `11`) or { ek: ``, dk: `` }",
        "    let d = pqc.mldsa87_keygen(`22`) or { pk: ``, sk: `` }",
        "    let c = crypto.ed25519_keygen() or { pk: ``, sk: `` }",
        "    let u = `https://example.com`",
        "    return 0",
        "}",
    ];
    std::fs::write(dir.join("main.prpl"), src_lines.join("\n") + "\n").expect("write main.prpl");
}

#[test]
fn cbom_cyclonedx_1_6_detects_pqc_classical_and_tls_assets() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_cbom_fixture(dir.path());
    let out_path = dir.path().join("out.cdx.json");
    let status = Command::new(env!("CARGO_BIN_EXE_prpl"))
        .args([
            "audit",
            "--cbom",
            out_path.to_str().expect("utf8 path"),
            dir.path().to_str().expect("utf8 dir"),
        ])
        .status()
        .expect("run prpl audit --cbom");
    assert!(status.success(), "prpl audit --cbom failed: {status}");

    let raw = std::fs::read_to_string(&out_path).expect("read cbom");
    let doc: serde_json::Value = serde_json::from_str(&raw).expect("valid JSON");
    assert_eq!(doc["bomFormat"], "CycloneDX");
    assert_eq!(doc["specVersion"], "1.6");
    assert_eq!(doc["metadata"]["component"]["name"], "cbom_demo");

    let comps = doc["components"].as_array().expect("components array");
    let refs: Vec<&str> = comps.iter().filter_map(|c| c["bom-ref"].as_str()).collect();
    assert!(refs.contains(&"crypto/ml-kem-1024"));
    assert!(refs.contains(&"crypto/ml-dsa-87"));
    assert!(refs.contains(&"crypto/ed25519"));
    assert!(refs.contains(&"protocol/tls"));

    let mlkem = comps
        .iter()
        .find(|c| c["bom-ref"] == "crypto/ml-kem-1024")
        .unwrap();
    assert_eq!(
        mlkem["cryptoProperties"]["algorithmProperties"]["nistQuantumSecurityLevel"],
        5
    );
    let ed = comps
        .iter()
        .find(|c| c["bom-ref"] == "crypto/ed25519")
        .unwrap();
    assert_eq!(
        ed["cryptoProperties"]["algorithmProperties"]["nistQuantumSecurityLevel"],
        0
    );
    assert_eq!(ed["properties"][0]["value"], "deprecated-2027");
}
