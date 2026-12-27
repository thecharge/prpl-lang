//! Check refinement endpoints through the native and VM public commands.

mod support;
use prpl_test_support::TempWorkspace;
use std::process::Command;
use support::check_execution;

// Independent boundary values can compile concurrently. Each retains its
// own source and output files throughout the native and VM comparison.
fn check_cases<T: Copy + Sync>(label: &str, cases: &[T], check: impl Fn(TempWorkspace, T) + Sync) {
    prpl_test_support::case_pool::collect(cases.len(), |index| {
        check(TempWorkspace::new(label), cases[index]);
    });
}

fn check_binding(workspace: &TempWorkspace, source: &str, expected: Result<i64, &str>, line: u32) {
    match expected {
        Ok(value) => check_execution(workspace, source, 0, &format!("{value}\n"), ""),
        Err(message) => check_execution(
            workspace,
            source,
            2,
            "",
            &format!("F005: {message} (line {line})\n"),
        ),
    }
}

#[test]
fn computed_integers_keep_all_bits_at_range_endpoints() {
    let edge = 1_i64 << 53;
    check_cases(
        "integer-ranges",
        &[edge, edge + 1, -edge, -edge - 1],
        |workspace, bound| {
            for delta in [-1, 0, 1] {
                let source = format!(
                    "fn offset(n: int): int {{ return n + ({delta}) }}\n\
                 let x: int({bound}, {bound}) = offset({bound})\nprint(x)\n"
                );
                let message = format!("must be from {bound} to {bound}");
                check_binding(
                    &workspace,
                    &source,
                    (delta == 0).then_some(bound).ok_or(&*message),
                    2,
                );
            }
        },
    );
}

#[test]
fn direct_port_binding_checks_computed_values() {
    check_cases(
        "direct-port-binding",
        &[0, 1, 65535, 65536],
        |workspace, port| {
            let source = format!(
                "fn input(): int {{ return {port} }}\n\
             let port: int(1, 65535) = input()\nprint(port)\n"
            );
            check_binding(
                &workspace,
                &source,
                (1..=65535)
                    .contains(&port)
                    .then_some(port)
                    .ok_or("must be from 1 to 65535"),
                2,
            );
        },
    );
}

#[test]
fn port_alias_chain_checks_computed_values_in_both_engines() {
    check_cases("aliased-port", &[0, 1, 65535, 65536], |workspace, port| {
        let source = format!(
            "type Port = int(1, 65535, `choose a port`)\ntype TcpPort = Port\n\
             fn input(): int {{ return {port} }}\nlet value: TcpPort = input()\nprint(value)\n"
        );
        check_binding(
            &workspace,
            &source,
            (1..=65535)
                .contains(&port)
                .then_some(port)
                .ok_or("choose a port"),
            4,
        );
    });
}

#[test]
fn direct_range_fault_preserves_the_custom_message() {
    let workspace = TempWorkspace::new("range-message");
    let source = "fn input(): int { return 7 }\nlet value: int(1, 3, `choose one to three`) = input()\nprint(value)\n";
    check_binding(&workspace, source, Err("choose one to three"), 2);
}

#[test]
fn negated_computed_integer_keeps_its_alias_guard() {
    let workspace = TempWorkspace::new("negative-port");
    let source = "type Port = int(1, 65535)\nfn input(): int { return -1 }\nlet p: Port = -input()\nprint(p)\n";
    check_binding(&workspace, source, Ok(1), 3);
    check_binding(
        &workspace,
        &source.replace("return -1", "return 1"),
        Err("must be from 1 to 65535"),
        3,
    );
}

#[test]
fn mutable_port_checks_each_store_in_both_engines() {
    check_cases(
        "mutable-port",
        &[
            ("=", 0, None),
            ("=", 1, Some(1)),
            ("=", 65535, Some(65535)),
            ("=", 65536, None),
            ("+=", 65534, Some(65535)),
            ("+=", 65535, None),
            ("-=", 1, None),
            ("*=", 65536, None),
        ],
        |workspace, (update, value, expected)| {
            let source = format!(
                "type Port = int(1, 65535, `choose a port`)\nfn input(): int {{ return {value} }}\nlet mut p: Port = 1\np {update} input()\nprint(p)\n"
            );
            check_binding(&workspace, &source, expected.ok_or("choose a port"), 4);
        },
    );
}

