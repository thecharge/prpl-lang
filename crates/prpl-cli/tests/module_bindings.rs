//! Module bindings must have the same meaning in the checker and both runtimes.
mod support;
use prpl_test_support::TempWorkspace;

#[test]
fn function_reads_a_preceding_record() {
    let workspace = TempWorkspace::new("module-record");
    let source = r#"type Person = { name: text }
let p: Person = { name: "Ada" }
fn show(): text { return p.name }
print(show())
"#;
    support::check_execution(&workspace, source, 0, "Ada\n", "");
}

#[test]
fn parameter_shadows_module_record_without_changing_it() {
    let workspace = TempWorkspace::new("shadowed-module-record");
    let source = r#"type Person = { name: text }
let p: Person = { name: "Ada" }
fn show(p: Person): text { return p.name }
fn original(): text { return p.name }
print(show({ name: "Grace" }))
print(original())
"#;
    support::check_execution(&workspace, source, 0, "Grace\nAda\n", "");
}
