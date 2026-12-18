//! Exercise independent typed AST mutations against the selected CLI and its C output.
use prpl_test_support::{TempWorkspace, expression_tree::program};
use std::process::{Command, Output};

fn checked(command: &mut Command, source: &str) -> Output {
    let output = command.output().expect("launch compiler gate");
    assert!(output.status.success(), "{command:?} {output:?}\n{source}");
    output
}

fn verify_output(output: &Output, expected: &str) -> bool {
    output.status.success() && output.stderr.is_empty() && output.stdout == expected.as_bytes()
}

fn generated_batch(seed: u64) -> (String, String) {
    let mut state = seed;
    let mut source = String::new();
    let mut expected = String::new();
    for _ in 0..32 {
        let data = std::array::from_fn::<_, 48, _>(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        });
        let (expr, value) = program(&data);
        source.push_str(&expr);
        expected.push_str(&value);
    }
    (source, expected)
}

#[test]
fn generated_trees_match_the_vm_native_and_instrumented_c() {
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let sanitizer = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/run_c11_sanitizer.sh"
    );
    for seed in [42, 0xace5, 0x1234_5678, 0xdead_beef] {
        let (source, expected) = generated_batch(seed);
        let work = TempWorkspace::new("ast-differential");
        work.write_prpl("tree.prpl", &source);
        let bounded = || {
            let mut cmd = Command::new("timeout");
            cmd.current_dir(work.path())
                .env(prpl_constants::env::NO_CACHE, "1")
                .env("TMPDIR", work.path())
                .arg("60s");
            cmd
        };
        let modes: &[&[&str]] = &[
            &["run", "--vm"],
            &["run"],
            &["run", "--tree-shake", "--optimize"],
        ];
        for mode in modes {
            let result = checked(bounded().arg(&cli).args(*mode).arg("tree.prpl"), &source);
            assert!(!verify_output(&result, "incorrect\n"));
            assert!(
                verify_output(&result, &expected),
                "seed {seed} {mode:?} {result:?}\n{source}"
            );
        }
        checked(
            bounded()
                .arg(&cli)
                .args(["build", "--emit-c", "tree.prpl", "-o", "tree.c"]),
            &source,
        );
        let result = checked(
            bounded().args([
                "bash",
                sanitizer,
                "address,undefined",
                "./tree",
                "-Wno-unused-function",
                "tree.c",
            ]),
            &source,
        );
        assert!(
            verify_output(&result, &expected),
            "seed {seed} {result:?}\n{source}"
        );
    }
}
