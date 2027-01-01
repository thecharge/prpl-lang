//! Execution harness for exhaustive stdlib cross-backend parity tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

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
    pub elapsed_ns: u64,
}

/// One verified backend execution observation with its own measured output hash and duration.
#[derive(Debug, Clone)]
pub struct ParityObservation {
    pub backend: &'static str,
    pub output_sha: String,
    pub elapsed_ns: u64,
}

impl ParityObservation {
    pub fn from_run(backend: &'static str, res: &RunResult) -> Self {
        Self {
            backend,
            output_sha: prpl_stdlib::crypto::sha256_hex(res.stdout.as_bytes()),
            elapsed_ns: res.elapsed_ns.max(1),
        }
    }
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

fn to_result(out: &std::process::Output, elapsed_ns: u64) -> RunResult {
    RunResult {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        elapsed_ns,
    }
}

pub fn run_vm(dir: &Path, engine: &str) -> RunResult {
    let start = Instant::now();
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
    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    to_result(&out, elapsed_ns)
}

pub fn build_and_run_native(dir: &Path, backend: &str) -> RunResult {
    build_and_run_native_with_flags(dir, backend, backend, &[])
}

pub fn build_and_run_c11_o0(dir: &Path) -> RunResult {
    build_and_run_native_with_flags(dir, "c11", "c11_o0", &["--debug", "--no-optimize"])
}

pub fn build_and_run_c11_o3(dir: &Path) -> RunResult {
    build_and_run_native_with_flags(dir, "c11", "c11_o3", &[])
}

fn build_and_run_native_with_flags(
    dir: &Path,
    backend: &str,
    tag: &str,
    extra_flags: &[&str],
) -> RunResult {
    let bin = dir.join(format!("out_{tag}{}", std::env::consts::EXE_SUFFIX));
    let mut build_cmd = Command::new(prpl_bin());
    build_cmd
        .current_dir(dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args(["build", "--backend", backend, "--level", "3"]);
    build_cmd.args(extra_flags);
    build_cmd.args(["main.prpl", "-o"]).arg(&bin);
    let build = build_cmd.output().expect("spawn prpl build");
    if !build.status.success() {
        return RunResult {
            code: build.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&build.stdout).into_owned(),
            stderr: format!(
                "[BUILD FAILED backend={tag}]\n{}",
                String::from_utf8_lossy(&build.stderr)
            ),
            elapsed_ns: 0,
        };
    }
    let start = Instant::now();
    let run = Command::new(&bin)
        .current_dir(dir)
        .output()
        .expect("run native binary");
    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    to_result(&run, elapsed_ns)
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
            elapsed_ns: 0,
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
    let start = Instant::now();
    let run = Command::new("node")
        .current_dir(dir)
        .args(["--no-warnings", "-e", script])
        .arg(&wasm)
        .output()
        .expect("run node wasi");
    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    to_result(&run, elapsed_ns)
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

fn assert_backend_matches(case_name: &str, label: &str, res: &RunResult, expected_stdout: &str) {
    assert_eq!(
        res.code, 0,
        "[{case_name}] {label} failed (code={}):\nstderr:\n{}",
        res.code, res.stderr
    );
    assert_eq!(
        res.stdout, expected_stdout,
        "[{case_name}] {label} stdout != VM(tree) stdout"
    );
}

pub fn verify_case(case: &ParityCase) {
    let suite = case
        .source
        .contains("__HTTP_PORT__")
        .then(super::loopback_servers::LoopbackSuite::start);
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
    assert_backend_matches(case.name, "VM(slab)", &vm_slab, &vm_tree.stdout);

    let c11_o0 = build_and_run_c11_o0(dir.path());
    assert_backend_matches(case.name, "C11(-O0)", &c11_o0, &vm_tree.stdout);

    let c11_o3 = build_and_run_c11_o3(dir.path());
    assert_backend_matches(case.name, "C11(-O3)", &c11_o3, &vm_tree.stdout);

    let mut observations = vec![
        ParityObservation::from_run("vm-tree", &vm_tree),
        ParityObservation::from_run("vm-slab", &vm_slab),
        ParityObservation::from_run("c11-o0", &c11_o0),
        ParityObservation::from_run("c11-o3", &c11_o3),
    ];

    if case.run_llvm {
        let llvm = build_and_run_native(dir.path(), "llvm");
        assert_backend_matches(case.name, "LLVM", &llvm, &vm_tree.stdout);
        observations.push(ParityObservation::from_run("llvm", &llvm));
    }

    if case.run_wasi {
        let wasi = build_and_run_wasi(dir.path());
        assert_backend_matches(case.name, "WASI", &wasi, &vm_tree.stdout);
        observations.push(ParityObservation::from_run("wasm", &wasi));
    }

    if case.check_embedded {
        // ARM Thumb object compilation check only; never fabricate an embedded-rv32 execution hash.
        let _ = check_embedded_object(dir.path(), case.name);
    }
    record_case_parity(case, &observations);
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

fn record_case_parity(case: &ParityCase, observations: &[ParityObservation]) {
    let features: Vec<String> = case
        .entries
        .iter()
        .map(|(m, _)| format!("std.{}", m.strip_prefix("std/").unwrap_or(m)))
        .filter(|f| should_record_case_feature(case.name, f))
        .collect();
    record_parity_observations(&features, observations);
}

/// Record verified `run:parity` observations into the workspace hypergraph DB when present.
pub fn record_parity_observations(features: &[String], observations: &[ParityObservation]) {
    let db_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/qualification/prpl-hypergraph.sqlite");
    if !db_path.is_file() {
        return;
    }
    let store = prpl_query::SqliteHyperGraph::open(&db_path)
        .expect("open hypergraph DB for parity observation recording");
    for feature in features {
        for obs in observations {
            prpl_query::repo_index::record_parity_run(
                &store,
                feature,
                obs.backend,
                &obs.output_sha,
                obs.elapsed_ns,
            )
            .expect("record_parity_run failed");
        }
    }
}
