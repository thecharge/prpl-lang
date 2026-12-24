//! Shared execution restrictions for S-TST-11. The checker reports direct
//! access and the runners keep guards on operations reached through helpers.

use crate::compliance::callee_dotted_name;
use prpl_diag::runtime;
use prpl_syntax::ast::{Expr, Program, StrPart};
use prpl_syntax::visitor::rewrite::{AstVisitorMut, walk_expr, walk_program};
use std::collections::BTreeMap;

/// Internal guard inserted only in checked unit test bodies and their helpers.
pub const IO_GUARD: &str = "$unit_io";

/// The side effect denied by a test tier.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Restricted {
    /// Files and directory metadata.
    File,
    /// Interactive input.
    Stdin,
    /// Allocating a host directory.
    Temp,
    /// An actual database connection or command.
    Database,
    /// An additional process.
    Process,
    /// A nested PRPL program.
    Run,
    /// A network listener.
    Serve,
}

impl Restricted {
    /// Describe the operation at its use site, including the responsible test.
    #[must_use]
    pub fn message(self, name: &str) -> String {
        match self {
            Self::File => runtime::unit_filesystem(name),
            Self::Stdin => runtime::unit_stdin(name),
            Self::Temp => runtime::unit_temp(name),
            Self::Run => runtime::e2e_required(name),
            Self::Serve => runtime::unit_http_serve(name),
            Self::Database => prpl_diag::testing::unit_database(name),
            Self::Process => prpl_diag::testing::unit_process(name),
        }
    }

    /// Check a core function after resolving user definitions.
    #[must_use]
    pub fn builtin(name: &str) -> Option<Self> {
        if name == "read_line" {
            return Some(Self::Stdin);
        }
        if name == "close"
            || prpl_stdlib::lookup_builtin(name)
                .and_then(|b| b.capability)
                .is_some_and(|c| c.starts_with("fs:"))
        {
            return Some(Self::File);
        }
        None
    }

    /// Pure helpers remain available. The HTTP client separately checks
    /// its mock table before deciding whether a request would use the network.
    #[must_use]
    pub fn member(module: &str, name: &str) -> Option<Self> {
        match (module, name) {
            ("fs", "safe_path") => None,
            ("fs", _) => Some(Self::File),
            ("testing", "tempdir") => Some(Self::Temp),
            ("testing", "run") => Some(Self::Run),
            ("os", "run" | "exec") => Some(Self::Process),
            ("db", _) => Some(Self::Database),
            ("http", "serve" | "serve_fixed") => Some(Self::Serve),
            _ => None,
        }
    }
}

pub(crate) fn denied(
    expr: &Expr,
    functions: &BTreeMap<String, crate::FnSig>,
) -> Option<(Restricted, usize)> {
    let (callee, line) = match expr {
        Expr::Call { callee, line, .. } => (callee, *line),
        Expr::Pipe { right, line, .. } => (right, *line),
        _ => return None,
    };
    let name = callee_dotted_name(callee)?;
    let op = if let Some((module, method)) = name.split_once('.') {
        Restricted::member(module, method)?
    } else {
        if functions.contains_key(&name) {
            return None;
        }
        Restricted::builtin(&name)?
    };
    Some((op, line))
}

/// Guard an evaluated operation in a compiled unit test. Replacing the complete
/// call also protects specialized stream loops and bare pipeline stages.
pub fn guard_unit(program: &mut Program, checked: &crate::CheckResult, name: &str) {
    struct Guard<'a> {
        checked: &'a crate::CheckResult,
        name: &'a str,
    }
    impl AstVisitorMut for Guard<'_> {
        fn visit_expr(&mut self, expr: &mut Expr) {
            if let Some((op, line)) = denied(expr, &self.checked.functions) {
                let message = Expr::Str {
                    parts: vec![StrPart::Literal(op.message(self.name))],
                    multiline: false,
                    line,
                };
                *expr = Expr::Call {
                    callee: Box::new(Expr::Ident {
                        mut_arg: false,
                        name: IO_GUARD.to_owned(),
                        span: None,
                        line,
                    }),
                    args: vec![(false, message)],
                    line,
                };
            } else {
                walk_expr(self, expr);
            }
        }
    }
    walk_program(&mut Guard { checked, name }, program);
}
