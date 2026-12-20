//! End-to-end test for `prpl build --shared` C ABI + `.h` header export,
//! verified from both a compiled C caller (`#include "demo.h"`) and Python `ctypes`.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

const LIB_SRC: &str = r#"
use "std/text"

let prefix = "PRPL"

export fn add_i64(a: int, b: int): int {
    return a + b
}

export fn scale_f64(x: float, factor: float): float {
    return x * factor
}

export fn is_positive(n: int): bool {
    return n > 0
}

export fn shout(name: text): text {
    return "{prefix}:{text.upper(name)}"
}
"#;

#[test]
fn prpl_build_shared_c_abi_and_python_ctypes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = dir.path().join("demo.prpl");
    let lib = dir.path().join("libdemo.so");
    let hdr = dir.path().join("demo.h");
    std::fs::write(&src, LIB_SRC).expect("write src");

    let build = Command::new(prpl_bin())
        .args(["build", "--shared", "--level", "2"])
        .arg(&src)
        .arg("-o")
        .arg(&lib)
        .output()
        .expect("build --shared");
    assert!(
        build.status.success(),
        "build --shared failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(lib.is_file(), "shared library missing");
    let hdr_text = std::fs::read_to_string(&hdr).expect("read generated .h");
    assert!(hdr_text.contains("int64_t add_i64(int64_t a, int64_t b);"));
    assert!(hdr_text.contains("double scale_f64(double x, double factor);"));
    assert!(hdr_text.contains("bool is_positive(int64_t n);"));
    assert!(hdr_text.contains("char * shout(const char * name);"));

    // 1. Verify from a real C caller compiling against demo.h + libdemo.so
    let c_main = dir.path().join("caller.c");
    let c_bin = dir.path().join("caller");
    std::fs::write(
        &c_main,
        r#"
#include "demo.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    assert(add_i64(19, 23) == 42);
    assert(scale_f64(2.5, 4.0) == 10.0);
    assert(is_positive(7) == true);
    assert(is_positive(-3) == false);
    char *s = shout("alpha6");
    assert(strcmp(s, "PRPL:ALPHA6") == 0);
    prpl_free(s);
    puts("c_abi_ok");
    return 0;
}
"#,
    )
    .expect("write caller.c");

    let cc = Command::new("cc")
        .arg(&c_main)
        .arg(&lib)
        .arg(format!("-Wl,-rpath,{}", dir.path().display()))
        .arg("-o")
        .arg(&c_bin)
        .output()
        .expect("compile C caller");
    assert!(
        cc.status.success(),
        "C caller compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let c_run = Command::new(&c_bin).output().expect("run C caller");
    assert!(c_run.status.success());
    assert_eq!(String::from_utf8_lossy(&c_run.stdout).trim(), "c_abi_ok");
    verify_python_ctypes(&lib);
}

fn verify_python_ctypes(lib: &std::path::Path) {
    let py = Command::new("python3")
        .arg("-c")
        .arg(format!(
            r#"
import ctypes
lib = ctypes.CDLL({lib:?})
lib.add_i64.argtypes = [ctypes.c_int64, ctypes.c_int64]
lib.add_i64.restype = ctypes.c_int64
lib.scale_f64.argtypes = [ctypes.c_double, ctypes.c_double]
lib.scale_f64.restype = ctypes.c_double
lib.is_positive.argtypes = [ctypes.c_int64]
lib.is_positive.restype = ctypes.c_bool
lib.shout.argtypes = [ctypes.c_char_p]
lib.shout.restype = ctypes.c_void_p
lib.prpl_free.argtypes = [ctypes.c_void_p]
assert lib.add_i64(100, 23) == 123
assert abs(lib.scale_f64(3.0, 2.5) - 7.5) < 1e-9
assert lib.is_positive(1) is True
assert lib.is_positive(0) is False
ptr = lib.shout(b"world")
assert ctypes.string_at(ptr) == b"PRPL:WORLD"
lib.prpl_free(ptr)
print("python_ctypes_ok")
"#,
            lib = lib.to_string_lossy()
        ))
        .output()
        .expect("run python ctypes");
    assert!(
        py.status.success(),
        "python ctypes failed:\n{}",
        String::from_utf8_lossy(&py.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&py.stdout).trim(),
        "python_ctypes_ok"
    );
}
