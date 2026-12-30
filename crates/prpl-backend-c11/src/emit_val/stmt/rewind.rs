//! Keep loop-carried decimal and text results live across iteration and final rewinds.
use super::super::helpers::CarryKind;
use super::{PirExpr, PirStmt, ValEmitter};
use crate::escape_c_str;
use prpl_pir::PirModule;
use prpl_pir::visit::{self, Visitor};
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(in super::super) fn record_guard(schema: &prpl_check::RecordSchema, tmp: &str) -> String {
    let mut tests = vec![format!("{tmp}.tag == PV_REC")];
    for field in &schema.fields {
        use prpl_syntax::ast::GuardScalar;
        let tag = match field.guard_scalar {
            Some(GuardScalar::Text) => "PV_TEXT",
            Some(GuardScalar::Bool) => "PV_BOOL",
            Some(GuardScalar::Int) => "PV_INT",
            Some(GuardScalar::Float) => "PV_FLOAT",
            None => return "pv_bool(false)".into(),
        };
        let value = format!(
            "pv_rec_get_field({tmp}, \"{}\").tag",
            escape_c_str(&field.name)
        );
        tests.push(if field.optional {
            format!("({value} == PV_NULL || {value} == {tag})")
        } else {
            format!("{value} == {tag}")
        });
    }
    format!("pv_bool({})", tests.join(" && "))
}

pub(in super::super) fn collect_lambda_refs(body: &[PirStmt]) -> BTreeSet<String> {
    struct RefFinder(BTreeSet<String>);
    impl Visitor for RefFinder {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Var(n, _)
                | PirExpr::Field { base: n, .. }
                | PirExpr::ListLen(n)
                | PirExpr::Call { callee: n, .. } => {
                    self.0.insert(n.clone());
                }
                _ => {}
            }
            visit::walk_expr(self, expr)
        }
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            match stmt {
                PirStmt::Assign { name, .. } => {
                    self.0.insert(name.clone());
                }
                PirStmt::ForRecordList { list_var, .. } => {
                    self.0.insert(list_var.clone());
                }
                _ => {}
            }
            visit::walk_stmt(self, stmt)
        }
    }
    let mut finder = RefFinder(BTreeSet::new());
    let _ = finder.block(body);
    finder.0
}

fn yield_body_has_scratch(module: &PirModule, body: &[PirStmt]) -> bool {
    struct ScratchFinder<'a>(&'a PirModule);
    impl Visitor for ScratchFinder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Call { callee, .. }
                    if self.0.functions.iter().any(|f| f.name == *callee) =>
                {
                    Err(())
                }
                PirExpr::ForExpr(..) => Err(()),
                _ => visit::walk_expr(self, expr),
            }
        }
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            match stmt {
                PirStmt::ForRange { .. }
                | PirStmt::ForEach { .. }
                | PirStmt::ForRecordList { .. }
                | PirStmt::While { .. }
                | PirStmt::Forever { .. } => Err(()),
                _ => visit::walk_stmt(self, stmt),
            }
        }
    }
    ScratchFinder(module).block(body).is_err()
}

pub(super) fn iterator_qualifier(body: &[PirStmt]) -> &'static str {
    struct Guard;
    impl Visitor for Guard {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            match stmt {
                PirStmt::Defer(_) | PirStmt::CapFor { .. } => Err(()),
                _ => visit::walk_stmt(self, stmt),
            }
        }
    }
    if Guard.block(body).is_err() {
        "volatile "
    } else {
        ""
    }
}

pub(super) struct Rewind {
    mark: String,
    scope: Option<(String, String)>,
    carry: Vec<(CarryKind, String, String, usize)>,
}

impl ValEmitter<'_> {
    pub(super) fn enter_range_bounds(
        &mut self,
        allow: bool,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        body: &[PirStmt],
    ) -> std::collections::BTreeMap<String, String> {
        let saved = self.proven_bounds.clone();
        if allow
            && let Some(arr) = prpl_opt::certify_range_bounds_target(
                self.module,
                "<loop>",
                var,
                start,
                end,
                inclusive,
                body,
            )
        {
            self.proven_bounds.insert(var.to_owned(), arr);
        } else {
            self.proven_bounds.remove(var);
        }
        saved
    }

    pub(super) fn loop_mark(
        &mut self,
        out: &mut String,
        pad: &str,
        cond: Option<&PirExpr>,
        body: &[PirStmt],
    ) -> Option<Rewind> {
        // Task 9.2: Strictly gate loop arena/scope rewind on a Proved PCO certificate.
        let pco_cert = prpl_opt::certify_loop_rewind(self.module, "<loop>", body);
        if !pco_cert.selected || pco_cert.evidence != prpl_opt::OptEvidence::Proved {
            return None;
        }
        let plan = if self.yield_target.is_some() {
            if !yield_body_has_scratch(self.module, body) {
                return None;
            }
            super::super::helpers::check_rewind_inner(self.module, cond, body, false, true)?
        } else {
            super::super::helpers::check_rewind(self.module, cond, body, false)?
        };
        let names = plan.carried;
        // A generator can suspend mid-iteration. An inaccessible or shadowed
        // destination also requires the ordinary owner lifetime.
        if (plan.scoped || !names.is_empty())
            && (self.frame_prefix.is_some() || names.keys().any(|name| !self.is_any_local(name)))
        {
            return None;
        }
        let mark = self.fresh("lmark");
        let scope = if plan.scoped {
            let s = self.fresh("lscope");
            let open = self.fresh("lscope_open");
            let _ = writeln!(out, "#ifndef PRPL_EMBEDDED_NO_STD");
            let _ = writeln!(out, "{pad}prpl_scope {s};\n{pad}bool {open} = false;");
            let _ = writeln!(out, "#endif");
            Some((s, open))
        } else {
            let _ = writeln!(
                out,
                "{pad}prpl_arena_mark_t {mark} = prpl_arena_save(); (void){mark};"
            );
            None
        };
        let mut carry = Vec::new();
        for (name, (kind, line)) in names {
            let var = self.var_ref(&name);
            let slot = match kind {
                CarryKind::Decimal => {
                    let s = self.fresh("decimal");
                    let _ = writeln!(
                        out,
                        "{pad}prpl_decimal_carry {s} = {{.initial = {var}.tag == PV_DECIMAL ? {var}.as.s : NULL}};"
                    );
                    s
                }
                CarryKind::Text => {
                    let s = self.fresh("txtcarry");
                    let _ = writeln!(
                        out,
                        "{pad}prpl_text_carry {s} = {{.initial = {var}.tag == PV_TEXT ? {var}.as.s : NULL}};"
                    );
                    s
                }
                CarryKind::Value => {
                    let s = self.fresh("valcarry");
                    let _ = writeln!(out, "{pad}prpl_val_carry {s} = {{.val = pv_share({var})}};");
                    s
                }
            };
            carry.push((kind, var, slot, line));
        }
        Some(Rewind { mark, scope, carry })
    }
}

