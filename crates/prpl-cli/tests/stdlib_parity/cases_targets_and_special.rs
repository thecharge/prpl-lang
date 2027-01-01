//! Cranelift parity, error semantics parity, memory limits, and unsupported-target rejection.

use super::harness::{
    build_and_run_native, build_and_run_wasi, prepare_workspace, prpl_bin, run_vm,
};
use prpl_stdlib::STD_MODULES;
use std::fs;
use std::process::Command;

pub fn verify_cranelift_stdlib_parity() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/stdlib_parity/cranelift_stdlib.prpl"
    ));
    let dir = prepare_workspace(source, None);
    let vm_tree = run_vm(dir.path(), "tree");
    assert_eq!(vm_tree.code, 0, "VM(tree) failed: {}", vm_tree.stderr);

    let vm_slab = run_vm(dir.path(), "slab");
    assert_eq!(vm_slab.code, 0, "VM(slab) failed: {}", vm_slab.stderr);
    assert_eq!(vm_slab.stdout, vm_tree.stdout, "VM(slab) stdout mismatch");

    for backend in ["c11", "cranelift", "llvm"] {
        let res = build_and_run_native(dir.path(), backend);
        assert_eq!(res.code, 0, "{backend} failed: {}", res.stderr);
        assert_eq!(res.stdout, vm_tree.stdout, "{backend} stdout mismatch");
    }

    let wasi = build_and_run_wasi(dir.path());
    assert_eq!(wasi.code, 0, "WASI failed: {}", wasi.stderr);
    assert_eq!(wasi.stdout, vm_tree.stdout, "WASI stdout mismatch");
}

pub fn verify_error_semantics_parity() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/stdlib_parity/error_semantics.prpl"
    ));
    let dir = prepare_workspace(source, None);
    let vm_tree = run_vm(dir.path(), "tree");
    assert_eq!(vm_tree.code, 0, "VM(tree) failed: {}", vm_tree.stderr);

    let vm_slab = run_vm(dir.path(), "slab");
    assert_eq!(vm_slab.code, 0, "VM(slab) failed: {}", vm_slab.stderr);
    assert_eq!(vm_slab.stdout, vm_tree.stdout, "VM(slab) stdout mismatch");

    for backend in ["c11", "llvm"] {
        let res = build_and_run_native(dir.path(), backend);
        assert_eq!(res.code, 0, "{backend} failed: {}", res.stderr);
        assert_eq!(res.stdout, vm_tree.stdout, "{backend} stdout mismatch");
    }

    let wasi = build_and_run_wasi(dir.path());
    assert_eq!(wasi.code, 0, "WASI failed: {}", wasi.stderr);
    assert_eq!(wasi.stdout, vm_tree.stdout, "WASI stdout mismatch");

    verify_log_json_trace_id_parity();
    verify_pqc_encaps_error_message_parity();
}

fn verify_log_json_trace_id_parity() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/stdlib_parity/log_trace_parity.prpl"
    ));
    let dir = prepare_workspace(source, None);
    let vm = run_vm(dir.path(), "tree");
    let c11 = build_and_run_native(dir.path(), "c11");
    assert_eq!(vm.code, 0, "log VM failed: {}", vm.stderr);
    assert_eq!(c11.code, 0, "log C11 failed: {}", c11.stderr);
    let vm_line = if vm.stdout.trim().is_empty() {
        vm.stderr.trim()
    } else {
        vm.stdout.trim()
    };
    let c11_line = if c11.stdout.trim().is_empty() {
        c11.stderr.trim()
    } else {
        c11.stdout.trim()
    };
    let vm_json: serde_json::Value = serde_json::from_str(vm_line).expect("VM log valid JSON");
    let c11_json: serde_json::Value = serde_json::from_str(c11_line).expect("C11 log valid JSON");
    assert_eq!(vm_json["level"], c11_json["level"]);
    assert_eq!(vm_json["msg"], c11_json["msg"]);
    assert_eq!(vm_json["k"], c11_json["k"]);
    assert_eq!(
        vm_json.get("trace_id").is_some(),
        c11_json.get("trace_id").is_some(),
        "log trace_id presence mismatch: vm={vm_json} c11={c11_json}"
    );
}

fn verify_pqc_encaps_error_message_parity() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/stdlib_parity/pqc_encaps_err.prpl"
    ));
    let dir = prepare_workspace(source, None);
    let vm = run_vm(dir.path(), "tree");
    let c11 = build_and_run_native(dir.path(), "c11");
    assert_ne!(vm.code, 0, "pqc_encaps_err VM must fail");
    assert_eq!(vm.code, c11.code, "pqc_encaps_err exit code mismatch");
    assert_eq!(
        vm.stderr, c11.stderr,
        "pqc_encaps_err stderr mismatch: vm={} c11={}",
        vm.stderr, c11.stderr
    );
    assert!(
        vm.stderr.contains("invalid hexadecimal input"),
        "unexpected pqc_encaps_err stderr: {}",
        vm.stderr
    );
}

