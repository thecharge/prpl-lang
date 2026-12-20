//! End-to-end differential VM, C11, LLVM, and Embedded tests for `std/map` and `std/set`:
//! empty boundaries, insertion order, updates, removals, merges, dedup, union/intersection/diff.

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
    let llvm_bin = dir.path().join("coll_llvm");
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
    assert!(emitted.contains("pv_std_map"));
    assert!(emitted.contains("pv_std_set"));
}

#[test]
fn std_map_and_set_match_across_vm_c11_llvm_and_embedded() {
    let program = r#"
use "std/map"
use "std/set"

fn main() {
    let m0 = map.new()
    let m1 = map.set(map.set(m0, "a", 10), "b", 20)
    let m2 = map.merge(m1, map.set(map.new(), "b", 99))
    let m3 = map.remove(m2, "a")
    let has_a = map.has(m1, "a")
    let get_b = map.get(m2, "b")
    let has_a3 = map.has(m3, "a")
    print("{map.len(m0)}|{map.len(m1)}|{has_a}|{get_b}|{has_a3}|{map.len(m3)}")
    print(map.keys(m2))
    print(map.values(m2))

    let s0 = set.new()
    let s1 = set.from_list(["x", "y", "x", "z"])
    let s2 = set.add(s1, "y")
    let s3 = set.remove(s2, "y")
    let other = set.from_list(["y", "z", "w"])
    let has_z = set.has(s1, "z")
    print("{set.len(s0)}|{set.len(s1)}|{has_z}|{set.len(s2)}|{set.len(s3)}")
    print(set.union(s1, other))
    print(set.intersection(s1, other))
    print(set.difference(s1, other))
}
"#;
    let expected = "\
0|2|true|99|false|1
[\"a\", \"b\"]
[10, 99]
0|3|true|3|2
[\"x\", \"y\", \"z\", \"w\"]
[\"y\", \"z\"]
[\"x\"]
";
    assert_eq!(run_prpl(program, &["--vm"]), expected, "VM output mismatch");
    assert_eq!(run_prpl(program, &[]), expected, "C11 output mismatch");
    verify_llvm_and_embedded(program, expected);
}
