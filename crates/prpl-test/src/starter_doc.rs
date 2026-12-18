//! Exercise the source distributed by `prpl init` before rendering the quickstart.

use crate::{TestRunConfig, run_test_source};
use prpl_config::starter;
use prpl_diag::Diagnostic;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};

pub(crate) fn verified_quickstart() -> Result<String, Vec<Diagnostic>> {
    render(starter::GREETING, starter::MAIN, starter::UNIT)
}

fn render(implementation: &str, main: &str, unit: &str) -> Result<String, Vec<Diagnostic>> {
    let program = parse(&format!("{implementation}\n{main}"), "main.prpl");
    if !program.diags.is_empty() {
        return Err(program.diags);
    }
    let run = run_program(&program.program, &VmConfig::default());
    if run.exit_code != 0 {
        return Err(vec![prpl_diag::documentation::starter_execution(
            run.exit_code,
        )]);
    }
    let suite = run_test_source(
        "main_test.prpl",
        &format!("{implementation}\n{unit}"),
        &TestRunConfig::default(),
    );
    if !suite.diagnostics.is_empty() {
        return Err(suite.diagnostics);
    }
    if suite.cases.is_empty() {
        return Err(vec![prpl_diag::documentation::missing_starter_test()]);
    }
    let mut results = Vec::new();
    for case in suite.cases {
        if !case.passed {
            return Err(vec![prpl_diag::documentation::doc_test_failure(
                "main_test.prpl",
                1,
                &case.name,
                case.error.as_deref().unwrap_or(&case.name),
            )]);
        }
        results.push(case.status_line());
    }
    Ok(prpl_config::readme::first_project(
        &run.stdout,
        &results.join("\n"),
        implementation,
        unit,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quickstart_requires_a_passing_test_and_reports_the_actual_program_output() {
        let implementation = "fn value(): int { return 7 }";
        let main = "print(value())";
        assert!(render(implementation, main, "").is_err());
        assert!(
            render(
                implementation,
                main,
                "test \"value\" { assert(false, \"wrong\") }"
            )
            .is_err()
        );
        let page = render(
            implementation,
            main,
            "test \"value\" { assert(value() == 7, \"seven\") }",
        )
        .unwrap();
        assert!(page.contains("```text\n7\n```"));
        assert!(page.contains("PASS value"));
    }
}
