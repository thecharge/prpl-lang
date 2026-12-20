//! End-to-end differential VM, C11, LLVM, and Embedded tests for `std/buf`, `std/once`,
//! `std/pool`, and `std/bytes`: valid, boundary, invalid-hex recovery, and UTF-8/CRC32 parity.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn run_prpl(source: &str, mode: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .args(["run", "--level", "3"])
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
    let llvm_bin = dir.path().join("bytes_buf_llvm");
    std::fs::write(&file, program).expect("write prpl");
    let build_llvm = Command::new(prpl_bin())
        .args(["build", "--level", "3", "--backend", "llvm"])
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
        .args(["build", "--level", "3", "--profile", "embedded", "--emit-c"])
        .arg(&file)
        .output()
        .expect("build embedded emit-c");
    assert!(
        build_emb.status.success(),
        "Embedded emit-c failed:\n{}",
        String::from_utf8_lossy(&build_emb.stderr)
    );
    let emitted = String::from_utf8(build_emb.stdout).expect("utf8 embedded c");
    assert!(emitted.contains("pv_std_buf"));
    assert!(emitted.contains("pv_std_once"));
    assert!(emitted.contains("pv_std_pool"));
    assert!(emitted.contains("pv_std_bytes"));
}

#[test]
fn std_buf_once_pool_bytes_match_across_vm_c11_llvm_and_embedded() {
    let program = r#"
use "std/buf"
use "std/once"
use "std/pool"
use "std/bytes"

fn main() {
    let b0 = buf.new()
    let b1 = buf.extend(buf.push(b0, 1), [2, 3])
    let tb = buf.text_push(buf.text_push(buf.text_new(), "prpl-"), "alpha6")
    print("{buf.is_empty(b0)}|{buf.len(b1)}|{buf.text_finish(tb)}")
    print(buf.freeze(b1))

    let c0 = once.new()
    let c1 = once.set(c0, "first")
    let c2 = once.set(c1, "second")
    print("{once.is_set(c0)}|{once.get_or(c0, "fb")}|{once.is_set(c2)}|{once.get(c2)}")

    let p0 = pool.new(2)
    let p1 = pool.release(pool.release(pool.release(p0, "a"), "b"), "c")
    let acq = pool.acquire(p1)
    let empty_acq = pool.acquire(p0)
    print("{pool.capacity(p1)}|{pool.len(p1)}|{acq.hit}|{acq.value}|{pool.len(acq.pool)}|{empty_acq.hit}")

    let raw = bytes.from_text("123456789")
    let hex = bytes.to_hex(raw)
    let back = bytes.from_hex(hex) or []
    let bad = bytes.from_hex("zz") or [0]
    let joined = bytes.concat(bytes.slice(raw, 0, 3), bytes.from_text("ok"))
    let cp = bytes.char_code("A")
    let ch = bytes.from_char_code(66)
    print("{bytes.len(raw)}|{bytes.crc32(raw)}|{bytes.eq(raw, back)}|{bytes.len(bad)}|{bytes.to_text(joined)}|{cp}|{ch}")
}
"#;
    let expected = "\
true|3|prpl-alpha6
[1, 2, 3]
false|fb|true|first
2|2|true|b|1|false
9|3421780262|true|1|123ok|65|B
";
    assert_eq!(run_prpl(program, &["--vm"]), expected, "VM output mismatch");
    assert_eq!(run_prpl(program, &[]), expected, "C11 output mismatch");
    verify_llvm_and_embedded(program, expected);
}
