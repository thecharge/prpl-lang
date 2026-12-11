#![no_main]

use libfuzzer_sys::fuzz_target;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};

fuzz_target!(|data: &[u8]| {
    if data.len() < 4 {
        return;
    }
    let a = i64::from(data[0]) - 64;
    let b = i64::from(data[1]).max(1);
    let n = (usize::from(data[2]) % 6) + 1;
    let src = format!(
        "fn calc(x: int): int {{\n    return x * 2 + {a}\n}}\nlet mut s = 0\nfor i in 0..{n} {{\n    s += calc(i)\n}}\nprint(div(s, {b}))\n"
    );
    let parsed = parse(&src, "smith.prpl");
    if parsed.diags.is_empty() {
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
