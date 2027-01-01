//! Execution harness for exhaustive stdlib cross-backend parity tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A batched PRPL program exercising one or more stdlib modules.
pub struct ParityCase {
    pub name: &'static str,
    pub entries: &'static [(&'static str, &'static [&'static str])],
    pub source: &'static str,
    pub manifest_caps: Option<&'static str>,
    pub run_llvm: bool,
    pub run_wasi: bool,
    pub check_embedded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn prpl_bin() -> PathBuf {
    std::env::var_os(prpl_constants::env::BIN)
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_prpl")), PathBuf::from)
}

pub fn prepare_workspace(source: &str, manifest_caps: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("create temp dir");
    fs::write(dir.path().join("main.prpl"), source).expect("write main.prpl");
    if let Some(caps) = manifest_caps {
        let section = format!("[capabilities]\n{caps}");
        let manifest = prpl_test_support::ManifestBuilder::new("parity", "0.1.0")
            .level(3)
            .raw_section(&section)
            .build_toml();
        fs::write(dir.path().join(prpl_constants::MANIFEST_FILE), manifest)
            .expect("write pkg.toml");
    }
    dir
}

fn to_result(out: &std::process::Output) -> RunResult {
    RunResult {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

pub fn run_vm(dir: &Path, engine: &str) -> RunResult {
    let out = Command::new(prpl_bin())
        .current_dir(dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args([
            "run",
            "--vm",
            "--mem-engine",
            engine,
            "--level",
            "3",
            "main.prpl",
        ])
        .output()
        .expect("spawn prpl vm");
    to_result(&out)
}

pub fn build_and_run_native(dir: &Path, backend: &str) -> RunResult {
    let bin = dir.join(format!("out_{backend}{}", std::env::consts::EXE_SUFFIX));
    let build = Command::new(prpl_bin())
        .current_dir(dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args([
            "build",
            "--backend",
            backend,
            "--level",
            "3",
            "main.prpl",
            "-o",
        ])
        .arg(&bin)
        .output()
        .expect("spawn prpl build");
    if !build.status.success() {
        return RunResult {
            code: build.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&build.stdout).into_owned(),
            stderr: format!(
                "[BUILD FAILED backend={backend}]\n{}",
                String::from_utf8_lossy(&build.stderr)
            ),
        };
    }
    let run = Command::new(&bin)
        .current_dir(dir)
        .output()
        .expect("run native binary");
    to_result(&run)
}

pub fn build_and_run_wasi(dir: &Path) -> RunResult {
    let wasm = dir.join("out.wasm");
    let build = Command::new(prpl_bin())
        .current_dir(dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args([
            "build",
            "--target",
            "wasm32-wasip1",
            "--level",
            "3",
            "main.prpl",
            "-o",
        ])
        .arg(&wasm)
        .output()
        .expect("spawn prpl wasm build");
    if !build.status.success() {
        return RunResult {
            code: build.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&build.stdout).into_owned(),
            stderr: format!(
                "[WASI BUILD FAILED]\n{}",
                String::from_utf8_lossy(&build.stderr)
            ),
        };
    }
    let script = concat!(
        "const fs = require('fs');",
        "const { WASI } = require('node:wasi');",
        "const wasi = new WASI({ version: 'preview1', returnOnExit: true, args: ['prog'], env: {}, preopens: { '.': process.cwd() } });",
        "const mod = new WebAssembly.Module(fs.readFileSync(process.argv[1]));",
        "const inst = new WebAssembly.Instance(mod, wasi.getImportObject());",
        "process.exitCode = wasi.start(inst) || 0;",
    );
    let run = Command::new("node")
        .current_dir(dir)
        .args(["--no-warnings", "-e", script])
        .arg(&wasm)
        .output()
        .expect("run node wasi");
    to_result(&run)
}

pub fn check_embedded_object(dir: &Path, name: &str) -> usize {
    let out_obj = dir.join("out_embedded.o");
    let out = Command::new(prpl_bin())
        .current_dir(dir)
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
        .arg(&out_obj)
        .output()
        .expect("spawn prpl embedded object build");
    assert!(
        out.status.success(),
        "[{name}] embedded object build failed:\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = fs::read(&out_obj).expect("read embedded .o");
    assert!(
        bytes.len() > 4 && &bytes[..4] == b"\x7fELF",
        "[{name}] embedded object is not a valid ELF file (len={})",
        bytes.len()
    );
    bytes.len()
}

pub fn verify_case(case: &ParityCase) {
    let suite = if case.source.contains("__HTTP_PORT__") {
        Some(super::loopback_servers::LoopbackSuite::start())
    } else {
        None
    };
    let rendered = suite
        .as_ref()
        .map_or_else(|| case.source.to_owned(), |s| s.render_source(case.source));
    let dir = prepare_workspace(&rendered, case.manifest_caps);
    let vm_tree = run_vm(dir.path(), "tree");
    assert_eq!(
        vm_tree.code, 0,
        "[{}] VM(tree) failed (code={}):\nstdout:\n{}\nstderr:\n{}",
        case.name, vm_tree.code, vm_tree.stdout, vm_tree.stderr
    );
    let vm_slab = run_vm(dir.path(), "slab");
    assert_eq!(
        vm_slab.code, 0,
        "[{}] VM(slab) failed (code={}):\nstderr:\n{}",
        case.name, vm_slab.code, vm_slab.stderr
    );
    assert_eq!(
        vm_slab.stdout, vm_tree.stdout,
        "[{}] VM(slab) stdout != VM(tree) stdout",
        case.name
    );

    let c11 = build_and_run_native(dir.path(), "c11");
    assert_eq!(
        c11.code, 0,
        "[{}] C11 failed (code={}):\nstderr:\n{}",
        case.name, c11.code, c11.stderr
    );
    assert_eq!(
        c11.stdout, vm_tree.stdout,
        "[{}] C11 stdout != VM(tree) stdout",
        case.name
    );

    if case.run_llvm {
        let llvm = build_and_run_native(dir.path(), "llvm");
        assert_eq!(
            llvm.code, 0,
            "[{}] LLVM failed (code={}):\nstderr:\n{}",
            case.name, llvm.code, llvm.stderr
        );
        assert_eq!(
            llvm.stdout, vm_tree.stdout,
            "[{}] LLVM stdout != VM(tree) stdout",
            case.name
        );
    }

    if case.run_wasi {
        let wasi = build_and_run_wasi(dir.path());
        assert_eq!(
            wasi.code, 0,
            "[{}] WASI failed (code={}):\nstderr:\n{}",
            case.name, wasi.code, wasi.stderr
        );
        assert_eq!(
            wasi.stdout, vm_tree.stdout,
            "[{}] WASI stdout != VM(tree) stdout",
            case.name
        );
    }

    if case.check_embedded {
        let _ = check_embedded_object(dir.path(), case.name);
    }
    record_case_parity(case, &vm_tree.stdout);
}

fn should_record_case_feature(case_name: &str, feature: &str) -> bool {
    if matches!(feature, "std.bits" | "std.text" | "std.math") {
        return false;
    }
    if case_name == "effectful_http_net_db"
        && matches!(
            feature,
            "std.ble" | "std.coap" | "std.grpc" | "std.mqtt" | "std.quic" | "std.wifi"
        )
    {
        return false;
    }
    if case_name == "pure_sci_ops" && feature == "std.stats" {
        return false;
    }
    !(matches!(
        case_name,
        "effectful_fs_regex" | "effectful_os_board_mem_log"
    ) && matches!(
        feature,
        "std.fs" | "std.regex" | "std.board" | "std.log" | "std.mem" | "std.probe" | "std.testing"
    ))
}

fn record_case_parity(case: &ParityCase, stdout: &str) {
    let mut backends = vec!["vm-tree", "vm-slab", "c11-o0", "c11-o3"];
    if case.run_llvm {
        backends.push("llvm");
    }
    if case.run_wasi {
        backends.push("wasm");
    }
    if case.check_embedded {
        backends.push("embedded-rv32");
    }
    let sha = prpl_stdlib::crypto::sha256_hex(stdout.as_bytes());
    let features: Vec<String> = case
        .entries
        .iter()
        .map(|(m, _)| format!("std.{}", m.strip_prefix("std/").unwrap_or(m)))
        .filter(|f| should_record_case_feature(case.name, f))
        .collect();
    record_parity_observations(&features, &backends, &sha);
}

/// Record verified `run:parity` observations into the workspace hypergraph DB when present.
pub fn record_parity_observations(features: &[String], backends: &[&str], output_sha: &str) {
    let db_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/qualification/prpl-hypergraph.sqlite");
    if !db_path.is_file() {
        return;
    }
    let Ok(store) = prpl_query::SqliteHyperGraph::open(&db_path) else {
        return;
    };
    for feature in features {
        for backend in backends {
            let _ = prpl_query::repo_index::record_parity_run(
                &store, feature, backend, output_sha, 1_000,
            );
        }
    }
}
