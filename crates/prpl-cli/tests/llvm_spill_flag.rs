//! Integration test verifying Tier-2 LLVM `spill_policy` manifest flag propagation.

use std::process::Command;

#[test]
fn llvm_tier2_spill_policy_flag_respects_manifest() {
    let prpl = env!("CARGO_BIN_EXE_prpl");

    for (policy, expect_forbid) in [("forbid", true), ("allow", false)] {
        let td = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            td.path().join("pkg.toml"),
            format!(
                include_str!("fixtures/manifests/spill-policy.toml.in"),
                policy = policy
            ),
        )
        .expect("write pkg.toml");
        let src = td.path().join("main.prpl");
        std::fs::write(&src, "print(1)\n").expect("write main.prpl");
        let out_bin = td.path().join("out_bin");

        let out = Command::new(prpl)
            .args([
                "build",
                "--backend",
                "llvm",
                "--no-lto",
                src.to_str().unwrap(),
                "-o",
                out_bin.to_str().unwrap(),
            ])
            .output()
            .expect("run prpl build --llvm");
        assert!(
            out.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            stdout.contains("-DPRPL_SPILL_FORBID=1"),
            expect_forbid,
            "policy={policy}, stdout={stdout}"
        );
    }
}
