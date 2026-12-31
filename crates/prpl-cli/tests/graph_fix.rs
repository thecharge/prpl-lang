//! Integration tests for `prpl graph fix` safe mechanical auto-fix codemod hook (`Task 3.12`).

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("prpl_graph_fix_{label}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn prpl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prpl"))
}

fn run_fix_json(args: &[&str]) -> serde_json::Value {
    let out = Command::new(prpl_bin())
        .args(args)
        .output()
        .expect("run prpl graph fix");
    assert!(
        out.status.success(),
        "prpl graph fix failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("parse json")
}

#[test]
fn graph_fix_dry_run_and_apply_c11_and_js_sinks() {
    let dir = TempDirGuard::new("apply");
    let c_file = dir.0.join("sample.c");
    let js_file = dir.0.join("widget.js");
    let c_src = "#include <string.h>\nvoid copy_name(char dst[64], const char *src) {\n    strcpy(dst, src);\n}\n";
    let js_src =
        "function render(el, msg) {\n    document.write(msg);\n    el.innerHTML = msg;\n}\n";
    std::fs::write(&c_file, c_src).expect("write c file");
    std::fs::write(&js_file, js_src).expect("write js file");

    let c_str = c_file.to_str().expect("c path");
    let js_str = js_file.to_str().expect("js path");

    // 1. --dry-run reports all 3 mechanical edits without modifying disk.
    let dry_json = run_fix_json(&["graph", "fix", "--dry-run", "--json", c_str, js_str]);
    assert_eq!(dry_json["dry_run"], true);
    assert_eq!(dry_json["files_changed"], 2);
    assert_eq!(dry_json["edits"].as_array().map(Vec::len), Some(3));
    assert_eq!(std::fs::read_to_string(&c_file).expect("read c"), c_src);
    assert_eq!(std::fs::read_to_string(&js_file).expect("read js"), js_src);

    // 2. Real apply rewrites files and passes post-fix verification.
    let apply_json = run_fix_json(&["graph", "fix", "--json", c_str, js_str]);
    assert_eq!(apply_json["dry_run"], false);
    assert_eq!(apply_json["verified"], true);
    assert_eq!(
        apply_json["remaining_sinks"].as_array().map(Vec::len),
        Some(0)
    );

    let fixed_c = std::fs::read_to_string(&c_file).expect("read fixed c");
    assert!(!fixed_c.contains("strcpy(") && fixed_c.contains("memcpy(dst, src,"));
    let fixed_js = std::fs::read_to_string(&js_file).expect("read fixed js");
    assert!(!fixed_js.contains("document.write(") && !fixed_js.contains(".innerHTML = "));
    assert!(fixed_js.contains("createTextNode") && fixed_js.contains(".textContent = msg;"));
}
