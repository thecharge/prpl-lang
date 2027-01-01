//! Replay the documented CLI options against the selected compiler in a disposable package.
use prpl_config::cli::CLI_COMMANDS;
use prpl_test_support::TempWorkspace;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/guide.rs"]
mod guide;
#[path = "support/publish_fixture.rs"]
mod publish_fixture;

fn run(dir: &Path, args: &[&str], code: i32) -> String {
    let compiler = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let result = Command::new(PathBuf::from(compiler).canonicalize().unwrap())
        .current_dir(dir)
        .env_remove(prpl_constants::env::SIGNING_KEY)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(code), "{args:?}: {result:?}");
    String::from_utf8(if code == 0 {
        result.stdout
    } else {
        result.stderr
    })
    .unwrap()
}

fn package() -> TempWorkspace {
    let work = TempWorkspace::new("cli-options");
    run(work.path(), &["init", "hello"], 0);
    work
}

#[test]
fn rejects_bad_values_before_execution_and_recovers() {
    let work = package();
    let dir = work.path().join("hello");
    for args in [
        "version --set nonsense",
        "version --set",
        "version --pre bad!",
        "version --pre",
        "version --pre --json",
        "check --level 0 main.prpl",
        "check --level 4 main.prpl",
        "config --board",
        "run --vm --level bad main.prpl",
        "run --vm --otel garbage main.prpl",
        "test --tier typo --vm main_test.prpl",
        "test --tier",
        "profile main.prpl --flamegraph",
        "build main.prpl -o",
        "publish --registry",
        "publish --branch",
        "spell --dict",
    ] {
        let diagnostic = run(&dir, &args.split_whitespace().collect::<Vec<_>>(), 3);
        assert!(!diagnostic.is_empty(), "{args}");
    }
    assert!(!dir.join("registry").exists());
    let plan = run(
        &dir,
        &[
            "version",
            "--set",
            "minor",
            "--pre",
            "rc",
            "--json",
            "--explain",
        ],
        0,
    );
    let json: serde_json::Value = serde_json::from_str(&plan).unwrap();
    assert_eq!(json["next"], "0.2.0-rc.1");
    assert!(!json["reasons"].as_array().unwrap().is_empty());
    assert!(
        run(
            &dir,
            &["run", "--vm", "main.prpl", "--", "--level", "99"],
            0
        )
        .contains("Hello, PRPL!")
    );
    assert!(run(&dir, &["test", "--tier", "unit", "main_test.prpl"], 0).contains("1 passed"));
}

fn documented() -> BTreeSet<(&'static str, &'static str)> {
    CLI_COMMANDS
        .iter()
        .flat_map(|spec| {
            spec.usage
                .split([' ', '[', ']', '|'])
                .filter(|part| part.starts_with('-'))
                .map(move |flag| (spec.name, flag))
        })
        .collect()
}

#[test]
fn documented_options_reject_attached_values_without_echoing_them() {
    let work = package();
    for (command, flag) in documented() {
        let malformed = format!("{flag}=private-value");
        let message = run(work.path(), &[command, &malformed], 3);
        assert!(
            message.contains(flag) && !message.contains("private-value"),
            "{command} {flag}: {message}"
        );
    }
}

fn examples() -> Vec<(&'static str, &'static str)> {
    let mut list = vec![
        ("init --force hello", "Initialized"),
        ("graph index --db hypergraph.sqlite", "hypergraph index:"),
        ("graph status --db hypergraph.sqlite", "PRPL Hypergraph"),
        ("graph status --db hypergraph.sqlite --json", "\"nodes\""),
        ("graph gc --db hypergraph.sqlite", "hypergraph gc:"),
        ("graph gc --db hypergraph.sqlite --json", "unloaded_edges="),
        (
            "run --vm --level 2 --otel file --otel-out run.jsonl main.prpl",
            "Hello, PRPL!",
        ),
        (
            "run --backend c11 --optimize --tree-shake main.prpl",
            "Hello, PRPL!",
        ),
        ("build --optimize --tree-shake main.prpl -o app", ""),
        ("build --profile standard --fips main.prpl -o app_fips", ""),
        ("build --target wasm32-wasip1 ../wasm.prpl -o app.wasm", ""),
        ("build --mcu rp2040 ../board.prpl -o board.o", ""),
        (
            "build --level 3 --backend gpu --gpu-format wgsl ../gpu.prpl -o shader.wgsl",
            "",
        ),
        (
            "build --level 2 --backend hdl ../controller.prpl -o ctrl.sv",
            "",
        ),
        ("build --container main.prpl -o bundle", "OCI"),
        ("fmt --check --max-depth 1 main.prpl", "canonical"),
        ("fmt --stdout main.prpl", "greet"),
        ("check --json --level 2 --profile standard main.prpl", "[]"),
        (
            "test --vm --tier unit --coverage main_test.prpl",
            "1 passed",
        ),
        ("test --update main_test.prpl", "PASS greet"),
        (
            "test --json --filter greet --seed 23 --timeout-ms 3000 --ci ../named_test.prpl",
            r#""filter":"greet""#,
        ),
        ("test --fuzz main_test.prpl", "0 crashes"),
        ("prove --accept-bounded ../proof.prpl", "BOUNDED"),
        ("config --markdown", "package"),
        ("config --json", "version"),
        ("config --board ../pico.toml", "usb_host"),
        ("diag --markdown", "E017"),
        ("diag --json", "E017"),
        ("profile --native main.prpl", "wall"),
    ];
    list.extend(verify_and_package_examples());
    list
}

