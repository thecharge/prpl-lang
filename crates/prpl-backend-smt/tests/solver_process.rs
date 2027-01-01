//! Test the solver subprocess boundary without changing the parent process environment.
#![cfg(unix)]
use prpl_backend_smt::{lower_program_proofs, prove_obligation_with_cvc5};
use prpl_test_support::{TempWorkspace, minimal_manifest};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

fn check_response(case: &str) {
    let parsed = prpl_syntax::parse(r"prove `safe` { assert(1 == 1) }", "probe.prpl");
    let proofs = lower_program_proofs(&parsed.program);
    let response = prove_obligation_with_cvc5(&proofs[0]);
    match case {
        "failed" => assert!(
            response
                .unwrap_err()
                .contains("did not finish successfully")
        ),
        "ambiguous" => assert!(
            response
                .unwrap()
                .counterexample
                .unwrap()
                .contains("unknown")
        ),
        "counterexample" => assert!(
            response
                .unwrap()
                .counterexample
                .unwrap()
                .contains("assertion failed")
        ),
        "proved" => assert!(response.unwrap().proved),
        _ => panic!("unexpected case"),
    }
}

fn executable(root: &TempWorkspace, file: &str, body: &str) {
    let path = root.write_file(file, body);
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn external_solver_must_be_trusted_successful_and_unambiguous() {
    if let Ok(case) = env::var(prpl_constants::env::TEST_SOLVER_RESPONSE) {
        check_response(&case);
        return;
    }
    let root = TempWorkspace::new("solver");
    root.write_file("package/pkg.toml", &minimal_manifest("probe", "1.0.0"));
    executable(
        &root,
        "package/bin/cvc5",
        "#!/bin/sh\necho entered > unexpected\necho unsat\n",
    );
    let package = root.path().join("package");
    let search = env::join_paths([package.join("bin"), root.path().join("host")]).unwrap();
    for (case, reply) in [
        ("failed", "echo unsat\nexit 1"),
        ("ambiguous", "echo unsat\necho sat"),
        ("counterexample", "echo sat"),
        ("proved", "echo unsat"),
    ] {
        let script = format!("#!/bin/sh\nwhile read -r line; do :; done\n{reply}\n");
        executable(&root, "host/cvc5", &script);
        let child = Command::new(env::current_exe().unwrap())
            .current_dir(&package)
            .env(prpl_constants::env::TEST_SOLVER_RESPONSE, case)
            .env("PATH", &search)
            .output()
            .unwrap();
        assert!(!package.join("unexpected").exists());
        assert!(
            child.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&child.stdout)
        );
    }
}
