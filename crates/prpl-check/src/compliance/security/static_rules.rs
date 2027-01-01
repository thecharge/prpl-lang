//! Rules for source text apply even if an expression is never evaluated.
use super::{callee_dotted_name, const_str_concat};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, Pattern, Program, Stmt, StrPart};
use prpl_syntax::origins::Sources;
use prpl_syntax::visitor::{self, AstVisitor};

pub(super) fn check(program: &Program, sources: Sources<'_>, diags: &mut Vec<Diagnostic>) {
    for (item, file) in sources.items(program) {
        Rules { file, diags }.visit_item(item);
    }
}

struct Rules<'a> {
    file: &'a str,
    diags: &'a mut Vec<Diagnostic>,
}

impl Rules<'_> {
    fn call(&mut self, callee: &Expr, args: &[(bool, Expr)], line: usize) {
        if let Some(name) = callee_dotted_name(callee)
            && (is_weak_crypto_call(&name) || has_weak_crypto_arg(&name, args))
        {
            self.diags
                .push(prpl_diag::security::weak_crypto(self.file, line, &name));
        }
    }
}

impl AstVisitor for Rules<'_> {
    fn visit_stmt(&mut self, stmt: &Stmt) {
        if let Stmt::Let {
            pat: Pattern::Ident(name),
            value,
            line,
            ..
        } = stmt
        {
            check_secret_binding(name, value, *line, self.file, self.diags);
        }
        visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Str { parts, line, .. } => {
                for part in parts {
                    if let StrPart::Literal(lit) = part {
                        check_secret_literal(lit, *line, self.file, self.diags);
                    }
                }
            }
            Expr::Binary { line, .. } => {
                if let Some(joined) = const_str_concat(expr) {
                    check_secret_literal(&joined, *line, self.file, self.diags);
                }
            }
            Expr::Call { callee, args, line } => self.call(callee, args, *line),
            Expr::Pipe { right, line, .. } if !matches!(right.as_ref(), Expr::Call { .. }) => {
                self.call(right, &[], *line);
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Unary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
        visitor::walk_expr(self, expr);
    }
}

fn check_secret_literal(lit: &str, line: usize, file: &str, diags: &mut Vec<Diagnostic>) {
    if crate::compliance::source_has_secret(lit) {
        diags.push(prpl_diag::security::embedded_secret(file, line));
    }
}

fn check_secret_binding(
    name: &str,
    value: &Expr,
    line: usize,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let lower = name.to_ascii_lowercase();
    let looks_secret = ["api_key", "secret", "password", "private_key", "auth_token"]
        .iter()
        .any(|k| lower.contains(k));
    if looks_secret
        && let Some(lit) = const_str_concat(value)
        && lit.len() >= 12
    {
        diags.push(prpl_diag::security::embedded_named_secret(file, line, name));
    }
}

fn is_weak_crypto_call(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "md4",
        "md5",
        "sha1",
        "des",
        "3des",
        "rc4",
        "ecb",
        "aes128ecb",
    ]
    .iter()
    .any(|w| lower == *w || lower.ends_with(&format!(".{w}")))
}

fn has_weak_crypto_arg(name: &str, args: &[(bool, Expr)]) -> bool {
    let lower = name.to_ascii_lowercase();
    if !(lower.contains("crypto") || lower.contains("hash") || lower.contains("cipher")) {
        return false;
    }
    args.iter().any(|(_, a)| {
        const_str_concat(a).is_some_and(|s| {
            let sl = s.to_ascii_lowercase();
            matches!(
                sl.as_str(),
                "md4" | "md5" | "sha1" | "sha-1" | "des" | "3des" | "rc4" | "ecb" | "aes128ecb"
            )
        })
    })
}
