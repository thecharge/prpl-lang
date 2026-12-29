//! Differential opt-on vs opt-off tests for CSE/LICM & compiler edge-case assurance (`20.3`, `20.8`).

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_opt::{OptEvidence, OptKind, PcoLedger, optimize_pir};
use prpl_pir::{lower_program, pir_verify};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

fn assert_opt_on_matches_opt_off(src: &str, name: &str) {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "{name}: {:?}", checked.diags);

    let pir = lower_program(&parsed.program, &checked);
    pir_verify(&pir).expect("unoptimized PIR must verify");
    let (opt_pir, _report) = optimize_pir(&pir).expect("optimize_pir must succeed");
    pir_verify(&opt_pir).expect("optimized PIR must verify");

    let dir = tempdir().expect("tmp");
    let unopt_bin = dir.path().join("unopt");
    let opt_bin = dir.path().join("opt");
    compile_c11_to_binary(&emit_c11(&pir, None).expect("emit unopt"), &unopt_bin)
        .expect("compile unopt");
    compile_c11_to_binary(&emit_c11(&opt_pir, None).expect("emit opt"), &opt_bin)
        .expect("compile opt");

    let out_u = Command::new(&unopt_bin).output().expect("run unopt");
    let out_o = Command::new(&opt_bin).output().expect("run opt");
    assert_eq!(
        out_u.status.success(),
        out_o.status.success(),
        "{name}: exit status diverged (unopt={:?}, opt={:?})",
        out_u.status,
        out_o.status
    );
    assert_eq!(
        String::from_utf8_lossy(&out_u.stdout),
        String::from_utf8_lossy(&out_o.stdout),
        "{name}: stdout diverged between opt-off and opt-on"
    );

    if out_u.status.success() {
        let vm = run_program(&parsed.program, &VmConfig::default());
        assert_eq!(
            String::from_utf8_lossy(&out_o.stdout),
            vm.stdout,
            "{name}: opt-on diverged from VM"
        );
    }
}

#[test]
fn differential_opt_on_vs_opt_off_cse_licm_empty_loop_skip_stop_defer_and_invalidation() {
    let cse_and_invalidation = concat!(
        "fn sq(x: int): int { return x * x }\n",
        "fn main() {\n",
        "    let mut v = 5\n",
        "    let a = sq(v)\n",
        "    let b = sq(v)\n",
        "    v = 7\n",
        "    let c = sq(v)\n",
        "    print(a + b + c)\n",
        "}\n",
    );
    assert_opt_on_matches_opt_off(cse_and_invalidation, "cse_invalidation.prpl");

    let licm_nonempty = concat!(
        "fn cube(x: int): int { return x * x * x }\n",
        "fn main() {\n",
        "    let mut total = 0\n",
        "    let k = 3\n",
        "    for i in 0..5 {\n",
        "        let c = cube(k)\n",
        "        total = total + c + i\n",
        "    }\n",
        "    print(total)\n",
        "}\n",
    );
    assert_opt_on_matches_opt_off(licm_nonempty, "licm_nonempty.prpl");

    let empty_loop_zero_calls = concat!(
        "fn fail_if_called(n: int): int { return div(10, n) }\n",
        "fn main() {\n",
        "    let mut acc = 1\n",
        "    for i in 5..5 {\n",
        "        let bad = fail_if_called(0)\n",
        "        acc = acc + bad + i\n",
        "    }\n",
        "    print(acc)\n",
        "}\n",
    );
    assert_opt_on_matches_opt_off(empty_loop_zero_calls, "empty_loop.prpl");

    let skip_stop_barrier = concat!(
        "fn add1(x: int): int { return x + 1 }\n",
        "fn main() {\n",
        "    let mut acc = 0\n",
        "    for i in 0..6 {\n",
        "        if i == 2 { skip }\n",
        "        if i == 5 { stop }\n",
        "        let c = add1(10)\n",
        "        acc = acc + c + i\n",
        "    }\n",
        "    print(acc)\n",
        "}\n",
    );
    assert_opt_on_matches_opt_off(skip_stop_barrier, "skip_stop.prpl");

    let defer_and_first_fault = concat!(
        "fn main() {\n",
        "    defer print(`cleanup`)\n",
        "    let mut sum = 0\n",
        "    for i in 0..3 {\n",
        "        let inv = 2 + 3\n",
        "        sum = sum + inv + i\n",
        "    }\n",
        "    print(sum)\n",
        "}\n",
    );
    assert_opt_on_matches_opt_off(defer_and_first_fault, "defer_loop.prpl");
}

#[test]
fn unsupported_solver_obligations_fail_closed_in_pco_ledger() {
    let mut ledger = PcoLedger::new();
    let selected_unknown = ledger.select_if_proved(
        OptKind::BoundsCheckElision,
        "main",
        "loop_unknown_predicate",
        OptEvidence::Unknown,
        "unsupported nonlinear solver obligation",
    );
    assert!(!selected_unknown, "Unknown obligation must fail closed");

    let selected_proved = ledger.select_if_proved(
        OptKind::BoundsCheckElision,
        "main",
        "loop_proved_range",
        OptEvidence::Proved,
        "0 <= i < len(xs)",
    );
    assert!(selected_proved, "Proved obligation may select optimization");
    assert_eq!(ledger.certificates.iter().filter(|c| c.selected).count(), 1);
    assert_eq!(
        ledger.certificates.iter().filter(|c| !c.selected).count(),
        1
    );
}
