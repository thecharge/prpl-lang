//! Deterministic grammar-aware parser/checker/PIR fuzz smoke test and `prpl-smith`
//! differential fuzzer comparing frozen Python P0 VM == Rust `prpl-vm` (`Task 5.9`).
//!
//! Honors `PRPL_FUZZ_SECONDS` (default: 0 -> fast fixed iteration count; set e.g. `15`
//! for CI smoke or `1800` for a 30-minute zero-crash soak campaign).

use prpl_check::{
    ClusterConfig, check_level_gates, check_memory_boundaries, check_program,
    check_soundness_passes,
};
use prpl_syntax::{format_source, parse};
use prpl_vm::{VmConfig, run_program};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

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
    let use_skip = (rng.next() & 1) != 0;
    let skip_line = if use_skip {
        "    if i == 2 {\n        skip\n    }\n"
    } else {
        ""
    };
    format!(
        "fn step(x: int): int {{\n\
             let v = x {op} {b}\n\
             if v > {threshold} {{\n\
                 return v - 1\n\
             }}\n\
             return v + {a}\n\
         }}\n\
         let seeds = [{a}, {b}, {threshold}]\n\
         let mut total = seeds[0]\n\
         for i in 0..{n} {{\n\
         {skip_line}\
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

    let fuzz_secs: u64 = std::env::var("PRPL_FUZZ_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let start = Instant::now();
    let deadline = if fuzz_secs > 0 {
        Some(start + Duration::from_secs((fuzz_secs / 2).max(1)))
    } else {
        None
    };

    let mut rng = Rng(0xC0FF_EE42);
    let mut case_idx = 0usize;
    loop {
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
        let sound = check_soundness_passes(&parsed.program, "smith.prpl");
        assert!(
            sound.is_empty(),
            "case {case_idx} soundness failed: {sound:?}"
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

        case_idx += 1;
        let done = match deadline {
            Some(dl) => case_idx >= 25 && Instant::now() >= dl,
            None => case_idx >= 25,
        };
        if done {
            break;
        }
    }

    let _ = fs::remove_dir_all(&tmp);
    eprintln!(
        "prpl-smith differential parity: {case_idx} generated programs matched frozen Python P0 VM byte-for-byte."
    );
}

#[test]
fn grammar_aware_parser_checker_fuzz_smoke_never_panics() {
    let tokens = [
        "fn", "type", "enum", "let", "mut", "if", "else", "for", "in", "cap", "return", "yield",
        "defer", "as", "or", "is", "test", "prove", "{", "}", "(", ")", "[", "]", ":", "=", "==",
        "+", "-", "*", "/", "=>", "|>", "...", "..", "`hi {x}`", "x", "1", "\"hi\"", "\n", " ",
    ];
    let fuzz_secs: u64 = std::env::var("PRPL_FUZZ_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let start = Instant::now();
    let deadline = if fuzz_secs > 0 {
        Some(start + Duration::from_secs((fuzz_secs / 2).max(1)))
    } else {
        None
    };

    let mut rng = Rng(0xDEAD_BEEF);
    let mut iters = 0usize;
    loop {
        let len = usize::try_from(rng.range(1, 28)).unwrap_or(5);
        let mut s = String::new();
        for _ in 0..len {
            let idx = usize::try_from(rng.next() % (tokens.len() as u64)).unwrap_or(0);
            s.push_str(tokens[idx]);
            s.push(' ');
        }
        let parsed = parse(&s, "fuzz.prpl");
        let _ = check_program(&parsed.program, "fuzz.prpl");
        let _ = check_soundness_passes(&parsed.program, "fuzz.prpl");
        let _ = check_level_gates(&parsed.program, 3, "fuzz.prpl");
        let _ = check_memory_boundaries(
            &parsed.program,
            &ClusterConfig::default(),
            &BTreeMap::new(),
            "fuzz.prpl",
        );
        let f1 = format_source(&s);
        let f2 = format_source(&f1);
        assert_eq!(f1, f2, "formatter not idempotent on:\n{s}");

        iters += 1;
        let done = match deadline {
            Some(dl) => iters >= 200 && Instant::now() >= dl,
            None => iters >= 200,
        };
        if done {
            break;
        }
    }
    eprintln!(
        "grammar-aware parser/checker/formatter fuzz smoke: {iters} iterations, 0 panics, 100% formatter idempotence."
    );
}
