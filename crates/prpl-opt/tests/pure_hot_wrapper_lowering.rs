//! Regression tests for `PRPL-13`:
//! `@pure @hot` array kernel wrapper lowering through pure boundaries,
//! redundant contract elimination, safe repeated-precondition hoisting,
//! identical lowered loop structure vs direct intrinsics, and exact fault preservation.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_opt::optimize_pir;
use prpl_pir::{PirExpr, PirFn, PirStmt, lower_program};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

fn find_fn<'a>(fns: &'a [PirFn], name: &str) -> &'a PirFn {
    fns.iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("missing function `{name}`"))
}

fn comprehension_body(f: &PirFn) -> &[PirStmt] {
    for stmt in &f.body {
        if let PirStmt::Return(Some(PirExpr::ForExpr(inner, _))) = stmt
            && let PirStmt::ForRange { body, .. } = inner.as_ref()
        {
            return body;
        }
    }
    panic!("expected comprehension ForRange in `{}`", f.name);
}

fn assert_direct_dot_loop(body: &[PirStmt], label: &str) {
    assert!(
        matches!(
            body,
            [PirStmt::Yield(PirExpr::Call { callee, .. })] if callee == "dot_i8"
        ),
        "{label} must lower directly to dot_i8 without wrapper call or CheckContract: {body:#?}"
    );
}

fn assert_hoisted_assert_present(f: &PirFn) {
    let has_hoisted = f.body.iter().any(|s| {
        matches!(
            s,
            PirStmt::If { then_body, .. }
                if then_body.iter().any(|t| matches!(t, PirStmt::Assert { .. }))
        )
    });
    assert!(
        has_hoisted,
        "expected guarded hoisted assert in `{}`: {:#?}",
        f.name, f.body
    );
}

fn assert_wrapped_c11_inlined_and_matches_vm(opt_pir: &prpl_pir::PirModule, vm_stdout: &str) {
    let dir = tempdir().expect("tempdir");
    let opt_bin = dir.path().join("pure_hot_opt");
    let c_src = emit_c11(opt_pir, None).expect("emit_c11");
    let wrapped_c = c_src
        .split("prpl_fn_run_wrapped(")
        .nth(1)
        .and_then(|s| s.split("static prpl_val_t prpl_fn_").next())
        .expect("run_wrapped C11 function");
    assert!(
        !wrapped_c.contains("prpl_fn_score_wrapped("),
        "run_wrapped must inline @pure @hot score_wrapped in emitted C11:\n{wrapped_c}"
    );
    compile_c11_to_binary(&c_src, &opt_bin).expect("compile opt C11");

    let out_opt = Command::new(&opt_bin).output().expect("run opt");
    assert!(out_opt.status.success(), "opt binary failed: {out_opt:?}");
    assert_eq!(String::from_utf8_lossy(&out_opt.stdout), vm_stdout);
}

#[test]
fn pure_hot_wrapper_lowering_matches_direct_intrinsic_and_preserves_empty_loop() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-opt/pure_hot_wrapper_lowering.prpl"
    ));
    let parsed = parse(src, "pure_hot_wrapper_lowering.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "pure_hot_wrapper_lowering.prpl");
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    let (opt_pir, report) = optimize_pir(&pir).expect("optimize_pir must succeed");
    assert!(
        report.calls_inlined >= 3,
        "expected >=3 inlined @pure @hot wrapper calls, got {report:?}"
    );
    assert!(
        report.invariants_hoisted >= 1,
        "expected >=1 hoisted loop-invariant precondition, got {report:?}"
    );

    let wrapped_body = comprehension_body(find_fn(&opt_pir.functions, "run_wrapped"));
    let direct_body = comprehension_body(find_fn(&opt_pir.functions, "run_direct"));
    assert_eq!(wrapped_body.len(), direct_body.len());
    assert_direct_dot_loop(wrapped_body, "run_wrapped");

    let checked_fn = find_fn(&opt_pir.functions, "run_checked");
    assert_direct_dot_loop(comprehension_body(checked_fn), "run_checked");
    assert_hoisted_assert_present(checked_fn);

    let vm = run_program(&parsed.program, &VmConfig::default());
    assert!(vm.fault.is_none(), "vm fault: {:?}", vm.fault);
    assert_eq!(
        vm.stdout,
        "[384, 512, 640]\n[384, 512, 640]\n[384, 512, 640]\n[]\n"
    );
    assert_wrapped_c11_inlined_and_matches_vm(&opt_pir, &vm.stdout);
}

#[test]
fn pure_hot_wrapper_lowering_preserves_assert_fault_on_non_empty_loop() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-opt/pure_hot_wrapper_fault.prpl"
    ));
    let parsed = parse(src, "pure_hot_wrapper_fault.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "pure_hot_wrapper_fault.prpl");
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let (opt_pir, _) = optimize_pir(&pir).expect("optimize_pir");

    let vm = run_program(&parsed.program, &VmConfig::default());
    assert!(
        vm.fault.is_some(),
        "non-empty loop with failing hoisted assert must fault in VM"
    );

    let dir = tempdir().expect("tempdir");
    let opt_bin = dir.path().join("pure_hot_fault_opt");
    compile_c11_to_binary(&emit_c11(&opt_pir, None).expect("emit_c11"), &opt_bin)
        .expect("compile opt C11");
    let out_opt = Command::new(&opt_bin).output().expect("run opt");
    assert!(
        !out_opt.status.success(),
        "optimized native binary must preserve assert fault on non-empty loop"
    );
}
