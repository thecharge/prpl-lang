//! VM resource, probe and execution budget regressions.
use super::*;

#[test]
fn interpreter_reports_recursion_before_exhausting_the_callers_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let depth = prpl_constants::memory::VM_CALL_LIMIT;
            let code =
                "fn down(n: int): int {\n    if n == 0 { return 7 }\n    return down(n - 1) + 0\n}\n";
            let cfg = VmConfig::default();
            for n in [depth - 1, depth, 10_000, 20] {
                let source = format!("{code}defer print(`cleanup`)\nprint(down({n}))\n");
                let parsed = prpl_syntax::parse(&source, "depth.prpl");
                assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
                let out = run_bundle(parsed.program, &cfg);
                if n < depth {
                    assert_eq!(out.exit_code, 0);
                    assert_eq!(out.stdout, "7\ncleanup\n");
                } else {
                    assert_eq!(out.exit_code, 2);
                    assert_eq!(out.stdout, "cleanup\n");
                    assert_eq!(
                        out.fault,
                        Some(VmFault::new(
                            prpl_diag::code::F008,
                            3,
                            prpl_diag::runtime::CALL_DEPTH,
                        ))
                    );
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn scalar_slots_exclude_closure_maps_and_clones_keep_captures() {
    assert!(size_of::<Value>() <= 10 * size_of::<u64>());
    let src = "let n = 3\nlet f = (x: int) => x + n\nlet g = f\nprint(f(2), g(4))";
    let parsed = prpl_syntax::parse(src, "capture.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcome = run_bundle(parsed.program, &VmConfig::default());
    assert_eq!(outcome.stdout, "5 7\n");
}

#[test]
fn owned_bundle_moves_bodies_and_preserves_entry_order() {
    let source = "print(first())\nexport fn first(): int { return 7 }\nprint(8)\n";
    let parsed = prpl_syntax::parse(source, "move.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let cfg = VmConfig::default();
    assert_eq!(run_bundle(parsed.program.clone(), &cfg).stdout, "7\n8\n");
    let Item::Export { item, .. } = &parsed.program.items[1] else {
        panic!()
    };
    let Item::FnDecl(decl) = item.as_ref() else {
        panic!()
    };
    let statements = decl.body.stmts.as_ptr();
    let mut vm = Vm::new(&cfg);
    let entry = vm.take_declarations(parsed.program);
    assert_eq!(entry.items.len(), 2);
    assert_eq!(vm.functions["first"][0].body.stmts.as_ptr(), statements);
}

#[test]
fn streamed_output_preserves_lines_and_prior_output_on_exit() {
    let cfg = VmConfig::default();
    for ending in ["", "exit `finished`", "assert(false, `stop`)"] {
        let src = format!("print(`α`)\nprint(7, `β`)\nprint(``)\n{ending}\n");
        let program = prpl_syntax::parse(&src, "stream.prpl").program;
        let reference = run_bundle(program.clone(), &cfg);
        let mut bytes = Vec::new();
        let actual = run_bundle_to(program, &cfg, &mut bytes);
        assert_eq!(reference.stdout, "α\n7 β\n\n");
        assert_eq!(bytes, reference.stdout.as_bytes());
        assert_eq!(actual.exit_code, reference.exit_code);
        assert_eq!(actual.exit_message, reference.exit_message);
        assert!(actual.stdout.is_empty());
    }
}

#[test]
fn short_output_stops_at_first_write_failure() {
    let parsed = prpl_syntax::parse("print(`a`)\nprint(`long`)\nexit `late`", "short.prpl");
    let mut buffer = [0; 4];
    let outcome = run_bundle_to(parsed.program, &VmConfig::default(), &mut &mut buffer[..]);
    assert_eq!(&buffer, b"a\nlo");
    assert_eq!(outcome.exit_code, 2);
    assert!(outcome.stdout.is_empty());
    let fault = outcome.fault.unwrap();
    assert_eq!(fault.line, 2);
    assert_eq!(fault.code, prpl_diag::code::F001);
}

#[test]
fn interrupted_wave_restores_parent_scope_and_yields() {
    let parsed = prpl_syntax::parse(
        "let results = for i in 0..4 cap 4 { let xs = [i, i + 1] yield xs }",
        "cancel.prpl",
    );
    let Item::Stmt(stmt) = &parsed.program.items[0] else {
        panic!("expected loop binding")
    };
    for backend in ["tree", "slab", "fixed_slab"] {
        let mut interrupted = 0;
        for max_steps in 1..100 {
            let cfg = VmConfig {
                max_steps,
                memory: Some(MemoryPlan {
                    root: "caller".into(),
                    backend: backend.into(),
                    owners: std::collections::BTreeMap::new(),
                    overrides: std::collections::BTreeMap::new(),
                }),
                ..VmConfig::default()
            };
            let mut vm = Vm::new(&cfg);
            vm.boundaries.push(MemBoundary::new(4096));
            vm.yield_line = 42;
            vm.yield_buf = Some(vec![Value::Int(73)]);
            vm.push_mem_scope();
            assert!(vm.charge_alloc(32, 1).is_ok());
            match vm.exec_stmt(stmt) {
                Control::Next => break,
                Control::Fault(f) => assert_eq!(f.code, "F006"),
                other => panic!("unexpected {other:?}"),
            }
            interrupted += 1;
            assert_eq!(vm.yield_line, 42);
            assert_eq!(vm.yield_buf, Some(vec![Value::Int(73)]));
            assert_eq!(vm.live_bytes, 32, "step {max_steps}");
            vm.pop_mem_scope(0);
            assert_eq!(vm.live_bytes, 0, "step {max_steps}");
            assert_eq!(vm.boundaries[0].used_bytes, 0);
            assert_eq!(vm.slots.acquired, vm.slots.released);
        }
        // The binding takes one step, then each round and inner let take one each.
        assert_eq!(interrupted, 8);
    }
}

#[test]
fn rejected_range_leaves_nested_accounts_unchanged() {
    let cfg = VmConfig {
        global_mem_budget: Some(64),
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&cfg);
    vm.boundaries.push(MemBoundary::new(48));
    vm.push_mem_scope();
    assert!(vm.range_values(0, 2, false, 1).is_ok());
    vm.boundaries.push(MemBoundary::new(64));
    assert!(matches!(
        vm.range_values(0, 1, false, 2),
        Err(Control::MemFull(_))
    ));
    assert_eq!(vm.boundaries[0].used_bytes, 32);
    assert_eq!(vm.boundaries[1].used_bytes, 0);
    assert_eq!(vm.live_bytes, 32);
    assert_eq!(vm.probe.bytes, 32);
    assert_eq!(vm.slots.acquired, 2);
    vm.boundaries.pop();
    vm.pop_mem_scope(0);
    assert_eq!(vm.live_bytes, 0);
    assert_eq!(vm.boundaries[0].used_bytes, 0);
}

#[test]
fn rejected_range_leaves_global_budget_available() {
    let cfg = VmConfig {
        global_mem_budget: Some(64),
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&cfg);
    assert!(matches!(
        vm.range_values(0, i64::MAX / 16, false, 3),
        Err(Control::Fault(_))
    ));
    assert_eq!(vm.probe.bytes, 0);
    assert!(vm.range_values(0, 6, false, 4).is_ok());
    assert_eq!(vm.live_bytes, 64);
    assert_eq!(vm.slots.released, 0);
}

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
        mut_arg: false,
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
fn packed_float_list_runs_through_std_sort() {
    use prpl_syntax::ast::Expr;
    use std::sync::Arc;
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    let parsed = prpl_syntax::parse(
        "use `std/sort`\nfn go(xs: float[]): float[] { return sort.radix(xs) }\n",
        "packed_sort.prpl",
    );
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    vm.register_decls(&parsed.program);
    let floats = Arc::new(crate::float_row::FloatRow::plain(vec![3.5, 1.5, 2.5]));
    vm.scopes[0].insert("input".into(), Value::FloatList(floats));
    let ident = |name: &str| Expr::Ident {
        mut_arg: false,
        span: None,
        name: name.into(),
        line: 2,
    };
    let call = Expr::Call {
        callee: Box::new(ident("go")),
        args: vec![(false, ident("input"))],
        line: 2,
    };
    assert_eq!(
        vm.eval_expr(&call).ok(),
        Some(Value::List(vec![
            Value::Float(1.5),
            Value::Float(2.5),
            Value::Float(3.5),
        ]))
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

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn f006_step_limit_reports_steps_and_elapsed_ms() {
    use std::time::{Duration, Instant};

    let cfg = VmConfig {
        max_steps: 5,
        test_deadline: Some((Instant::now() + Duration::from_secs(60), 60_000)),
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&cfg);
    for _ in 0..5 {
        assert!(vm.step(10).is_ok());
    }
    let Err(Control::Fault(fault)) = vm.step(11) else {
        panic!("expected F006 step limit fault");
    };
    assert_eq!(fault.code, prpl_diag::code::F006);
    assert_eq!(fault.line, 11);
    assert!(fault.message.contains(prpl_diag::runtime::STEP_LIMIT));
    assert!(fault.message.contains("steps=6"));
    assert!(fault.message.contains("limit=5"));
    assert!(fault.message.contains("elapsed_ms="));
    assert!(!fault.message.contains("time limit"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn f006_deadline_timeout_reports_elapsed_ms_and_steps() {
    let cfg = VmConfig {
        max_steps: 10_000,
        test_deadline: Some((std::time::Instant::now(), 15)),
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&cfg);
    for _ in 0..255 {
        assert!(vm.step(20).is_ok());
    }
    let Err(Control::Fault(fault)) = vm.step(21) else {
        panic!("expected F006 deadline fault");
    };
    assert_eq!(fault.code, prpl_diag::code::F006);
    assert_eq!(fault.line, 21);
    assert!(fault.message.contains(&prpl_diag::testing::timeout(15)));
    assert!(fault.message.contains("elapsed_ms="));
    assert!(fault.message.contains("steps=256"));
    assert!(!fault.message.contains(prpl_diag::runtime::STEP_LIMIT));
}