#[test]
fn reassignment_rejects_bad_literals_types_and_integer_slash_division() {
    let workspace = TempWorkspace::new("static-port-errors");
    for (update, expected) in [
        ("= 0", "E005"),
        ("= 65536", "E005"),
        ("= true", "E005"),
        ("/= 2", "E009"),
    ] {
        workspace.write_prpl(
            "main.prpl",
            &format!("type Port = int(1, 65535)\nlet mut p: Port = 1\np {update}\n"),
        );
        let output = Command::new(candidate_cli())
            .args(["check", "main.prpl"])
            .current_dir(workspace.path())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(3), "{update}: {stderr}");
        assert!(
            stderr.contains(expected) && stderr.contains("(line 3)"),
            "{update}: {stderr}"
        );
    }
}

#[test]
fn inner_bindings_shadow_and_restore_the_outer_port() {
    let workspace = TempWorkspace::new("shadowed-port");
    let source = "type Port = int(1, 65535, `choose a port`)\nfn input(): int { return 0 }\nlet mut p: Port = 1\nif true {\nlet mut p: int = 2\np = input()\n}\np = input()\nprint(p)\n";
    check_binding(&workspace, source, Err("choose a port"), 8);
}

fn candidate_cli() -> std::ffi::OsString {
    std::env::var_os(prpl_constants::env::BIN).unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into())
}

#[test]
fn return_checks_the_selected_branch_at_its_source() {
    check_cases("return-port", &[0, 1, 65535, 65536], |workspace, port| {
        let source = format!(
            "type Port = int(1, 65535, `choose a port`)\ntype TcpPort = Port\nfn input(): int {{ return {port} }}\nfn port(): TcpPort {{\nif true {{ return input() }}\nreturn 1\n}}\nprint(port())\n"
        );
        check_binding(
            &workspace,
            &source,
            (1..=65535)
                .contains(&port)
                .then_some(port)
                .ok_or("choose a port"),
            5,
        );
    });
}

#[test]
fn parameter_checks_the_value_before_the_body_prints() {
    check_cases(
        "parameter-port",
        &[0, 1, 65535, 65536],
        |workspace, port| {
            let source = format!(
                "type Port = int(1, 65535, `choose a port`)\ntype TcpPort = Port\nfn input(): int {{ return {port} }}\nfn report(p: TcpPort) {{ print(p) }}\nreport(input())\n"
            );
            check_binding(
                &workspace,
                &source,
                (1..=65535)
                    .contains(&port)
                    .then_some(port)
                    .ok_or("choose a port"),
                4,
            );
        },
    );
}

#[test]
fn passing_a_named_function_keeps_its_port_contract() {
    let workspace = TempWorkspace::new("function-value-port");
    let source = "type Port = int(1, 65535, `choose a port`)\nfn input(): int { return 0 }\nfn report(p: Port) { print(p) }\nlet send = report\nsend(input())\n";
    check_binding(&workspace, source, Err("choose a port"), 3);
}

