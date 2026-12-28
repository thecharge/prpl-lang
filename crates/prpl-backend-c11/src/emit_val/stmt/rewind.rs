//! Keep loop-carried decimal and text results live across iteration and final rewinds.
use super::super::helpers::CarryKind;
use super::{PirExpr, PirStmt, ValEmitter};
use std::fmt::Write as _;

pub(super) struct Rewind {
    mark: String,
    scope: Option<(String, String)>,
    carry: Vec<(CarryKind, String, String, usize)>,
}

impl ValEmitter<'_> {
    pub(super) fn loop_mark(
        &mut self,
        out: &mut String,
        pad: &str,
        cond: Option<&PirExpr>,
        body: &[PirStmt],
    ) -> Option<Rewind> {
        let plan = super::super::helpers::check_rewind(self.module, cond, body, false)?;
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
