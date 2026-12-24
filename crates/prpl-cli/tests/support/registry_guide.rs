//! Generate the validation reference only after replaying both catalog fixtures.
use super::{AstVisitor, Expr, execute, parse, walk_expr, walk_program};
use prpl_diag::code::{E002, E005, E006};
use prpl_stdlib::std_module_members;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

const PARTS: &str = include_str!("../../../../tests/language/iso_parts.prpl");
const LOOKUPS: &str = include_str!("../../../../tests/language/modules/iso.prpl");

#[derive(Default)]
struct Members(BTreeSet<String>);

impl AstVisitor for Members {
    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Call { callee, .. } = expr
            && let Expr::Field { value, field, .. } = callee.as_ref()
            && matches!(value.as_ref(), Expr::Ident { name, .. } if name == "iso")
        {
            self.0.insert(field.clone());
        }
        walk_expr(self, expr);
    }
}

fn inventory() -> Members {
    let mut members = Members::default();
    for source in [PARTS, LOOKUPS] {
        let parsed = parse(source, "iso.prpl");
        assert!(parsed.diags.is_empty());
        assert!(prpl_syntax::is_canonical(source));
        walk_program(&mut members, &parsed.program);
    }
    members
}

fn verify(target: &str, members: &Members) -> Result<(), String> {
    for spec in std_module_members("iso") {
        if !members.0.contains(spec.name) {
            return Err(format!("missing iso.{} on {target}", spec.name));
        }
    }
    assert_eq!(members.0.len(), std_module_members("iso").len());
    Ok(())
}

fn diagnostics(codes: &[&str]) -> Result<String, String> {
    let mut rows = String::new();
    for code in codes {
        let entry =
            prpl_diag::lookup_code(code).ok_or_else(|| format!("unknown diagnostic {code}"))?;
        writeln!(rows, "| `{}` | {} |", entry.code, entry.summary).unwrap();
    }
    Ok(rows)
}

pub(super) fn reference(cli: &Path) -> String {
    let calls = inventory();
    for (target, flags) in [
        ("VM", &["run", "--vm"][..]),
        ("C11", &["run"][..]),
        ("optimized C11", &["run", "--tree-shake", "--optimize"][..]),
    ] {
        verify(target, &calls).unwrap();
        execute(cli, "iso_parts.prpl", PARTS, flags, false)
            .unwrap_or_else(|error| panic!("std/iso {target}: {error}"));
    }
    let mut rows = String::new();
    for member in std_module_members("iso") {
        writeln!(rows, "| `{}` | {} |", member.signature, member.doc).unwrap();
    }
    prpl_config::lessons::validation_reference(&rows, &diagnostics(&[E002, E005, E006]).unwrap())
}

#[test]
fn incomplete_target_and_stale_diagnostic_are_rejected() {
    let mut calls = inventory();
    assert!(calls.0.remove("currency_info"));
    assert_eq!(
        verify("C11", &calls).unwrap_err(),
        "missing iso.currency_info on C11"
    );
    calls.0.insert("currency_info".to_owned());
    verify("C11", &calls).unwrap();
    assert!(diagnostics(&["E999"]).is_err());
    assert!(diagnostics(&["E002", "E005", "E006"]).is_ok());
}
