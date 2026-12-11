//! E2E parity tests for `prpl-backend-cranelift` Tier-1 JIT & `prpl repl` (`Task 11.4`).

use prpl_backend::BackendAdapter;
use prpl_backend_cranelift::{CraneliftJitBackend, ReplSession, TierUpJitEngine};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};

#[test]
fn cranelift_jit_tiers_up_hot_functions_and_matches_vm_byte_for_byte() {
    let src = r#"
fn square(n: int): int {
    return n * n
}

let mut sum = 0
for i in 1..11 {
    sum += square(i)
}
assert(sum == 385, "sum of squares 1..10 is 385")
print("jit_sum={sum}")
"#;
    let parsed = parse(src, "jit.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "jit.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let clif = CraneliftJitBackend.emit(&pir).expect("emit clif");
    assert!(clif.contains("function %square"));

    let mut engine = TierUpJitEngine::new(3);
    let jit = engine.run_module(&pir).expect("run jit");
    let vm = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(jit.stdout, vm.stdout);
    assert_eq!(jit.stdout, "jit_sum=385\n");
    assert_eq!(jit.total_calls, 10);
    assert!(jit.tiered_up_fns.contains(&"square".to_owned()));
}

#[test]
fn interactive_repl_retains_bindings_and_functions() {
    let mut repl = ReplSession::default();
    assert_eq!(
        repl.eval_line("let x = 20").expect("let"),
        Some(String::new())
    );
    assert_eq!(
        repl.eval_line("fn add1(n: int): int { return n + 1 }")
            .expect("fn"),
        Some(String::new())
    );
    assert_eq!(
        repl.eval_line("add1(x) * 2").expect("eval"),
        Some("42".to_owned())
    );
    assert!(
        repl.eval_line(":help")
            .expect("help")
            .unwrap()
            .contains(":reset")
    );
    assert!(
        repl.eval_line(":stats")
            .expect("stats")
            .unwrap()
            .contains("history=2")
    );
    assert!(
        repl.eval_line(":reset")
            .expect("reset")
            .unwrap()
            .contains("cleared")
    );
}