fn verify_and_package_examples() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "profile --slots --flamegraph flame --otel file --otel-out profile.jsonl main.prpl",
            "profile",
        ),
        ("profile --json main.prpl", "wall_us"),
        ("ast --json greeting.prpl", "greet"),
        ("doc --readme --check", "Docs match"),
        ("lock --offline", prpl_constants::LOCK_FILE),
        ("lock --upgrade", prpl_constants::LOCK_FILE),
        ("lock --check", "verified"),
        ("lock --frozen", "verified"),
        ("audit --strict", "0 finding"),
        ("audit --licenses", "MIT"),
        ("audit --json", "packages_audited"),
        ("audit --sbom", "CycloneDX"),
        ("audit --profile standard --cbom audit.cdx.json", ""),
        ("sec --json --profile standard main.prpl", "findings"),
        ("sec --cbom sec.cdx.json main.prpl", ""),
        (
            "update install ../ota_bundle.json --trust-key ../ota_pubkey.hex --payload ../ota_payload.bin --provenance ../ota_provenance.json --host ../ota_host.json --health-cmd true --json",
            "install_plan",
        ),
        (
            "quality --gate --format json --profile standard --semver-baseline surface.json --output quality.json",
            "",
        ),
        (
            "spell --check --dict words.txt --exclude vendor main.prpl",
            "Spell check passed",
        ),
        ("spell --fix main.prpl", "fixed 0 typo"),
        ("spell --json main.prpl", "files_checked"),
        ("version --auto --explain", "Reason:"),
        ("version --pre alpha --set minor --json", "0.2.0-alpha.1"),
        (
            "publish --registry ../registry --branch main ../demo_pkg",
            "",
        ),
        ("help --man", "prpl help"),
        ("mcp --root . --timeout-ms 5000", ""),
    ]
}

fn hex_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn setup_option_fixtures(work: &TempWorkspace, repo: &Path) {
    work.write_file("hello/words.txt", "greeting\n");
    work.write_file(
        "hello/surface.json",
        &serde_json::to_string(&prpl_pkg::versioning::ApiSurface::default()).unwrap(),
    );
    work.write_file("named_test.prpl", "test `greet` {\n    assert(true)\n}\n");
    work.write_file(
        "proof.prpl",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-cli/cli_options_every_documented_option_runs_on_its_owning_comma.prpl"
        )),
    );
    work.write_file(
        "pico.toml",
        include_str!("../../../boards/rp2040_pico.toml"),
    );
    for (file, example) in [
        ("wasm.prpl", "16_wasm_target.prpl"),
        ("board.prpl", "embedded_mcu/rp2040_pid_controller.prpl"),
        ("gpu.prpl", "27_gpu_multi_kernel.prpl"),
        ("controller.prpl", "fpga_hdl/controller.prpl"),
    ] {
        std::fs::copy(repo.join("examples").join(example), work.path().join(file)).unwrap();
    }
    let ota_seed = [7u8; 32];
    let pk = prpl_stdlib::pure_modules::jwt_paseto::ed25519_pubkey(&ota_seed);
    let pk_hex = hex_bytes(&pk);
    work.write_file("ota_pubkey.hex", &pk_hex);
    work.write_file("ota_payload.bin", "verified-ota-payload\n");
    work.write_file("ota_provenance.json", "{\"slsa\":true}\n");
    let payload_sha =
        prpl_query::ota_safety::sha256_file_hex(&work.path().join("ota_payload.bin")).unwrap();
    let prov_sha =
        prpl_query::ota_safety::sha256_file_hex(&work.path().join("ota_provenance.json")).unwrap();
    let mut bundle = prpl_query::ota_safety::OtaBundleManifest {
        bundle_id: "ota-cli-opt".to_owned(),
        version: "1.0.0".to_owned(),
        target_abi_version: 1,
        required_capabilities: BTreeSet::from(["net".to_owned()]),
        payload_sha256: payload_sha,
        slsa_provenance_sha256: prov_sha,
        ed25519_pubkey_hex: pk_hex,
        ed25519_sig_hex: String::new(),
    };
    bundle.ed25519_sig_hex = prpl_query::ota_safety::sign_ota_bundle_ed25519(&ota_seed, &bundle);
    let host = prpl_query::ota_safety::OtaHostState {
        host_abi_version: 1,
        granted_capabilities: BTreeSet::from(["net".to_owned()]),
        active_slot: prpl_query::ota_safety::OtaSlot::SlotA,
        active_version: "0.9.0".to_owned(),
    };
    work.write_file(
        "ota_bundle.json",
        &serde_json::to_string_pretty(&bundle).unwrap(),
    );
    work.write_file(
        "ota_host.json",
        &serde_json::to_string_pretty(&host).unwrap(),
    );
}

