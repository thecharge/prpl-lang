//! Check marker diagnostics at their source location and after correcting the source.
use prpl_check::{check_compliance_and_security, lint::check_markers_and_lint};
use prpl_pkg::ComplianceConfig;
use prpl_syntax::{ast::Program, parse};

fn program(source: &str) -> Program {
    let parsed = parse(source, "markers.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    parsed.program
}

#[test]
fn only_a_declared_retry_decorator_shadows_the_builtin() {
    let check = |source: &str| {
        check_compliance_and_security(
            &program(source),
            &ComplianceConfig::default(),
            "markers.prpl",
        )
        .1
    };
    let builtin = "@retry(3)\nfn plus(x: int): int { return x + 1 }\n";
    for prefix in ["", "fn retry(x: int): int { return x }\n"] {
        let errors = check(&format!("{prefix}{builtin}"));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].code, "E021");
    }
    assert!(check(&format!("@idempotent\n{builtin}")).is_empty());
    for visibility in ["", "export "] {
        let custom = format!(
            "@decorator\n{visibility}fn retry(f: fn(int): int): fn(int): int {{ return f }}\n@retry\nfn plus(x: int): int {{ return x + 1 }}\n"
        );
        let errors = check(&custom);
        assert!(errors.is_empty(), "{errors:?}");
    }
}

#[test]
fn exported_bindings_keep_argument_order_warnings() {
    let check = |arguments: &str| {
        let source = format!(
            "fn rect(width: int, height: int): int {{ return width * height }}\nlet width = 10\nlet height = 20\nexport let area = rect({arguments})\n"
        );
        check_markers_and_lint(&program(&source), "markers.prpl")
    };
    let warnings = check("height, width");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].code, "W003");
    assert_eq!(warnings[0].line, 4);
    assert!(check("width, height").is_empty());
}

#[test]
fn constant_evaluation_reports_the_first_effect_even_inside_an_argument() {
    let source = concat!(
        "@const_eval\n",
        "fn value(): int {\n",
        "    let number = plus(noisy())\n",
        "    print(number)\n",
        "    return number\n",
        "}\n",
        "fn plus(x: int): int { return x + 1 }\n",
        "fn noisy(): int { print(1)\n return 1 }\n",
    );
    let check = |src: &str| check_markers_and_lint(&program(src), "markers.prpl");
    let errors = check(source);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].code, "E014");
    assert_eq!(errors[0].line, 3);
    assert!(errors[0].message.contains("@const_eval"));
    assert!(errors[0].message.contains("'noisy'"));
    let fixed = source.replace("print(1)", "");
    let remaining = check(&fixed);
    assert_eq!(remaining.len(), 1, "{remaining:?}");
    assert_eq!(remaining[0].line, 4);
    assert!(remaining[0].message.contains("'print'"));
    assert!(check(&fixed.replace("print(number)", "")).is_empty());
}
