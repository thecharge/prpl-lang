#![no_main]

use libfuzzer_sys::fuzz_target;
use prpl_check::{check_program, check_soundness_passes};
use prpl_pir::{lower_program, pir_verify};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};

fuzz_target!(|data: &[u8]| {
    let (source, expected) = prpl_test_support::expression_tree::program(data);
    let parsed = parse(&source, "tree.prpl");
    assert!(parsed.diags.is_empty(), "{source}");
    let checked = check_program(&parsed.program, "tree.prpl");
    assert!(checked.diags.is_empty(), "{source}");
    assert!(
        check_soundness_passes(&parsed.program, "tree.prpl").is_empty(),
        "{source}"
    );
    assert!(
        pir_verify(&lower_program(&parsed.program, &checked)).is_ok(),
        "{source}"
    );
    let result = run_program(
        &parsed.program,
        &VmConfig {
            forbid_io: true,
            max_steps: 10_000,
            ..VmConfig::default()
        },
    );
    assert_eq!(result.exit_code, 0, "{source}");
    assert_eq!(result.stdout, expected, "{source}");

    if data.len() < 6 {
        return;
    }
    let a = i64::from(data[0]) - 64;
    let b = i64::from(data[1]).max(1);
    let n = (usize::from(data[2]) % 8) + 1;
    let threshold = i64::from(data[3]) - 64;
    let op = match data[4] % 3 {
        0 => "+",
        1 => "-",
        _ => "*",
    };
    let use_skip = (data[5] & 1) != 0;
    let skip_stmt = if use_skip { "if i == 2 { skip }\n" } else { "" };
    let src = format!(
        "fn calc(x: int): int {{\n\
             let v = x {op} {b}\n\
             if v > {threshold} {{\n\
                 return v - 1\n\
             }}\n\
             return v + {a}\n\
         }}\n\
         let xs = [{a}, {b}, {threshold}]\n\
         let mut s = xs[0]\n\
         for i in 0..{n} {{\n\
             {skip_stmt}\
             s += calc(i)\n\
         }}\n\
         print(div(s, {b}))\n"
    );
    let parsed = parse(&src, "smith.prpl");
    if parsed.diags.is_empty() {
        let checked = check_program(&parsed.program, "smith.prpl");
        let _ = check_soundness_passes(&parsed.program, "smith.prpl");
        let pir = lower_program(&parsed.program, &checked);
        assert!(pir_verify(&pir).is_ok());
        let _ = run_program(
            &parsed.program,
            &VmConfig {
                max_steps: 10_000,
                forbid_io: true,
                ..VmConfig::default()
            },
        );
    }
});
