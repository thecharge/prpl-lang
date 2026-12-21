//! Exercise hosted code generation and overload dispatch using checked PRPL programs.
use super::{PirModule, emit_sync_val_module, needs_value_emitter};
use crate::native_launch::run_cmd_retry;

fn lower(source: &str) -> PirModule {
    let parsed = prpl_syntax::parse(source, "dispatch.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "dispatch.prpl");
    assert!(
        checked
            .diags
            .iter()
            .all(|d| d.severity != prpl_diag::Severity::Error),
        "{:?}",
        checked.diags
    );
    prpl_pir::lower_program(&parsed.program, &checked)
}

#[test]
fn list_aliases_require_values_even_without_a_list_literal() {
    use super::{PirExpr, PirStmt, Ty, stmts_need_val};
    for (ty, rich) in [(Ty::List(Box::new(Ty::Int)), true), (Ty::Int, false)] {
        let alias = PirStmt::Let {
            name: "alias".into(),
            value: PirExpr::Var("original".into(), ty.clone()),
            ty,
        };
        assert_eq!(stmts_need_val(&[alias]), rich);
    }
}

#[test]
fn exit_and_print_use_the_correct_representation() {
    for (source, rich) in [
        ("exit `failure`", false),
        ("exit 7", true),
        ("print(42)", false),
        ("print(0.5)", true),
    ] {
        assert_eq!(needs_value_emitter(&lower(source), None), rich, "{source}");
    }
}

#[test]
fn hosted_dispatch_checks_tags_and_required_fields_before_calling_an_overload() {
    let source = r"
type Sale = { amount: int, code: int = 0, name: text = `sale`, note?: text }
type Item = { price: int }
fn kind(value: int): int { return 1 }
fn kind(value: bool): int { return 2 }
fn kind(value: float): int { return 3 }
fn kind(value: text): int { return 4 }
fn kind(value: int[]): int { return 5 }
fn kind(value: Sale): int { return 6 }
fn kind(value: Item): int { return 7 }
print(kind(42))
print(kind(true))
print(kind(3.5))
print(kind(`abc`))
print(kind([1, 2]))
let sale: Sale = { amount: 10 }
let item: Item = { price: 4 }
print(kind(sale))
print(kind(item))
";
    let c = emit_sync_val_module(&lower(source), None).unwrap();
    for tag in ["PV_INT", "PV_BOOL", "PV_FLOAT", "PV_TEXT", "PV_LIST"] {
        assert!(
            c.contains(&format!("_argc == 1 && _argv[0].tag == {tag}")),
            "{tag}"
        );
    }
    for key in ["amount", "price"] {
        assert!(
            c.contains(&format!(
                "pv_rec_has_all(_argv[0], 1, (const char *[]){{ \"{key}\" }})"
            )),
            "{key}"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("dispatch");
    crate::compile_c11_to_binary(&c, &binary).unwrap();
    let result = run_cmd_retry(&mut std::process::Command::new(binary));
    assert!(result.status.success());
    assert_eq!(result.stdout, b"1\n2\n3\n4\n5\n6\n7\n");
    assert!(result.stderr.is_empty());
}

#[test]
fn external_arguments_run_once_in_source_order() {
    let source = r"
extern fn sample(): float
extern fn combine(a: float, b: float): float
extern fn invert(flag: bool): bool
extern fn label(value: text): text
extern fn remember(n: int)
extern fn count(): int
print(combine(sample(), sample()))
print(count())
print(invert(false))
print(label(`ready`))
remember(9)
print(count())
";
    let mut c = emit_sync_val_module(&lower(source), None).unwrap();
    // Both union fields may read as zero for false. Require the boolean conversion itself.
    assert!(c.contains("invert(pv_truthy("));
    c.push_str(
        r"
static int64_t samples;
double sample(void) { return ++samples; }
double combine(double a, double b) { return 10 * a + b; }
bool invert(bool flag) { return !flag; }
const char *label(const char *value) { return value; }
void remember(int64_t n) { samples = n; }
int64_t count(void) { return samples; }
",
    );
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("foreign");
    crate::compile_c11_to_binary(&c, &binary).unwrap();
    let result = run_cmd_retry(&mut std::process::Command::new(binary));
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "12.0\n2\ntrue\nready\n9\n"
    );
    assert!(result.stderr.is_empty());
}

#[test]
fn local_aliases_and_mutable_parameters_do_not_become_closures() {
    use super::{PirExpr, Ty, ValEmitter};
    let module = lower("fn id(n: int): int { return n }\nfn bump(mut n: int) { n += 1 }");
    let mut em = ValEmitter::new(&module);
    for (name, expected) in [
        ("id", "pv_fn(prpl_fn_id, NULL)"),
        ("bump", "prpl_v_bump"),
        ("other", "prpl_v_other"),
    ] {
        assert_eq!(
            em.emit_expr(
                &mut String::new(),
                &PirExpr::Var(name.into(), Ty::Unknown),
                ""
            ),
            expected
        );
    }
    em.local_vars.push(["id".to_owned()].into());
    assert_eq!(
        em.emit_expr(&mut String::new(), &PirExpr::Var("id".into(), Ty::Int), ""),
        "prpl_v_id"
    );
}

#[test]
fn loop_reclamation_checks_effects_nested_in_conditions_and_prints() {
    use super::{PirExpr, PirStmt, Ty, helpers::can_rewind_loop};
    use prpl_pir::PirPrintPart;
    use prpl_syntax::ast::AssignOp;
    let module = lower(
        "fn id(n: int): int { return n }\nfn bump(mut n: int) { n += 1 }\nextern fn external(n: int): int",
    );
    let call = |name: &str| PirExpr::Call {
        callee: name.into(),
        line: 1,
        args: vec![PirExpr::Var("n".into(), Ty::Int)],
        ret_ty: Ty::Int,
    };
    for (name, safe) in [("id", true), ("bump", false), ("external", false)] {
        let condition = call(name);
        let print = PirStmt::Print(vec![PirPrintPart::Expr(call(name), Ty::Int)]);
        assert_eq!(can_rewind_loop(&module, Some(&condition), &[]), safe);
        assert_eq!(can_rewind_loop(&module, None, &[print]), safe);
    }
    let assign = |value| PirStmt::Assign {
        name: "n".into(),
        op: AssignOp::Set,
        value,
    };
    for (value, safe) in [
        (PirExpr::Int(1), true),
        (PirExpr::Text("held".into()), false),
        (call("bump"), false),
    ] {
        let nested = PirStmt::While {
            cond: PirExpr::Bool(true),
            body: vec![assign(value)],
        };
        assert_eq!(can_rewind_loop(&module, None, &[nested]), safe);
    }
    let closure = PirExpr::Lambda {
        params: vec![],
        body: vec![],
        ret_ty: Ty::Void,
    };
    let indirect = PirExpr::IndirectCall {
        callee: Box::new(PirExpr::Var("f".into(), Ty::Unknown)),
        args: vec![],
        ret_ty: Ty::Void,
    };
    let update = PirExpr::MethodCall {
        receiver: Box::new(PirExpr::Var("items".into(), Ty::Unknown)),
        method: "push".into(),
        args: vec![PirExpr::Int(1)],
        ret_ty: Ty::Void,
    };
    for stmt in [
        PirStmt::Expr(closure),
        PirStmt::Expr(indirect),
        PirStmt::Expr(update),
        PirStmt::Defer(call("id")),
        PirStmt::Yield(PirExpr::Int(1)),
    ] {
        assert!(!can_rewind_loop(&module, None, &[stmt]));
    }
}

#[test]
fn nested_yields_keep_only_effects_escaping_the_collection() {
    use super::{PirExpr, PirStmt, Ty, helpers::body_retains_loop_alloc};
    let module = lower("extern fn external(): int");
    let effect = PirExpr::Call {
        callee: "external".into(),
        args: vec![],
        ret_ty: Ty::Int,
        line: 1,
    };
    for (value, escapes) in [(PirExpr::Int(1), false), (effect, true)] {
        let collection = PirExpr::ForExpr(Box::new(PirStmt::Forever {
            body: vec![PirStmt::Yield(value), PirStmt::Stop],
        }));
        let body = [PirStmt::Expr(collection)];
        assert_eq!(body_retains_loop_alloc(&module, &body), escapes);
    }
}

#[test]
fn stage_failure_recovers_and_csv_columns_use_their_declared_types() {
    let source = r"
type Row = { n: int = 17, label: text = `empty`, score: float, valid: bool }
@stage(`train`)
fn train(): int or NodeError { return 7 }
let rows = read(`input.csv`) as Row[] or exit `missing rows`
print(rows[0].n, rows[0].label, rows[0].score, rows[0].valid)
print(rows[1].n, rows[1].label, rows[1].score, rows[1].valid)
print(rows[0].score is float, rows[1].valid is bool)
print(train() or -1)
";
    let c = emit_sync_val_module(&lower(source), None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("stage");
    crate::compile_c11_to_binary(&c, &binary).unwrap();
    let run = |setting: Option<(&str, &str)>| {
        let mut command = std::process::Command::new(&binary);
        command.current_dir(dir.path()).env_clear();
        if let Some((key, value)) = setting {
            command.env(key, value);
        }
        run_cmd_retry(&mut command)
    };
    let missing = run(None);
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(missing.stderr, b"missing rows\n");
    std::fs::write(
        dir.path().join("input.csv"),
        "label,valid,n,score\nfirst,true,42,3.5\n,false,,1.5\n",
    )
    .unwrap();
    for (setting, expected) in [
        (Some((prpl_constants::env::FAIL_STAGE, "train")), -1),
        (
            Some((prpl_constants::env::STAGE_ADDR, "invalid-address")),
            -1,
        ),
        (None, 7),
    ] {
        let result = run(setting);
        assert!(result.status.success());
        assert_eq!(
            String::from_utf8(result.stdout).unwrap(),
            format!("42 first 3.5 true\n17 empty 1.5 false\ntrue true\n{expected}\n")
        );
        assert!(result.stderr.is_empty());
    }
}

fn run_value_program(source: &str) -> std::process::Output {
    let c = emit_sync_val_module(&lower(source), None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("control");
    crate::compile_c11_to_binary(&c, &binary).unwrap();
    run_cmd_retry(std::process::Command::new(binary).env_clear())
}

#[test]
fn value_exit_stops_before_the_next_statement() {
    for (exit, code, error) in [("exit", 0, ""), ("exit 7", 1, "7\n")] {
        let result = run_value_program(&format!("print(1)\n{exit}\nprint(2)\n"));
        assert_eq!(result.status.code(), Some(code));
        assert_eq!(result.stdout, b"1\n");
        assert_eq!(result.stderr, error.as_bytes());
    }
}

#[test]
fn spread_checks_the_final_field_before_printing() {
    for (port, code, output, error) in [
        (0, 2, "", "F005: port: choose a port (line 4)\n"),
        (65535, 0, "65535\n", ""),
    ] {
        let result = run_value_program(&format!(
            r"type Port = int(1, 65535, `choose a port`)
type Listener = {{ port: Port }}
let config = {{ port: {port} }}
let listener: Listener = {{ ...config }}
print(listener.port)
"
        ));
        assert_eq!(result.status.code(), Some(code));
        assert_eq!(result.stdout, output.as_bytes());
        assert_eq!(result.stderr, error.as_bytes());
    }
}

#[test]
fn empty_range_node_has_no_field_array() {
    let mut c = String::new();
    let empty = prpl_syntax::record_ranges::MergedRange::Record(Vec::new());
    super::record_ranges::emit(&mut c, "", "root", &[empty], 9);
    assert!(c.contains("{NULL, 0, 0, NULL, 0}"));
    assert!(!c.contains("root_fields_"));
    assert!(c.contains("pv_check_merged_ranges(root, root_rules, 9);"));
}

#[test]
fn shadowed_intrinsics_use_value_dispatch_only_where_needed() {
    let source = r"
fn len(a: text): int { return 7 }
fn call(): int { return 1 + len(`abc`) }
fn show(n: int) { print(n) }
show(call())
";
    let module = lower(source);
    let emitter = super::ValEmitter::new(&module);
    assert!(!emitter.unboxed_sigs.contains_key("call"));
    assert!(emitter.unboxed_sigs.contains_key("show"));
    let output = run_value_program(source);
    assert_eq!(output.stdout, b"8\n");
    assert!(output.status.success());
    let scalar = lower("fn abs(i: int): int { return 7 }\nprint(abs(1))");
    assert!(needs_value_emitter(&scalar, None));
}

#[test]
fn text_comparisons_evaluate_each_operand_once_in_order() {
    let source = r"
fn sample(n: int): text { print(n)
    return `word` }
fn compare(): bool { return sample(1) == sample(2) }
fn different(s: text): bool { return s != `word` }
print(compare())
print(different(`ward`), different(`word`), different(`words`))
";
    let output = run_value_program(source);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "1\n2\ntrue\ntrue false true\n"
    );
}

#[test]
fn specialized_length_distinguishes_unicode_and_list_views() {
    let source = r"
fn chars(s: text): int { return len(s) }
fn count(xs: int[]): int { return len(xs) }
fn filled(n: int): int { return len(fill(n, 1)) }
print(chars(`éλ`), count([3, 5, 7]), filled(4))
";
    let module = lower(source);
    let emitter = super::ValEmitter::new(&module);
    for name in ["chars", "count", "filled"] {
        assert!(
            emitter.unboxed_sigs.contains_key(name),
            "{name} {:?}",
            module.functions
        );
    }
    let output = run_value_program(source);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"2 3 4\n");
}

#[test]
fn scalar_negation_preserves_fractional_values_and_boolean_types() {
    let source = r"
fn negative(x: float): float { return -x }
fn negate(x: int): int { return -x }
fn inverse(x: bool): bool { return !x }
print(negative(1.25), negate(7), inverse(false))
";
    let output = run_value_program(source);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"-1.25 -7 true\n");
}

#[test]
fn function_representation_follows_the_signature_and_body() {
    for (source, rich) in [
        ("fn identity(n: int): int { return n }", false),
        ("fn main() { print(1) }", false),
        ("fn main(args: text[]) { print(1) }", true),
        ("fn report() { print(1.25) }", true),
        ("fn report() { defer print(1)\nassert(true) }", true),
        ("fn report(n: int = 2) { print(n) }", true),
        (
            "fn f(n: int) { print(1) }\nfn f(n: bool) { print(2) }",
            true,
        ),
        ("fn abs(n: int): int { return n }", true),
    ] {
        let module = lower(source);
        assert_eq!(needs_value_emitter(&module, None), rich, "{source}");
    }
}

#[test]
fn nested_control_flow_keeps_each_body_inside_its_generated_scope() {
    use super::{PirExpr, PirStmt, ValEmitter};
    let body = || vec![PirStmt::Exit(None)];
    let cases = [
        (
            PirStmt::ForRecordList {
                var: "row".into(),
                record_name: "Item".into(),
                list_var: "items".into(),
                body: body(),
            },
            4,
            1,
            0,
        ),
        (PirStmt::Forever { body: body() }, 4, 1, 1),
        (
            PirStmt::While {
                cond: PirExpr::Bool(true),
                body: body(),
            },
            4,
            1,
            1,
        ),
        (
            PirStmt::MemLimit {
                limit_bytes: 1024,
                body: body(),
            },
            4,
            1,
            1,
        ),
        (
            PirStmt::ForRange {
                var: "i".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(2),
                body: body(),
            },
            4,
            1,
            1,
        ),
        (
            PirStmt::CapFor {
                var: "i".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(2),
                cap: 1,
                body: body(),
            },
            6,
            1,
            0,
        ),
        (
            PirStmt::ForEach {
                pat_names: vec!["item".into()],
                iter: PirExpr::Text("sample".into()),
                cap: None,
                body: body(),
            },
            5,
            3,
            3, // list, stream, text
        ),
    ];
    let module = lower("print(1)");
    for (stmt, depth, copies, saves) in cases {
        let mut c = String::new();
        ValEmitter::new(&module).emit_block(&mut c, &[stmt], 3, false);
        let expected = format!("{}exit(0);", "    ".repeat(depth));
        assert_eq!(
            c.lines().filter(|line| *line == expected).count(),
            copies,
            "{c}"
        );
        assert_eq!(c.matches("prpl_arena_save()").count(), saves, "{c}");
    }
}

#[test]
fn scalar_number_operations_distinguish_integer_and_fractional_addition() {
    let source = r"
fn add(n: int): int { return n + 1 }
fn increase(n: float): float { return n + 0.25 }
print(add(41), increase(1.25))
";
    let success = run_value_program(source);
    assert!(success.status.success());
    assert_eq!(success.stdout, b"42 1.5\n");
    let overflow =
        run_value_program("fn add(n: int): int { return n + 1 }\nprint(add(9223372036854775807))");
    assert_eq!(overflow.status.code(), Some(2));
    assert!(overflow.stderr.starts_with(b"F002"));
}

#[test]
fn only_module_reads_need_shared_storage() {
    let source = r"type Person = { name: text }
let p: Person = { name: `Ada` }
let age = 42
let local = 1
fn read(): text { return p.name }
fn value(): int { return age }
fn shadow(local: int): int { return local }
";
    let module = lower(source);
    let captures = super::module_bindings::captured(&module);
    assert_eq!(captures, ["age".to_owned(), "p".to_owned()].into());
    let c = emit_sync_val_module(&module, None).unwrap();
    assert!(c.contains("static prpl_val_t prpl_v_p;"));
    assert!(!c.contains("static prpl_val_t prpl_v_local;"));
}

#[test]
fn destructured_module_fields_survive_function_capture() {
    let source = r"type Reading = { value: int, spare: int }
let row: Reading = { value: 42, spare: 7 }
let { value: measured, spare } = row
fn read(): int { return measured }
fn shadow(spare: int): int { return spare }
print(read(), shadow(3), spare)
";
    let module = lower(source);
    let captures = super::module_bindings::captured(&module);
    assert_eq!(captures, ["measured".to_owned()].into());
    let parsed = prpl_syntax::parse(source, "capture.prpl");
    let vm = prpl_vm::run_program(&parsed.program, &prpl_vm::VmConfig::default());
    assert_eq!(vm.exit_code, 0);
    assert_eq!(vm.stdout, "42 3 7\n");
    let native = run_value_program(source);
    assert!(native.status.success());
    assert_eq!(native.stdout, vm.stdout.as_bytes());
}

#[test]
fn csv_handles_wide_quoted_records_and_rejects_malformed_input() {
    let source = r"
type Row = { label: text, n: int }
let name = `wide.csv`
let dynamic = read(name) as Row[] or []
let rows = read(`wide.csv`) as Row[] or exit `invalid input`
assert(dynamic == rows)
print(rows[0].label, rows[0].n)
";
    let c = emit_sync_val_module(&lower(source), None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("wide");
    crate::compile_c11_to_binary(&c, &binary).unwrap();
    let csv = dir.path().join("wide.csv");
    let run = || run_cmd_retry(std::process::Command::new(&binary).current_dir(dir.path()));
    for invalid in [
        "label,n\nx,12bad\n",
        "label,n\n\"unfinished,1",
        "label,n\nx,1,2\n",
        "label,label,n\nx,y,2\n",
    ] {
        std::fs::write(&csv, invalid).unwrap();
        let out = run();
        assert_eq!(out.status.code(), Some(1), "{invalid}");
        assert_eq!(out.stderr, b"invalid input\n");
    }
    let columns = (0..70)
        .map(|i| format!("column{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let text = "v".repeat(9000);
    std::fs::write(
        csv,
        format!(
            "{columns},label,n\r\n{}\"{text},\"\"quoted\"\"\nline\",42\r\n",
            "0,".repeat(70)
        ),
    )
    .unwrap();
    let result = run();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        format!("{text},\"quoted\"\nline 42\n")
    );
}

#[test]
fn loop_reclamation_follows_helpers_that_mutate_shared_handles() {
    use super::{PirExpr, Ty, helpers::can_rewind_loop};
    let module = lower(
        r"use `std/board`
fn store(b: Board<int>, i: int) { board.put(b, text(i), i) }
fn relay(b: Board<int>, i: int) { store(b, i) }
fn pure(i: int): int { return i }
",
    );
    for (name, safe) in [("store", false), ("relay", false), ("pure", true)] {
        let call = PirExpr::Call {
            callee: name.into(),
            line: 1,
            args: vec![],
            ret_ty: Ty::Void,
        };
        assert_eq!(can_rewind_loop(&module, Some(&call), &[]), safe, "{name}");
    }
}

#[test]
fn guarded_packed_reduction_preserves_checked_fallback() {
    let source = r"
fn sum(a: int[], b: int[]): int {
    let mut total = 4
    for i in 0..a.len { total += a[i] * b[i] }
    return total
}
fn main() { print(sum([1, 2], [3, 4])) }
";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("if (!pv_try_packed_sum(&prpl_v_total"));
    assert!(code.contains("pv_add(prpl_v_total, pv_mul(pv_index"));
    for variant in [source.replace("0..", "1.."), source.replace("b[i]", "b[0]")] {
        let code = emit_sync_val_module(&lower(&variant), None).unwrap();
        assert!(!code.contains("if (!pv_try_packed_sum("));
    }
}

#[test]
fn parallel_list_results_require_independent_lanes() {
    let source = r"
fn row(x: int): int[] {
    let mut flags = for i in 0..32 { yield false }
    flags[x] = true
    if flags[x] { return [x, x+1] }
    return []
}
fn main() {
    let rows = for i in 0..8 cap 4 { yield row(i) }
    print(rows)
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("= pv_false_range("));
    assert!(code.contains("= prpl_cap_copy(&_ctx->outputs[_slot]"));
    assert!(code.contains("prpl_cap_collect(_capw"));
    let ordered = source.replace("flags[x] = true", "flags[x] = true\n    print(x)");
    let code = emit_sync_val_module(&lower(&ordered), None).unwrap();
    assert!(!code.contains("= prpl_cap_copy(&_ctx->outputs[_slot]"));
}

#[test]
fn paired_reductions_require_independent_totals_and_a_shared_operand() {
    let source = r"
fn sum(q: int[], a: int[], b: int[]): int {
    let mut x = 0
    let mut y = 0
    for i in 0..q.len {
        x += q[i] * a[i]
        y += q[i] * b[i]
    }
    return x + y
}
fn main() { print(sum([1], [2], [3])) }
";
    let paired = |src: &str| {
        emit_sync_val_module(&lower(src), None)
            .unwrap()
            .contains("if (!pv_try_packed_pair(")
    };
    assert!(paired(source));
    assert!(!paired(&source.replace("y +=", "x +=")));
    assert!(!paired(&source.replace("q[i] * b", "a[i] * b")));
    assert!(!paired(&source.replace("b[i]", "b[0]")));
}

#[test]
fn parallel_list_results_follow_nested_pattern_effects() {
    let source = r"
fn row(x: int): int[] {
    let [{ score: value }] = [{ score: x }]
    return [value]
}
fn main() {
    let rows = for i in 0..8 cap 4 { yield row(i) }
    print(rows)
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("= prpl_cap_copy(&_ctx->outputs[_slot]"));
    let ordered = source.replace("score: value", "score: value = effect(x)");
    let effect = "fn effect(x: int): int { print(x)
 return x }
";
    let code = emit_sync_val_module(&lower(&format!("{effect}{ordered}")), None).unwrap();
    assert!(!code.contains("= prpl_cap_copy(&_ctx->outputs[_slot]"));
}

#[test]
fn destructured_shared_ring_cannot_run_in_parallel() {
    let source = r"use `std/queue`
fn row(shared: Ring<int>, x: int): int[] {
    let [{ handle }] = [{ handle: shared }]
    queue.push(handle, x)
    return [x]
}
fn main() {
    let shared: Ring<int> = queue.ring(8)
    let rows = for i in 0..8 cap 4 { yield row(shared, i) }
    print(rows)
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("#pragma message(PRPL_MSG_CAP_ORDERED)"));
    assert!(!code.contains("= prpl_cap_copy(&_ctx->outputs[_slot]"));
}

#[test]
fn mutable_views_respect_shadowed_builtins() {
    let source = r"
fn abs(i: int): int { return 7 }
fn update(mut ids: int[], k: int) { ids[0] = abs(k) }
fn main() {
    let mut ids = [42]
    update(ids, -1)
    print(ids[0])
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(!code.contains("prpl_ufn_update("));
    let output = run_value_program(source);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"7\n");
}

#[test]
fn fixed_numeric_updates_use_native_views_until_an_alias_escapes() {
    let source = r"
fn update(mut ids: int[], mut scores: float[], k: int) {
    if scores[k] > scores[0] {
        ids[0] = ids[k]
        scores[0] = scores[k]
    }
}
fn main() {
    let mut ids = [42, 17]
    let mut scores = [0.125, 0.5]
    update(ids, scores, 1)
    print(ids)
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    let body = code.split_once("static void prpl_ufn_update(").unwrap().1;
    let body = body
        .split_once("static prpl_val_t prpl_fn_update(")
        .unwrap()
        .0;
    assert!(body.contains("prpl_uvec_f64_at("));
    assert!(body.contains("prpl_uvec_i64_at("));
    assert!(!body.contains("pv_bind(") && !body.contains("prpl_val_t"));
    let alias = source.replace("if scores[k]", "let old = ids\n    if scores[k]");
    let code = emit_sync_val_module(&lower(&alias), None).unwrap();
    assert!(!code.contains("static void prpl_ufn_update("));
}

#[test]
fn float_row_workers_copy_results_and_reject_effects() {
    let source = r"
fn scale(xs: float[], k: float): float[] {
    let values = for x in xs { yield x / k }
    return values
}
fn main() {
    let rows = [[1.0, 3.0], [4.0, 5.0]]
    let out = for row in rows cap 2 { yield scale(row, 2.0) }
    print(out)
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("= prpl_cap_copy(&_ctx->outputs[_slot]"));
    let effect = source.replace("return values", "print(k)\n    return values");
    let ordered = emit_sync_val_module(&lower(&effect), None).unwrap();
    assert!(ordered.contains("#pragma message(PRPL_MSG_CAP_ORDERED)"));
}

#[test]
fn adjacent_byte_products_require_shared_local_inputs() {
    let pair = |second: &str| {
        let src = format!(
            "fn pair(q: int[], a: int[], b: int[]): int {{\n let x = dot_i8(q, a)\n let y = {second}\n return x + y\n}}\nfn main() {{ print(pair([1], [2], [3])) }}"
        );
        emit_sync_val_module(&lower(&src), None)
            .unwrap()
            .contains("if (!pv_equal_byte_pair(")
    };
    assert!(pair("dot_i8(q, b)"));
    assert!(!pair("dot_i8(a, b)"));
    assert!(!pair("dot_i8(q, [x])"));
}

#[test]
fn paired_products_preserve_length_faults() {
    let source = r"
fn sum_pair(q: int[], a: int[], b: int[]): int {
    let x = dot_i8(q, a)
    let y = dot_i8(q, b)
    return x + y
}
fn main() {
    let q = for i in 0..65 { yield i }
    let b = for i in 0..66 { yield i }
    print(sum_pair(q, q, b))
}
";
    let result = run_value_program(source);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("F005"),
        "{result:?}"
    );
}

#[test]
fn suspended_generators_retain_nested_record_and_stream_cursors() {
    let source = r"
type Reading = { label: text }
fn select(rows: Reading[]): yield text {
    for row in rows {
        if row.label != `` { yield row.label }
    }
}
fn flatten(rows: Reading[]): yield text {
    for label in select(rows) {
        for letter in label { yield letter }
    }
}
fn main() {
    let rows: Reading[] = [{ label: `a` }, { label: `` }, { label: `βc` }]
    for letter in flatten(rows) { print(letter) }
}";
    let result = run_value_program(source);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, "a\nβ\nc\n".as_bytes());
}

#[test]
fn parallel_record_results_keep_text_after_workers_rewind() {
    let source = r"
type Reading = { station: text, value: int }
fn parse_row(line: text): Reading {
    let [station, value] = line.split(`;`)
    return {station: station, value: int(value)}
}
fn main() {
    let lines = [`east;2`, `west;3`, `south;4`]
    let rows = for line in lines cap 2 { yield parse_row(line) }
    for row in rows { print(row.station, row.value) }
}";
    let emitted = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(emitted.contains("= prpl_cap_copy(&_ctx->outputs[_slot]"));
    let result = run_value_program(source);
    assert_eq!(result.stdout, b"east 2\nwest 3\nsouth 4\n");
    let ordered = source.replace("let [station", "print(line)\n    let [station");
    let code = emit_sync_val_module(&lower(&ordered), None).unwrap();
    assert!(!code.contains("= prpl_cap_copy(&_ctx->outputs[_slot]"));
}

#[test]
fn generation_marks_only_fuse_matching_keys_and_preserve_negative_indices() {
    let source = r"
fn main() {
    let mut seen = for i in 0..5 { yield false }
    let edges = [0, 0, -1, 4, 1, 1]
    for row in edges {
        if seen[row] { skip }
        seen[row] = true
        print(row)
    }
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("if (pv_test_and_mark("));
    let out = run_value_program(source);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"0\n-1\n1\n");
    let other = source.replace("seen[row] = true", "seen[2] = true");
    let code = emit_sync_val_module(&lower(&other), None).unwrap();
    assert!(!code.contains("if (pv_test_and_mark("));
    let out = run_value_program(&other);
    assert_eq!(out.stdout, b"0\n0\n-1\n4\n1\n1\n");
}

#[test]
fn suspended_generators_keep_their_rows_across_consumer_rewinds() {
    let source = r"
fn values(): yield text {
    let rows = `a,b,c`.split(`,`)
    for row in rows { yield row }
}
fn main() {
    for value in values() { print(value) }
}";
    let out = run_value_program(source);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\nb\nc\n");
}

#[test]
fn escaping_file_windows_keep_owned_text() {
    let source = r"
fn main() {
    let mut last = ``
    for chunk in read_chunks(`test`, 1024) or exit `read` {
        last = chunk
    }
    print(last)
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(!code.contains("while (pv_next_window("));
    let copied = source.replace("last = chunk", "last = chunk.trim()");
    let code = emit_sync_val_module(&lower(&copied), None).unwrap();
    assert!(code.contains("while (pv_next_window("));
}

#[test]
fn or_return_unwinds_defers_and_float_list_unboxes_zero_copy() {
    let source = r"
use `std/board`
fn dot(a: float[], b: float[]): float {
    let mut sum = 0.0
    for i in 0..a.len {
        sum += a[i] * b[i]
    }
    return sum
}
fn probe(store: Board<int>): int {
    defer print(`first`)
    defer print(`second`)
    let v = board.get(store, `missing`) or return -1
    return v
}
fn main() {
    let store: Board<int> = board.open()
    print(probe(store))
    print(dot([1.5, 2.0], [2.0, 3.0]))
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("prpl_uvec_f64_from_pv("));
    let out = run_value_program(source);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"second\nfirst\n-1\n9.0\n");
}

#[test]
fn decimal_literals_and_type_queries_use_boxed_values() {
    use super::{PirExpr, ValEmitter, expr_needs_val};
    let module = lower("print(1)");
    let mut emitter = ValEmitter::new(&module);
    let decimal = PirExpr::Decimal("1.20".into());
    assert!(expr_needs_val(&decimal));
    assert!(!expr_needs_val(&PirExpr::Int(1)));
    let mut out = String::new();
    let test = PirExpr::Is {
        expr: Box::new(decimal),
        target: prpl_pir::PirIsTarget::Named {
            path: vec!["decimal".into()],
            bindings: vec![],
        },
    };
    let code = emitter.emit_expr(&mut out, &test, "");
    assert!(out.contains(r#"pv_dec("1.20")"#), "{out}");
    assert!(code.contains(".tag == PV_DECIMAL"), "{code}");
}