#[test]
fn json_cast_checks_the_nested_port_and_preserves_its_error_path() {
    let workspace = TempWorkspace::new("json-port");
    let source = r"use `std/data`
type Port = int(1, 65535, `choose a port`)
type Listener = { port: Port }
type Server = { listener: Listener }
fn inspect(): text {
    let source = read(`server.json`) or exit `read failed`
    let doc = data.parse(source, `json`) or exit `parse failed`
    let server = doc as Server
    if server is ValidationError { return `{server.path}: {server.message}` }
    return `{server.listener.port}`
}
print(inspect())
";
    for (port, output) in [
        (0, "listener.port: choose a port\n"),
        (1, "1\n"),
        (65535, "65535\n"),
        (65536, "listener.port: choose a port\n"),
    ] {
        workspace.write_file(
            "server.json",
            &format!(r#"{{"listener":{{"port":{port}}}}}"#),
        );
        check_execution(&workspace, source, 0, output, "");
    }
}

#[test]
fn optimization_keeps_scalar_return_values_and_overflow_faults() {
    check_optimized_increment(
        "fn increment(x: int): int { return x + 1 }",
        "increment",
        false,
    );
}

#[test]
fn list_functions_preserve_checked_arithmetic_and_signed_indices() {
    check_optimized_increment(
        "fn last(xs: int[]): int { return xs[-1] + 1 }",
        "last",
        true,
    );
}

fn check_optimized_increment(function: &str, name: &str, list: bool) {
    let workspace = TempWorkspace::new(name);
    for (input, code) in [(7_i64, 0), (i64::MAX, 2)] {
        let arg = if list {
            format!("[1, {input}]")
        } else {
            input.to_string()
        };
        workspace.write_prpl("main.prpl", &format!("{function}\nprint({name}({arg}))\n"));
        for options in [&[][..], &["--optimize"], &["--vm"]] {
            let result = Command::new(candidate_cli())
                .arg("run")
                .args(options)
                .arg("main.prpl")
                .current_dir(workspace.path())
                .output()
                .unwrap();
            assert_eq!(result.status.code(), Some(code), "{options:?}: {result:?}");
            if code == 0 {
                assert_eq!(result.stdout, b"8\n");
                assert!(result.stderr.is_empty());
            } else {
                assert!(result.stdout.is_empty());
                assert!(
                    String::from_utf8_lossy(&result.stderr).contains("F002"),
                    "{result:?}"
                );
            }
        }
    }
}

#[test]
fn extreme_slice_steps_preserve_list_and_scalar_text_bounds() {
    let workspace = TempWorkspace::new("slice-bounds");
    let source = r"let xs = [10, 20, 30]
let s = `aβc`
print(xs[1..=9223372036854775807:9223372036854775807])
print(s[1..=9223372036854775807:9223372036854775807])
print(xs[2..=0:-9223372036854775807])
print(s[2..=0:-9223372036854775807])
";
    check_execution(&workspace, source, 0, "[20]\nβ\n[30]\nc\n", "");
}

#[test]
fn empty_float_slices_broadcast_across_a_singleton() {
    let workspace = TempWorkspace::new("empty-broadcast");
    let source = "let one = [1.0]\nlet empty = one[0..0]\nprint(one * empty)\nprint(empty * one)\n";
    check_execution(&workspace, source, 0, "[]\n[]\n", "");
}

#[test]
fn record_lookup_preserves_a_present_null() {
    let workspace = TempWorkspace::new("record-null");
    let source = r"let row = { item: null }
print(row.get(`item`, 42))
print(row.get(`missing`, 42))
";
    check_execution(&workspace, source, 0, "null\n42\n", "");
}

fn port_outcome(port: i64, message: &str) -> Result<i64, &str> {
    (1..=65535).contains(&port).then_some(port).ok_or(message)
}

#[test]
fn nested_port_binding_reports_the_field_path_in_both_engines() {
    check_cases("nested-port", &[1, 0, 65535, 65536], |workspace, port| {
        let source = format!(
            "type Port = int(1, 65535, `choose a port`)\ntype Listener = {{ port: Port }}\ntype Server = {{ listener: Listener }}\nfn input(): int {{ return {port} }}\nlet server: Server = {{ listener: {{ port: input() }} }}\nprint(server.listener.port)\n"
        );
        check_binding(
            &workspace,
            &source,
            port_outcome(port, "listener.port: choose a port"),
            5,
        );
    });
}

#[test]
fn imported_port_keeps_its_package_bounds_in_both_engines() {
    use prpl_test_support::ManifestBuilder;
    let workspace = TempWorkspace::new("imported-port");
    workspace.write_manifest(
        &ManifestBuilder::new("consumer", "0.1.0").dep_path("schema", "deps/schema"),
    );
    workspace.write_file(
        "deps/schema/pkg.toml",
        &ManifestBuilder::new("schema", "0.1.0")
            .level(2)
            .build_toml(),
    );
    workspace.write_prpl(
        "deps/schema/lib.prpl",
        "type Number = int(1, 65535, `choose a port`)\nexport type Port = Number\n",
    );
    for port in [1, 0, 65535, 65536] {
        let source = format!(
            "use `schema`\ntype Port = int(8, 8)\nfn input(): int {{ return {port} }}\nlet value: schema.Port = input()\nprint(value)\n"
        );
        check_binding(&workspace, &source, port_outcome(port, "choose a port"), 4);
    }
}

#[test]
fn nested_port_keeps_static_literal_and_type_errors() {
    let workspace = TempWorkspace::new("nested-static-port");
    for invalid in ["0", "65536", "true"] {
        let source = format!(
            "type Port = int(1, 65535)\ntype Listener = {{ port: Port }}\ntype Server = {{ listener: Listener }}\nlet value: Server = {{ listener: {{ port: {invalid} }} }}\n"
        );
        workspace.write_prpl("main.prpl", &source);
        for args in [&["check"][..], &["run"], &["run", "--vm"]] {
            let result = Command::new(candidate_cli())
                .args(args)
                .arg("main.prpl")
                .current_dir(workspace.path())
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert_eq!(result.status.code(), Some(3), "{source}: {result:?}");
            assert!(
                stderr.contains("E005") && stderr.contains("(line 4)"),
                "{stderr}"
            );
        }
    }
}

#[test]
fn record_spreads_check_the_surviving_port_in_both_engines() {
    check_cases(
        "spread-port",
        &[
            ("port: read(), ...other", 0, Err("port: choose a port")),
            (
                "...other, ...{ port: read() }",
                65536,
                Err("port: choose a port"),
            ),
            ("...other, ...{ port: read() }", 1, Ok(1)),
            ("port: read(), ...other", 65535, Ok(65535)),
            ("port: read(), ...{ port: 7 }, ...other", 0, Ok(7)),
        ],
        |workspace, (fields, value, expected)| {
            let source = format!(
                "type Port = int(1, 65535, `choose a port`)\ntype Listener = {{ port: Port, zone: text }}\nfn read(): int {{ return {value} }}\nlet other = {{ zone: `local` }}\nlet listener: Listener = {{ {fields} }}\nprint(listener.port)\n"
            );
            check_binding(&workspace, &source, expected, 5);
        },
    );
    let workspace = TempWorkspace::new("spread-port");
    let source = "type Port = int(1, 65535, `choose a port`)\ntype Server = { listener: { port: Port } }\nlet config = { listener: { port: false } }\nlet server: Server = { ...config }\nprint(server.listener.port)\n";
    check_binding(&workspace, source, Err("listener.port: choose a port"), 4);
    let source = "type Config = { port?: int(1, 65535), zone: text }\nlet conf = { zone: `a` }\nlet absent: Config = { ...conf }\nlet empty: Config = { ...conf, port: null }\nprint(absent.zone, empty.zone)\n";
    check_execution(&workspace, source, 0, "a a\n", "");
}

#[test]
fn recursive_record_spreads_check_each_present_port() {
    check_cases(
        "recursive-spread-port",
        &[
            (0, Err("next.next.port: choose a port")),
            (65535, Ok(65535)),
        ],
        |workspace, (port, expected)| {
            let source = format!(
                "type Node = {{ port: int(1, 65535, `choose a port`), next?: Node }}\nlet base = {{ port: 1, next: {{ port: 2, next: {{ port: {port} }} }} }}\nlet root: Node = {{ ...base }}\nprint(root.next.next.port)\n"
            );
            check_binding(&workspace, &source, expected, 3);
        },
    );
}