impl Rewind {
    pub(super) fn scope_pair(&self) -> Option<(String, String)> {
        self.scope.clone()
    }

    fn has_value_carry(&self) -> bool {
        self.carry
            .iter()
            .any(|(kind, _, _, _)| *kind == CarryKind::Value)
    }

    fn emit_keep(&self, out: &mut String, pad: &str) {
        for (kind, var, slot, line) in &self.carry {
            match kind {
                CarryKind::Decimal => {
                    let _ = writeln!(out, "{pad}pv_keep_decimal(&{slot}, {var}, {line});");
                }
                CarryKind::Text => {
                    let _ = writeln!(out, "{pad}pv_keep_text(&{slot}, {var}, {line});");
                }
                CarryKind::Value => {
                    let _ = writeln!(out, "{pad}pv_keep_val(&{slot}, {var});");
                }
            }
        }
    }

    fn emit_restore(&self, out: &mut String, pad: &str) {
        for (kind, var, slot, _) in &self.carry {
            match kind {
                CarryKind::Decimal => {
                    let _ = writeln!(out, "{pad}if ({slot}.text[0]) {var} = pv_dec({slot}.text);");
                }
                CarryKind::Text => {
                    let _ = writeln!(
                        out,
                        "{pad}if ({slot}.active) {var} = pv_restore_text(&{slot});"
                    );
                }
                CarryKind::Value => {
                    let _ = writeln!(out, "{pad}if ({slot}.active) {var} = {slot}.val;");
                }
            }
        }
    }

    pub(super) fn emit(&self, out: &mut String, pad: &str) {
        self.emit_keep(out, pad);
        if let Some((s, open)) = &self.scope {
            let _ = writeln!(out, "#ifndef PRPL_EMBEDDED_NO_STD");
            let _ = writeln!(
                out,
                "{pad}if ({open}) {{ prpl_scope_end(&{s}, pv_null(), true); {open} = false; }}"
            );
            let _ = writeln!(out, "{pad}prpl_scope_begin(&{s});\n{pad}{open} = true;");
            let _ = writeln!(out, "#endif");
        } else if self.has_value_carry() {
            let _ = writeln!(out, "#ifndef PRPL_EMBEDDED_NO_STD");
            let _ = writeln!(out, "{pad}prpl_arena_rewind({});", self.mark);
            let _ = writeln!(out, "#endif");
        } else {
            let _ = writeln!(out, "{pad}prpl_arena_rewind({});", self.mark);
        }
        self.emit_restore(out, pad);
    }

    pub(super) fn emit_final(&self, out: &mut String, pad: &str) {
        self.emit_keep(out, pad);
        if let Some((s, open)) = &self.scope {
            let _ = writeln!(out, "#ifndef PRPL_EMBEDDED_NO_STD");
            let _ = writeln!(
                out,
                "{pad}if ({open}) {{ prpl_scope_end(&{s}, pv_null(), true); {open} = false; }}"
            );
            let _ = writeln!(out, "#endif");
        } else if self.has_value_carry() {
            let _ = writeln!(out, "#ifndef PRPL_EMBEDDED_NO_STD");
            let _ = writeln!(out, "{pad}prpl_arena_rewind({});", self.mark);
            let _ = writeln!(out, "#endif");
        } else {
            let _ = writeln!(out, "{pad}prpl_arena_rewind({});", self.mark);
        }
        self.emit_restore(out, pad);
        for (kind, var, slot, _) in &self.carry {
            match kind {
                CarryKind::Text => {
                    let _ = writeln!(out, "{pad}pv_free_text_carry(&{slot});");
                }
                CarryKind::Value => {
                    let _ = writeln!(
                        out,
                        "{pad}if ({slot}.active) {var} = pv_finish_val(&{slot});"
                    );
                }
                CarryKind::Decimal => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "rewind_tests.rs"]
mod tests;
