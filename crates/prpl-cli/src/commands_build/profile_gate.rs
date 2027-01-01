//! CLI `--profile` enforcement for `safety-c11`, `pqc-hybrid`, and `pqc-cnsa2`.

use prpl_diag::{Diagnostic, Severity};
use prpl_syntax::ast::{Expr, Item, Program, Stmt, StrPart};
use prpl_syntax::visitor::{self, AstVisitor};

/// Return `true` when `profile` is a recognized compiler/security profile.
pub(crate) fn is_valid_cli_profile(profile: &str) -> bool {
    matches!(
        profile,
        "standard"
            | "generated"
            | "embedded"
            | "native"
            | "safety-c11"
            | "pqc-hybrid"
            | "pqc-cnsa2"
            | "fips"
    )
}

/// Evaluate CLI `--profile` (`safety-c11`, `pqc-hybrid`, `pqc-cnsa2`) over `program`.
pub(crate) fn check_cli_profile(program: &Program, file: &str, profile: &str) -> Vec<Diagnostic> {
    match profile {
        "safety-c11" => check_safety_c11(program, file),
        "pqc-hybrid" | "pqc-cnsa2" => check_pqc_profile(program, file, profile),
        _ => Vec::new(),
    }
}

fn check_safety_c11(program: &Program, file: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for item in &program.items {
        let (outer, inner) = match item {
            Item::Export {
                decorators, item, ..
            } => (decorators.as_slice(), item.as_ref()),
            other => (&[][..], other),
        };
        match inner {
            Item::ExternDecl(ex) => {
                diags.push(Diagnostic {
                    code: prpl_diag::code::E036.to_owned(),
                    severity: Severity::Error,
                    file: file.to_owned(),
                    line: ex.line,
                    span: None,
                    message: format!(
                        "`--profile safety-c11` forbids unchecked `extern` FFI declaration `{}`.",
                        ex.name
                    ),
                    why: "safety-c11 requires deterministic zero-FFI execution.".to_owned(),
                    fix: "Remove the `extern` declaration or target a non-safety profile."
                        .to_owned(),
                    patch: Vec::new(),
                });
            }
            Item::FnDecl(fd) => {
                for dec in outer.iter().chain(&fd.decorators) {
                    if prpl_constants::ESCAPE_HATCH_DECORATORS.contains(&dec.name.as_str()) {
                        diags.push(Diagnostic {
                            code: prpl_diag::code::E036.to_owned(),
                            severity: Severity::Error,
                            file: file.to_owned(),
                            line: dec.line,
                            span: None,
                            message: format!(
                                "`--profile safety-c11` forbids escape-hatch decorator `@{}` on `{}`.",
                                dec.name, fd.name
                            ),
                            why: "safety-c11 forbids escape hatches that bypass static checks."
                                .to_owned(),
                            fix: "Remove the escape-hatch decorator for safety-c11 builds."
                                .to_owned(),
                            patch: Vec::new(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    diags
}

fn dotted_callee_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident { name, .. } => Some(name.clone()),
        Expr::Field { value, field, .. } => {
            let base = dotted_callee_name(value)?;
            Some(format!("{base}.{field}"))
        }
        _ => None,
    }
}

fn is_deprecated_alg_literal(lit: &str, profile: &str) -> bool {
    let lower = lit.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "p-256" | "secp256r1" | "ffdhe2048" | "rsa" | "ed25519" | "x25519"
    ) || (profile == "pqc-cnsa2" && matches!(lower.as_str(), "sha256" | "sha-256"))
}

struct PqcVisitor<'a> {
    file: &'a str,
    profile: &'a str,
    diags: Vec<Diagnostic>,
}

impl PqcVisitor<'_> {
    fn record_deprecated(&mut self, line: usize, label: &str) {
        let severity = if self.profile == "pqc-cnsa2" {
            Severity::Error
        } else {
            Severity::Warning
        };
        self.diags.push(Diagnostic {
            code: prpl_diag::code::E036.to_owned(),
            severity,
            file: self.file.to_owned(),
            line,
            span: None,
            message: format!(
                "`--profile {}` flags classical algorithm `{label}`; migrate to ML-KEM-1024 / ML-DSA-87 / SLH-DSA-256f / SHA-384+.",
                self.profile
            ),
            why: format!("profile `{}` enforces post-quantum readiness.", self.profile),
            fix: "Use CNSA 2.0 primitives from `std/pqc` and SHA-384/SHA-512.".to_owned(),
            patch: Vec::new(),
        });
    }

    fn check_str_expr(&mut self, expr: &Expr, line: usize) {
        if let Expr::Str { parts, .. } = expr {
            for p in parts {
                if let StrPart::Literal(lit) = p
                    && is_deprecated_alg_literal(lit, self.profile)
                {
                    self.record_deprecated(line, lit);
                }
            }
        }
    }
}

impl AstVisitor for PqcVisitor<'_> {
    fn visit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { value, line, .. } | Stmt::Assign { value, line, .. } => {
                self.check_str_expr(value, *line);
            }
            Stmt::If { .. }
            | Stmt::Return { .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. }
            | Stmt::Expr { .. } => {}
        }
        visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Call {
            callee, args, line, ..
        } = expr
            && let Some(name) = dotted_callee_name(callee)
        {
            let lower = name.to_ascii_lowercase();
            if lower.contains("ed25519") && !lower.contains("mldsa") {
                self.record_deprecated(*line, "Ed25519");
            } else if lower.contains("x25519") && !lower.contains("mlkem") {
                self.record_deprecated(*line, "X25519");
            } else if self.profile == "pqc-cnsa2"
                && lower.contains("sha256")
                && !lower.contains("lms")
            {
                self.record_deprecated(*line, "SHA-256");
            }
            for (_, arg) in args {
                self.check_str_expr(arg, *line);
            }
        }
        visitor::walk_expr(self, expr);
    }
}

fn check_pqc_profile(program: &Program, file: &str, profile: &str) -> Vec<Diagnostic> {
    let mut state = PqcVisitor {
        file,
        profile,
        diags: Vec::new(),
    };
    visitor::walk_program(&mut state, program);
    state.diags
}

#[cfg(test)]
#[path = "profile_gate_tests.rs"]
mod tests;
