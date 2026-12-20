//! End-to-end differential VM + native C11 tests for `std/time`:
//! valid parsing, boundaries, invalid inputs + `or` recovery, conversions, and clock domains.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn run_prpl(source: &str, mode: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .arg("run")
        .args(mode)
        .arg(&file)
        .output()
        .expect("run prpl");
    assert!(
        out.status.success(),
        "prpl run {:?} failed:\nstdout:\n{}\nstderr:\n{}",
        mode,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8(out.stdout).expect("utf8 stdout")
}

fn verify_llvm_and_embedded(program: &str, expected: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("time_llvm");
    std::fs::write(&file, program).expect("write prpl");
    let build_llvm = Command::new(prpl_bin())
        .args(["build", "--backend", "llvm"])
        .arg(&file)
        .arg("-o")
        .arg(&llvm_bin)
        .output()
        .expect("build llvm");
    assert!(
        build_llvm.status.success(),
        "LLVM build failed:\n{}",
        String::from_utf8_lossy(&build_llvm.stderr)
    );
    let llvm_run = Command::new(&llvm_bin).output().expect("run llvm bin");
    assert!(llvm_run.status.success(), "LLVM binary failed");
    assert_eq!(
        String::from_utf8(llvm_run.stdout).expect("utf8"),
        expected,
        "LLVM output mismatch"
    );

    let build_emb = Command::new(prpl_bin())
        .args(["build", "--profile", "embedded", "--emit-c"])
        .arg(&file)
        .output()
        .expect("build embedded emit-c");
    assert!(
        build_emb.status.success(),
        "Embedded emit-c failed:\n{}",
        String::from_utf8_lossy(&build_emb.stderr)
    );
    let emitted = String::from_utf8(build_emb.stdout).expect("utf8 embedded c");
    assert!(
        emitted.contains("pv_std_time"),
        "missing pv_std_time in embedded C"
    );
}

#[test]
fn std_time_valid_boundaries_invalid_recovery_and_conversions_match_all_backends() {
    let program = r#"
use "std/time"

fn main() {
    let ts = time.parse_rfc3339("2026-12-20T07:30:00Z") or exit
    let offset = time.parse_rfc3339("2026-12-20T09:30:00+02:00") or exit
    let frac = time.parse_rfc3339("2026-12-20T07:30:00.250Z") or exit
    print(time.format_rfc3339(ts))
    print(ts == offset)
    print(time.format_rfc3339(frac))
    print(time.format_date(ts))
    print("{time.year(ts)}-{time.month(ts)}-{time.day(ts)} {time.hour(ts)}:{time.minute(ts)}:{time.second(ts)}")

    let nye = time.parse_rfc3339("2026-12-31T23:59:59Z") or exit
    let next_year = time.add_ms(nye, time.from_secs(1))
    print(time.format_rfc3339(next_year))
    let leap = time.parse_date("2024-02-29") or exit
    print(time.format_date(leap))
    let pre_epoch = time.add_ms(time.parse_date("1970-01-01") or exit, 0 - time.from_days(1))
    print(time.format_date(pre_epoch))

    let secs = time.to_unix_secs(ts)
    print(time.from_unix_secs(secs) == ts)
    let later = time.add_ms(ts, time.from_hours(2))
    print(time.diff_ms(later, ts) == 7200000)

    let bad_leap = time.parse_date("2023-02-29") or -1
    let bad_century = time.parse_date("1900-02-29") or -2
    let bad_month = time.parse_date("2026-13-01") or -3
    let bad_hour = time.parse_rfc3339("2026-12-20T25:00:00Z") or -4
    let bad_text = time.parse_rfc3339("not-a-timestamp") or -5
    print("{bad_leap},{bad_century},{bad_month},{bad_hour},{bad_text}")

    let wall = time.utc_now_ms()
    let mono = time.monotonic_ns()
    print(wall > 1700000000000)
    print(mono >= 0)
}
"#;
    let expected = "\
2026-12-20T07:30:00Z
true
2026-12-20T07:30:00.250Z
2026-12-20
2026-12-20 7:30:0
2027-01-01T00:00:00Z
2024-02-29
1969-12-31
true
true
-1,-2,-3,-4,-5
true
true
";
    assert_eq!(run_prpl(program, &["--vm"]), expected, "VM output mismatch");
    assert_eq!(run_prpl(program, &[]), expected, "C11 output mismatch");
    verify_llvm_and_embedded(program, expected);
}
