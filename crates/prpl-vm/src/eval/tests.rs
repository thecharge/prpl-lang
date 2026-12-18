//! VM resource, probe and execution budget regressions.
use super::*;

#[test]
fn empty_or_disabled_spans_do_not_pop_an_active_trace() {
    for enabled in [false, true] {
        let config = VmConfig {
            telemetry_stream: enabled,
            ..VmConfig::default()
        };
        let mut vm = Vm::new(&config);
        vm.otel_stack.push("parent".to_owned());
        vm.exit_vm_span("child", if enabled { "" } else { "child" }, 0, 0);
        assert!(vm.otel_spans.is_empty());
        assert_eq!(vm.otel_stack, ["parent"]);
    }
}

#[test]
fn file_handles_release_their_resource_and_report_failed_creates() {
    let folder = tempfile::tempdir().unwrap();
    let config = VmConfig {
        base_dir: folder.path().to_owned(),
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&config);
    let path = folder.path().join("sample");
    let file = vm.eval_builtin(
        "create",
        &[Value::Text(path.to_string_lossy().into_owned())],
        1,
    );
    let Ok(Some(Value::FileHandle(id))) = file else {
        panic!()
    };
    assert!(vm.files.contains_key(&id));
    assert!(matches!(
        vm.eval_builtin("close", &[Value::FileHandle(id)], 2),
        Ok(Some(Value::Void))
    ));
    assert!(!vm.files.contains_key(&id));
    let invalid = Value::Text(folder.path().to_string_lossy().into_owned());
    let Ok(Some(Value::Err { message, .. })) = vm.eval_builtin("create", &[invalid], 3) else {
        panic!()
    };
    assert_eq!(message, prpl_diag::native::CANNOT_WRITE_FILE);
}

#[test]
fn sandbox_cannot_consume_host_stdin() {
    let cfg = VmConfig {
        sandbox_fs: true,
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&cfg);
    assert!(matches!(
        vm.read_stdin_line(1, |_| panic!("sandbox accessed stdin")),
        Ok(Value::Err { .. })
    ));
    let cfg = VmConfig {
        sandbox_fs: false,
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&cfg);
    let response = vm.read_stdin_line(1, |input| {
        input.push_str("host\r\n");
        Ok(input.len())
    });
    assert!(matches!(response, Ok(Value::Text(line)) if line == "host"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn requests_preserve_probes_and_enforce_the_step_limit() {
    let cfg = VmConfig {
        max_steps: 3,
        ..VmConfig::default()
    };
    for limit in [0, 2] {
        let mut vm = Vm::new(&cfg);
        assert!(vm.step(1).is_ok());
        let start = vm.active_steps();
        assert!(vm.step(2).is_ok() && vm.step(3).is_ok());
        vm.complete_request(start, limit);
        assert_eq!(vm.probe.steps, 3);
        if limit == 0 {
            assert!(vm.step(4).is_ok() && vm.step(5).is_ok());
        }
        assert!(matches!(vm.step(6), Err(Control::Fault(f)) if f.code == "F006"));
    }
}

#[test]
fn packed_arguments_keep_their_storage_in_records() {
    use prpl_syntax::ast::Expr;
    use std::sync::Arc;
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    let parsed = prpl_syntax::parse(
        "fn wrap(row: float[]): record { return { values: row } }",
        "packed.prpl",
    );
    vm.register_decls(&parsed.program);
    let floats = Arc::new(crate::float_row::FloatRow::plain(vec![1.25, 2.5]));
    vm.scopes[0].insert("input".into(), Value::FloatList(floats.clone()));
    let ident = |name: &str| Expr::Ident {
        span: None,
        name: name.into(),
        line: 1,
    };
    let call = Expr::Call {
        callee: Box::new(ident("wrap")),
        args: vec![(false, ident("input"))],
        line: 1,
    };
    let Ok(Value::Record(result)) = vm.eval_expr(&call) else {
        panic!("expected a record")
    };
    assert!(matches!(&result["values"], Value::FloatList(xs) if Arc::ptr_eq(xs, &floats)));
    let spread = Expr::List {
        items: vec![(true, ident("input"))],
        line: 1,
    };
    assert!(
        matches!(vm.eval_expr(&spread), Ok(Value::List(xs)) if xs == [Value::Float(1.25), Value::Float(2.5)])
    );
}

#[test]
fn linked_program_does_not_reload_siblings_after_checking() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = VmConfig {
        base_dir: dir.path().to_owned(),
        ..VmConfig::default()
    };
    let parsed = prpl_syntax::parse("fn main() { print(42) }", "main.prpl");
    assert!(parsed.diags.is_empty());
    std::fs::write(dir.path().join("pkg.toml"), "").unwrap();
    std::fs::write(dir.path().join("extra.prpl"), "print(7)").unwrap();
    assert_eq!(run_program(&parsed.program, &cfg).stdout.trim(), "7\n42");
    assert_eq!(run_bundle(parsed.program, &cfg).stdout.trim(), "42");
}