pub fn verify_memory_limit_and_engines() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/stdlib_parity/memory_limits.prpl"
    ));
    let dir = prepare_workspace(source, None);
    let expected = "generous:true\ntight:true\nreclaim:true|used_ok:true|peak_ok:true\n";

    let vm_tree = run_vm(dir.path(), "tree");
    assert_eq!(vm_tree.code, 0, "VM(tree) failed: {}", vm_tree.stderr);
    assert_eq!(vm_tree.stdout, expected, "VM(tree) memory_limits mismatch");

    let vm_slab = run_vm(dir.path(), "slab");
    assert_eq!(vm_slab.code, 0, "VM(slab) failed: {}", vm_slab.stderr);
    assert_eq!(vm_slab.stdout, expected, "VM(slab) memory_limits mismatch");

    let c11 = build_and_run_native(dir.path(), "c11");
    assert_eq!(c11.code, 0, "C11 failed: {}", c11.stderr);
    assert_eq!(c11.stdout, expected, "C11 memory_limits mismatch");
}

pub fn verify_embedded_object_and_wasm_lite() {
    let dir = prepare_workspace("print(42)\n", None);
    let emb_obj = dir.path().join("out_emb.o");
    let emb = Command::new(prpl_bin())
        .current_dir(dir.path())
        .env(prpl_constants::env::NO_CACHE, "1")
        .args([
            "build",
            "--profile",
            "embedded",
            "--level",
            "3",
            "main.prpl",
            "-o",
        ])
        .arg(&emb_obj)
        .output()
        .expect("build embedded object");
    assert!(
        emb.status.success(),
        "embedded object build failed: {}",
        String::from_utf8_lossy(&emb.stderr)
    );
    let bytes = fs::read(&emb_obj).expect("read embedded .o");
    assert_eq!(&bytes[..4], b"\x7fELF", "embedded output must be ELF");

    let lite_wasm = dir.path().join("out_lite.wasm");
    let lite = Command::new(prpl_bin())
        .current_dir(dir.path())
        .env(prpl_constants::env::NO_CACHE, "1")
        .args([
            "build",
            "--backend",
            "wasm-lite",
            "--level",
            "3",
            "main.prpl",
            "-o",
        ])
        .arg(&lite_wasm)
        .output()
        .expect("build wasm-lite");
    assert!(
        lite.status.success(),
        "wasm-lite build failed: {}",
        String::from_utf8_lossy(&lite.stderr)
    );
    let wbytes = fs::read(&lite_wasm).expect("read wasm-lite");
    assert_eq!(
        &wbytes[..4],
        b"\x00asm",
        "wasm-lite output must be WebAssembly"
    );
}

pub fn verify_unsupported_target_rejections() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut wasm_rejected = 0usize;
    let mut embedded_rejected = 0usize;

    for module in STD_MODULES {
        let template =
            include_str!("../../../../assets/prpl/stdlib_parity/target_probe_template.prpl");
        let src = template.replace("__MODULE__", module.path);
        let file = dir.path().join("target_gate.prpl");
        fs::write(&file, &src).expect("write target_gate.prpl");

        if !module.targets.wasm {
            assert_target_rejected(
                dir.path(),
                &[
                    "build",
                    "--target",
                    "wasm32-wasip1",
                    "--level",
                    "3",
                    "target_gate.prpl",
                ],
                module.path,
                "wasm",
            );
            assert_target_rejected(
                dir.path(),
                &[
                    "build",
                    "--backend",
                    "wasm-lite",
                    "--level",
                    "3",
                    "target_gate.prpl",
                ],
                module.path,
                "wasm-lite",
            );
            wasm_rejected += 1;
        }

        if !module.targets.embedded {
            assert_target_rejected(
                dir.path(),
                &[
                    "build",
                    "--profile",
                    "embedded",
                    "--emit-c",
                    "--level",
                    "3",
                    "target_gate.prpl",
                ],
                module.path,
                "embedded",
            );
            embedded_rejected += 1;
        }
    }

    assert!(wasm_rejected >= 4, "expected >= 4 wasm-unsupported modules");
    assert!(
        embedded_rejected >= 15,
        "expected >= 15 embedded-unsupported modules"
    );
}

fn assert_target_rejected(dir: &std::path::Path, args: &[&str], module: &str, target: &str) {
    let out = Command::new(prpl_bin())
        .current_dir(dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args(args)
        .output()
        .expect("spawn prpl target gate");
    assert!(
        !out.status.success(),
        "expected {module} to be rejected on target {target}, but build succeeded"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(module)
            || stderr.to_lowercase().contains("target")
            || stderr.contains("WASM")
            || stderr.contains("embedded"),
        "expected clear target-rejection diagnostic for {module} on {target}, got:\n{stderr}"
    );
}
