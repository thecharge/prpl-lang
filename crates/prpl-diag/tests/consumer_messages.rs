//! Text consumed by proof reports, compiler targets and language editors.
use prpl_diag::{expressions, native, range, spelling, stdlib, syntax};

#[test]
fn bounded_proofs_report_the_actual_sample_count() {
    assert_eq!(
        expressions::inconclusive_trial("sorted", 7, 32),
        "INCONCLUSIVE sorted. Only 7 of 32 required trials satisfied the assumptions."
    );
}

#[test]
fn unsupported_embedded_calls_identify_the_operation() {
    assert_eq!(
        native::embedded_stage("classify"),
        "embedded target forbids distributed @stage on function 'classify'"
    );
    assert_eq!(
        native::embedded_os_builtin("read"),
        "embedded target forbids OS builtin 'read'"
    );
    assert_eq!(
        native::embedded_hosted_module("http", "get"),
        "embedded target forbids hosted module 'http.get'"
    );
}

#[test]
fn record_and_range_errors_keep_the_field_path() {
    assert_eq!(syntax::unknown_record("Address"), "unknown record Address");
    assert_eq!(
        syntax::generic_record("Box"),
        "expected a concrete record, found generic Box"
    );
    assert_eq!(
        syntax::cyclic_record("Node"),
        "cyclic or deeply nested record composition at Node"
    );
    assert_eq!(syntax::unknown_omit_field("id"), "unknown Omit field id");
    let path = ["server".into(), "port".into()];
    assert_eq!(
        range::field_failure(&path, &range::range_message(Some("1"), None)),
        "server.port: must be from 1 to any"
    );
}

#[test]
fn spelling_edits_show_the_direction_of_the_change() {
    assert_eq!(
        spelling::action_title("accont", "account"),
        "PRPL Spell (W010): Replace 'accont' with 'account'"
    );
}

#[test]
fn ui_token_and_expected_name_diagnostics_format_context() {
    assert_eq!(
        stdlib::ui_expected_object("color"),
        "expected JSON object at 'color'"
    );
    assert_eq!(
        stdlib::ui_cyclic_alias("a.b"),
        "cyclic design token alias 'a.b'"
    );
    assert_eq!(
        stdlib::ui_unresolved_alias("x.y"),
        "unresolved design token alias 'x.y'"
    );
    assert_eq!(
        stdlib::ui_invalid_json(&"unexpected eof"),
        "invalid DTCG JSON: unexpected eof"
    );

    let name_diag = syntax::expected_name("a.prpl", 3, "name", "42");
    assert!(name_diag.fix.contains("if x is Enum.Variant(v)"));

    let fn_diag = syntax::expected_name("a.prpl", 3, "function", "42");
    assert_eq!(fn_diag.fix, "Write a valid function name.");
}