#[test]
fn every_documented_option_runs_on_its_owning_command() {
    let work = package();
    let dir = work.path().join("hello");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut seen = BTreeSet::new();
    publish_fixture::create_demo_package(&work.path().join("demo_pkg"));
    for (line, expected) in examples() {
        let mut args: Vec<_> = line.split_whitespace().collect();
        let file = repo.join("docs/readme_doc_test.prpl");
        if args[0] == "doc" {
            run(&dir, &["doc", "--readme", file.to_str().unwrap()], 0);
            args.push(file.to_str().unwrap());
        }
        let cwd = if args[0] == "init" { work.path() } else { &dir };
        let output = run(cwd, &args, 0);
        assert!(output.contains(expected), "{line}: {output}");
        if args[0] == "init" {
            setup_option_fixtures(&work, &repo);
        }
        for arg in line.split_whitespace().filter(|a| a.starts_with('-')) {
            seen.insert((line.split_whitespace().next().unwrap(), arg));
        }
    }
    assert_eq!(seen, documented());
    for name in [
        "app",
        "board.o",
        "app.wasm",
        "shader_saxpy.wgsl",
        "shader_vec_mul.wgsl",
        "flame",
        "run.jsonl",
        "profile.jsonl",
        "quality.json",
    ] {
        assert!(
            dir.join(name)
                .metadata()
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .len()
                > 0
        );
    }
    assert!(dir.join("bundle").is_dir());
    assert!(
        work.path()
            .join("registry/demo_pkg/1.0.0/artifact.tar.gz")
            .is_file()
    );
    guide::write_or_verify_doc(
        "docs/guides/cli-reference.md",
        &prpl_config::cli::command_guide(),
    );
}

#[test]
fn selects_run_backend_and_preserves_program_arguments() {
    let work = TempWorkspace::new("run-backend");
    let dir = work.path();
    work.write_prpl(
        "main.prpl",
        "export fn main(args: text[]) { print(args.len) }\n",
    );
    for flags in [
        &["--backend", "missing"][..],
        &["--backend", "gpu"],
        &["--backend", "wasm-lite"],
        &["--backend", "llvm", "--vm"],
        &["--backend", "llvm", "--backend", "c11"],
        &["--backend"],
    ] {
        let mut args = vec!["run", "main.prpl"];
        args.extend_from_slice(flags);
        assert!(run(dir, &args, 3).contains("--backend"));
    }
    let args = ["run", "--backend", "llvm", "--simd", "unknown", "main.prpl"];
    assert!(run(dir, &args, 3).contains("unknown"));
    for backend in ["c11", "llvm"] {
        let args = [
            "run",
            "--level",
            "2",
            "main.prpl",
            "--backend",
            backend,
            "--",
            "--backend",
            "gpu",
        ];
        assert_eq!(run(dir, &args, 0), "2\n");
    }
}

#[test]
fn rejects_invalid_native_output_and_recovers_on_both_build_paths() {
    let work = TempWorkspace::new("native-output");
    let dir = work.path();
    std::fs::write(dir.join("main.prpl"), "print(42)\n").unwrap();
    for target in [&[][..], &["--target", "linux-aarch64"][..]] {
        let mut args = vec!["build"];
        args.extend_from_slice(target);
        args.push("main.prpl");
        let mut invalid = args.clone();
        invalid.extend(["-o", "."]);
        let error = run(dir, &invalid, 3);
        assert!(error.contains("Backend error"), "{error}");
        let message = run(dir, &args, 0);
        if target.is_empty() {
            let result = Command::new(dir.join("main")).output().unwrap();
            assert!(result.status.success());
            assert_eq!(result.stdout, b"42\n");
        } else {
            assert!(message.contains("target=aarch64-linux-musl"), "{message}");
            let bytes = std::fs::read(dir.join("main.aarch64-linux-musl")).unwrap();
            assert!(bytes.starts_with(b"\x7fELF"));
            assert_eq!(&bytes[18..20], &183u16.to_le_bytes());
        }
    }
}

#[test]
fn rejects_native_flamegraph_before_writing_and_accepts_vm_profile() {
    let work = package();
    let dir = work.path().join("hello");
    let file = dir.join("trace.folded");
    let result = run(
        &dir,
        &[
            "profile",
            "--native",
            "--flamegraph",
            "trace.folded",
            "main.prpl",
        ],
        3,
    );
    assert!(result.contains("Native profiling does not support --flamegraph"));
    assert!(!file.exists());
    run(
        &dir,
        &["profile", "--flamegraph", "trace.folded", "main.prpl"],
        0,
    );
    assert!(file.is_file());
}
