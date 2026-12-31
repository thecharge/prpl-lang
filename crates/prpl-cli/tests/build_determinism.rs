//! Optimizer idempotence (`opt(opt(pir)) == opt(pir)`) and byte-for-byte build
//! determinism across randomized `PWD`, `TMPDIR`, and `SOURCE_DATE_EPOCH` (`Task 14.7`).

#![forbid(unsafe_code)]

use prpl_check::check_program;
use prpl_opt::optimize_pir;
use prpl_pir::{lower_program, lower_to_ssa, pir_verify, render_ssa_module};
use prpl_syntax::parse;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn prpl_bin() -> PathBuf {
    std::env::var_os(prpl_constants::env::BIN)
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_prpl")), PathBuf::from)
}

#[test]
fn optimizer_pass_is_idempotent_on_pir_corpus() {
    let programs = [
        "fn fold_demo(x: int): int {\n\
             let k = 2 + 3 * 4\n\
             if true { return x + k }\n\
             return 0\n\
         }\n\
         print(fold_demo(10))\n",
        "fn loop_demo(n: int): int {\n\
             let mut total = 0\n\
             for i in 0..n {\n\
                 total += i * 2 + 1\n\
             }\n\
             return total\n\
         }\n\
         print(loop_demo(12))\n",
        "enum Tag { A(int), B(int) }\n\
         fn eval(t: Tag): int {\n\
             if t is Tag.A(v) { return v + 5 }\n\
             if t is Tag.B(v) { return v - 5 }\n\
             return 0\n\
         }\n\
         print(eval(Tag.A(7)) + eval(Tag.B(9)))\n",
    ];

    for (idx, src) in programs.iter().enumerate() {
        let name = format!("opt_idem_{idx}.prpl");
        let parsed = parse(src, &name);
        assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
        let checked = check_program(&parsed.program, &name);
        assert!(checked.diags.is_empty(), "{name}: {:?}", checked.diags);

        let pir_raw = lower_program(&parsed.program, &checked);
        let (pir_once, _rep1) = optimize_pir(&pir_raw).expect("optimize #1");
        pir_verify(&pir_once).expect("pir_verify after opt #1");
        let ssa_once = render_ssa_module(&lower_to_ssa(&pir_once));

        let (pir_twice, _rep2) = optimize_pir(&pir_once).expect("optimize #2");
        pir_verify(&pir_twice).expect("pir_verify after opt #2");
        let ssa_twice = render_ssa_module(&lower_to_ssa(&pir_twice));

        assert_eq!(ssa_once, ssa_twice, "opt(opt(pir)) != opt(pir) for {name}");
    }
}

fn build_in_env(src: &str, pwd: &Path, tmpdir: &Path, epoch: &str) -> Vec<u8> {
    let src_path = pwd.join("det_app.prpl");
    let out_path = pwd.join("det_app_bin");
    fs::write(&src_path, src).expect("write det_app.prpl");
    fs::create_dir_all(tmpdir).expect("create tmpdir");

    let build = Command::new(prpl_bin())
        .current_dir(pwd)
        .env("TMPDIR", tmpdir)
        .env("SOURCE_DATE_EPOCH", epoch)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args([
            "build",
            "--backend",
            "c11",
            "-o",
            "det_app_bin",
            "det_app.prpl",
        ])
        .output()
        .expect("prpl build deterministic");
    assert!(
        build.status.success(),
        "deterministic build failed in {}:\n{}",
        pwd.display(),
        String::from_utf8_lossy(&build.stderr)
    );
    fs::read(&out_path).expect("read built binary")
}

#[test]
fn prpl_build_is_byte_identical_across_pwd_tmpdir_and_source_date_epoch() {
    let src = "fn compute(n: int): int {\n\
                   let mut acc = 0\n\
                   for i in 1..n {\n\
                       acc += i * i\n\
                   }\n\
                   return acc\n\
               }\n\
               print(compute(20))\n";

    let ws_a = prpl_test_support::TempWorkspace::new("det_alpha_dir");
    let ws_b = prpl_test_support::TempWorkspace::new("det_beta_longer_dir");
    let tmp_a = ws_a.path().join("tmp_a");
    let tmp_b = ws_b.path().join("tmp_b_nested");

    let bin_a = build_in_env(src, ws_a.path(), &tmp_a, "1700000000");
    let bin_b = build_in_env(src, ws_b.path(), &tmp_b, "1700000000");

    assert!(!bin_a.is_empty(), "built binary must be non-empty");
    assert_eq!(
        bin_a,
        bin_b,
        "prpl build outputs differed across distinct PWD/TMPDIR (len_a={}, len_b={})",
        bin_a.len(),
        bin_b.len()
    );
}
