//! Exercise the integer PIR executor separately from VM-backed tier tracking.
use prpl_backend_cranelift::TierUpJitEngine;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::{ast::Program, parse};
use prpl_vm::{VmConfig, run_program};

fn lower(source: &str) -> (Program, PirModule) {
    let file = "direct.prpl";
    let parsed = parse(source, file);
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, file);
    let module = lower_program(&parsed.program, &checked);
    (parsed.program, module)
}

#[test]
fn arithmetic_faults_do_not_poison_later_calls() {
    let mut engine = TierUpJitEngine::new(2);
    for (expression, message) in [
        ("7 / 0", "F004: division by zero"),
        ("7 % 0", "F004: division by zero"),
        ("-9223372036854775808 / -1", "F002: whole-number overflow"),
        ("-9223372036854775808 % -1", "F002: whole-number overflow"),
        ("2 ^ -1", "F002: negative exponent"),
        ("9223372036854775807 + 1", "F002: overflow"),
    ] {
        let (_, module) = lower(&format!("print({expression})"));
        assert_eq!(
            engine.run_module(&module).unwrap_err(),
            message,
            "{expression}"
        );
    }
    let (program, module) = lower("print(8 % 3)\nprint(7 >= 7)\nprint(6 >= 7)");
    let result = engine.run_module(&module).unwrap();
    assert_eq!(result.stdout, "2\ntrue\nfalse\n");
    assert_eq!(
        result.stdout,
        run_program(&program, &VmConfig::default()).stdout
    );
}

#[test]
fn direct_control_flow_preserves_returns_effects_and_lazy_operands() {
    let source = r"
fn early(x: int): int {
    for i in 1..5 {
        if i == x { return -i }
    }
    return 17
}
fn once(n: int): int {
    let mut visits = 0
    for n > 0 {
        visits += 1
        assert(visits == 1)
        return n * 2
    }
    return 13
}
fn report() { print(42) }
let mut n = 5
n += 4
n *= 2
n -= 1
if !false { print(n) } else { print(0) }
if false { print(1) } else { print(2) }
print(early(3))
print(early(6))
print(once(5))
report()
assert(false || true)
assert(true && true)
assert(true || (1 % 0 == 0))
assert(!(false && (1 % 0 == 0)))
";
    let (program, module) = lower(source);
    let mut engine = TierUpJitEngine::new(10);
    let direct = engine.run_module(&module).unwrap();
    assert_eq!(direct.stdout, "17\n2\n-3\n17\n10\n42\n");
    assert_eq!(
        direct.stdout,
        run_program(&program, &VmConfig::default()).stdout
    );
    assert_eq!(direct.total_calls, 4);
    let (_, invalid) = lower(r"assert(false, `not true`)");
    assert_eq!(engine.run_module(&invalid).unwrap_err(), "F001: not true");
}

#[test]
fn only_hot_functions_compile_and_globals_survive_tier_changes() {
    let (program, module) =
        lower("fn twice(n: int): int { return n * 2 }\nlet n = twice(21)\nprint(n)");
    let mut engine = TierUpJitEngine::new(2);
    for calls in 1..=3 {
        let (run, globals) = engine
            .run_program_with_globals(&program, &module, &VmConfig::default())
            .unwrap();
        assert_eq!(run.stdout, "42\n");
        assert!(matches!(globals.get("n"), Some(prpl_vm::Value::Int(42))));
        assert_eq!(run.total_calls, calls);
        assert_eq!(run.tiered_up_fns.len(), usize::from(calls >= 2));
        assert_eq!(run.native_code_bytes > 0, calls >= 2);
    }
}

#[test]
fn vm_only_calls_count_without_creating_native_artifacts() {
    let (program, _) = lower("fn twice(n: int): int { return n * 2 }\nprint(twice(21))");
    let (_, empty) = lower("");
    let mut engine = TierUpJitEngine::new(1);
    for expected in 1..=2 {
        let result = engine
            .run_program_with_tier_up(&program, &empty, &VmConfig::default())
            .unwrap();
        assert_eq!(result.total_calls, expected);
        assert_eq!(result.stdout, "42\n");
        assert_eq!(result.native_code_bytes, 0);
    }
}

#[test]
fn repl_stores_values_and_recovers_after_invalid_input() {
    let mut session = prpl_backend_cranelift::ReplSession::default();
    assert_eq!(
        session.eval_line(":env").unwrap().unwrap(),
        "(empty REPL environment)"
    );
    for binding in [
        "let enabled = 2 > 1",
        "let absent = (null)",
        r"let note = (`say \`hello\`\n\{ok\}`)",
    ] {
        session.eval_line(binding).unwrap();
    }
    let listing = session.eval_line(":env").unwrap().unwrap();
    assert_eq!(
        listing,
        "let enabled = true\nlet absent = null\nlet note = `say \\`hello\\`\\n\\{ok\\}`"
    );
    let invalid = "let value =";
    let expected = prpl_syntax::parse(invalid, "<repl>").diags[0].to_string();
    assert_eq!(session.eval_line(invalid).unwrap_err(), expected);
    assert_eq!(session.eval_line(":env").unwrap().unwrap(), listing);
    assert_eq!(
        session.eval_line("note").unwrap().unwrap(),
        "say `hello`\n{ok}"
    );
}

#[test]
fn repl_reports_file_errors_and_resets_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.prpl");
    let load = format!(":load {}", path.display());
    let error = std::fs::read_to_string(&path).unwrap_err();
    let mut session = prpl_backend_cranelift::ReplSession::default();
    let mut reply = |line: &str| session.eval_line(line).unwrap().unwrap();
    assert_eq!(
        reply(&load),
        format!("Cannot read {}: {error}", path.display())
    );
    std::fs::write(&path, "let x = 7").unwrap();
    assert_eq!(reply(&load), format!("Loaded {}", path.display()));
    std::fs::write(&path, "x + 1").unwrap();
    assert_eq!(reply(&load), format!("Loaded {}\n8", path.display()));
    assert_eq!(reply(":stats"), "history=1 tiered_fns=[] native_bytes=0");
    assert_eq!(reply(":clif foo"), "function 'foo' not tiered up yet");
    assert_eq!(
        reply(":help"),
        "PRPL REPL commands: :help, :env, :type <expr>, :ast <expr>, :load <file>, :stats, :clif <fn>, :reset, :quit"
    );
    assert_eq!(reply(":reset"), "REPL state cleared.");
    assert_eq!(reply(":env"), "(empty REPL environment)");
}

#[test]
fn ternaries_evaluate_only_the_selected_branch() {
    let mut engine = TierUpJitEngine::new(2);
    let (_, module) = lower("print(2 > 1 ? 42 : 7 / 0)\nprint(1 > 2 ? 8 / 0 : 17)");
    assert_eq!(engine.run_module(&module).unwrap().stdout, "42\n17\n");
}
