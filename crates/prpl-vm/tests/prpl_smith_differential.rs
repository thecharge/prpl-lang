//! Deterministic grammar-aware parser/checker fuzz smoke test and `prpl-smith`
//! differential fuzzer comparing frozen Python P0 VM == Rust `prpl-vm` (`Task 5.9`).

use prpl_check::check_program;
use prpl_syntax::{format_source, parse};
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        let span = u64::try_from(hi - lo).unwrap_or(1).max(1);
        lo + (self.next() % span).cast_signed()
    }
}

fn generate_smith_program(rng: &mut Rng) -> String {
    let a = rng.range(-50, 50);
    let b = rng.range(1, 20);
    let n = rng.range(1, 8);
    let threshold = rng.range(-10, 40);
    let op = match rng.next() % 3 {
        0 => "+",
        1 => "-",
        _ => "*",
    };
    format!(
        "fn step(x: int): int {{\n\
             let v = x {op} {b}\n\
             if v > {threshold} {{\n\
                 return v - 1\n\
             }}\n\
             return v + {a}\n\
         }}\n\
         let mut total = 0\n\
         for i in 0..{n} {{\n\
             total += step(i)\n\
         }}\n\
         print(\"total={{total}}\")\n\
         print(div(total, {b}))\n"
    )
}

#[test]
fn prpl_smith_differential_parity_python_p0_vs_rust_vm() {
    let proto_vm = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../prototype/PRPL-Draft-6-E2E-v7/PRPL/vm/prpl");
    assert!(
        proto_vm.exists(),
        "missing frozen P0 VM at {}",
        proto_vm.display()
    );

    let tmp = std::env::temp_dir().join(format!("prpl_smith_diff_{}", std::process::id()));
    fs::create_dir_all(&tmp).unwrap();

    let mut rng = Rng(0xC0FF_EE42);
    for case_idx in 0..25 {
        let src = generate_smith_program(&mut rng);
        let parsed = parse(&src, "smith.prpl");
        assert!(
            parsed.diags.is_empty(),
            "case {case_idx} parse failed: {:?}",
            parsed.diags
        );
        let checked = check_program(&parsed.program, "smith.prpl");
        assert!(
            checked.diags.is_empty(),
            "case {case_idx} check failed: {:?}",
            checked.diags
        );

        let rust_out = run_program(
            &parsed.program,
            &VmConfig {
                max_steps: 100_000,
                forbid_io: true,
                ..VmConfig::default()
            },
        );

        let file = tmp.join(format!("case_{case_idx}.prpl"));
        fs::write(&file, &src).unwrap();
        let py = Command::new("python3")
            .arg(&proto_vm)
            .args(["run", file.to_str().unwrap()])
            .output()
            .expect("run frozen Python P0 VM");

        let py_code = py.status.code().unwrap_or(-1);
        let py_stdout = String::from_utf8_lossy(&py.stdout);
        assert_eq!(
            rust_out.exit_code, py_code,
            "exit code mismatch on case {case_idx}\n{src}"
        );
        assert_eq!(
            rust_out.stdout, py_stdout,
            "stdout mismatch on case {case_idx}\n{src}"
        );
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn grammar_aware_parser_checker_fuzz_smoke_never_panics() {
    let tokens = [
        "fn", "type", "enum", "let", "mut", "if", "else", "for", "in", "cap", "return", "yield",
        "defer", "as", "or", "is", "test", "prove", "{", "}", "(", ")", "[", "]", ":", "=", "==",
        "+", "-", "*", "/", "=>", "|>", "x", "1", "\"hi\"", "\n", " ",
    ];
    let mut rng = Rng(0xDEAD_BEEF);
    for _ in 0..200 {
        let len = usize::try_from(rng.range(1, 25)).unwrap_or(5);
        let mut s = String::new();
        for _ in 0..len {
            let idx = usize::try_from(rng.next() % (tokens.len() as u64)).unwrap_or(0);
            s.push_str(tokens[idx]);
            s.push(' ');
        }
        let parsed = parse(&s, "fuzz.prpl");
        let _ = check_program(&parsed.program, "fuzz.prpl");
        let f1 = format_source(&s);
        let f2 = format_source(&f1);
        assert_eq!(f1, f2, "formatter not idempotent on:\n{s}");
    }
}
