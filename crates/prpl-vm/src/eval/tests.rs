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

fn decimal(s: &str) -> Value {
    Value::Decimal(s.into())
}

#[test]
fn decimal_identity_distinguishes_numeric_value_from_display_scale() {
    let v = decimal("1.250");
    assert_eq!(v.debugger_type(), "decimal");
    assert_eq!(crate::value::show_value(&v), "1.250");
    assert_eq!(v, decimal("1.25"));
    assert_ne!(v, decimal("1.26"));
    assert_eq!(as_f64(Some(&v)).to_bits(), 1.25_f64.to_bits());
    for name in ["Decimal", "decimal"] {
        assert_eq!(v.matches_primitive(name), Some(true));
        assert_eq!(Value::Int(1).matches_primitive(name), Some(false));
    }
    assert_eq!(v.matches_primitive("float"), Some(false));
    assert_eq!(v.matches_primitive("unknown"), None);
}

#[test]
fn decimal_comparisons_cover_less_equal_and_greater() {
    use prpl_syntax::ast::BinOp;
    for (op, outcomes) in [
        (BinOp::Eq, [false, true, false]),
        (BinOp::Ne, [true, false, true]),
        (BinOp::Lt, [true, false, false]),
        (BinOp::Le, [true, true, false]),
        (BinOp::Gt, [false, false, true]),
        (BinOp::Ge, [false, true, true]),
    ] {
        for (lhs, expected) in ["0.9", "1.00", "1.01"].into_iter().zip(outcomes) {
            assert_eq!(
                ops::apply_binary(op, &decimal(lhs), &Value::Int(1), 9).unwrap(),
                Value::Bool(expected)
            );
        }
    }
}

#[test]
fn decimal_arithmetic_promotes_both_operands_and_preserves_exact_values() {
    use prpl_syntax::ast::BinOp;
    for (op, left, right, expected) in [
        (BinOp::Add, Value::Int(4), decimal("0.1"), "4.1"),
        (BinOp::Sub, decimal("1.3"), Value::Float(0.5), "0.8"),
        (BinOp::Mul, decimal("1.5"), decimal("2.5"), "3.75"),
        (BinOp::Div, decimal("1"), Value::Int(8), "0.125"),
        (BinOp::Pow, decimal("2"), Value::Int(-2), "0.25"),
        (BinOp::Pow, Value::Int(3), decimal("2"), "9"),
        (BinOp::Pow, decimal("3"), Value::Float(3.0), "27"),
    ] {
        assert_eq!(
            ops::apply_binary(op, &left, &right, 4).unwrap(),
            decimal(expected)
        );
    }
    for (op, rhs, code) in [
        (BinOp::Pow, Value::Float(0.5), "F002"),
        (BinOp::Pow, decimal("1.5"), "F002"),
        (BinOp::Div, decimal("0"), "F004"),
    ] {
        assert!(
            matches!(ops::apply_binary(op, &decimal("2"), &rhs, 4), Err(Control::Fault(f)) if f.code == code && f.line == 4)
        );
    }
    for rhs in [Value::Bool(true), Value::Float(f64::NAN)] {
        for (op, expected) in [
            (BinOp::Eq, Value::Bool(false)),
            (BinOp::Ne, Value::Bool(true)),
            (BinOp::Add, Value::Null),
        ] {
            assert_eq!(
                ops::apply_binary(op, &decimal("1"), &rhs, 6).unwrap(),
                expected
            );
        }
    }
}

#[test]
fn quantity_division_tracks_denominator_units_and_cancellation() {
    use prpl_syntax::ast::BinOp;
    let q = |v, unit: &str, exp| Value::Quantity(v, BTreeMap::from([(unit.into(), exp)]));
    let div = |a, b| ops::apply_binary(BinOp::Div, &a, &b, 19);
    assert_eq!(
        div(q(9.0, "m", 1), q(2.0, "m", 1)).unwrap(),
        Value::Float(4.5)
    );
    assert_eq!(
        div(Value::Float(9.0), q(2.0, "s", 1)).unwrap(),
        q(4.5, "s", -1)
    );
    assert_eq!(
        div(q(9.0, "m", 1), Value::Float(2.0)).unwrap(),
        q(4.5, "m", 1)
    );
    assert!(
        matches!(div(q(2.0,"m",1), Value::Float(-0.0)), Err(Control::Fault(f)) if f.code == "F004" && f.line == 19)
    );
}

#[test]
fn signed_remainders_handle_the_minimum_and_signed_zero() {
    use prpl_syntax::ast::BinOp;
    let rem = |a, b| ops::apply_binary(BinOp::Rem, &a, &b, 7);
    for (a, b, expected) in [(-7, 3, -1), (i64::MIN, -1, 0), (i64::MIN, 3, -2)] {
        assert_eq!(
            rem(Value::Int(a), Value::Int(b)).unwrap(),
            Value::Int(expected)
        );
    }
    assert_eq!(
        rem(Value::Float(-7.5), Value::Float(2.0)).unwrap(),
        Value::Float(-1.5)
    );
    for (a, b) in [
        (Value::Int(3), Value::Int(0)),
        (Value::Float(4.0), Value::Float(-0.0)),
    ] {
        assert!(matches!(rem(a,b), Err(Control::Fault(f)) if f.code == "F004" && f.line == 7));
    }
}

#[test]
fn seeded_integer_generation_includes_both_endpoints() {
    let config = VmConfig {
        seed: 11,
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&config);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..4096 {
        let Value::Int(n) = vm.gen_any_int() else {
            panic!("expected an integer")
        };
        seen.insert(n);
    }
    assert_eq!(seen, (-100..=100).collect());
}

#[test]
fn float_arrays_broadcast_scalars_in_either_position() {
    use prpl_syntax::ast::BinOp;
    let pair = |x, y| Value::List(vec![Value::Float(x), Value::Float(y)]);
    let sub = |a, b| ops::apply_binary(BinOp::Sub, &a, &b, 1).unwrap();
    assert_eq!(sub(pair(3.0, 4.0), Value::Float(1.0)), pair(2.0, 3.0));
    assert_eq!(sub(Value::Float(1.0), pair(3.0, 4.0)), pair(-2.0, -3.0));
    assert_eq!(
        sub(Value::Float(1.0), Value::Float(2.0)),
        Value::Float(-1.0)
    );
    assert!(ops::apply_binary(BinOp::Sub, &Value::Bool(true), &pair(1.0, 2.0), 1).is_err());
}
