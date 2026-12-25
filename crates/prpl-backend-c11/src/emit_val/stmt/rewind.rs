//! Keep loop-carried decimal and text results live across iteration and final rewinds.
use super::super::helpers::CarryKind;
use super::{PirExpr, PirStmt, ValEmitter};
use std::fmt::Write as _;

pub(super) struct Rewind {
    mark: String,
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
        let names = super::super::helpers::check_rewind(self.module, cond, body, false)?;
        // A generator can suspend mid-iteration. An inaccessible or shadowed
        // destination also requires the ordinary owner lifetime.
        if !names.is_empty()
            && (self.frame_prefix.is_some() || names.keys().any(|name| !self.is_any_local(name)))
        {
            return None;
        }
        let mark = self.fresh("lmark");
        let _ = writeln!(out, "{pad}prpl_arena_mark_t {mark} = prpl_arena_save();");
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
            };
            carry.push((kind, var, slot, line));
        }
        Some(Rewind { mark, carry })
    }
}

impl Rewind {
    pub(super) fn emit(&self, out: &mut String, pad: &str) {
        for (kind, var, slot, line) in &self.carry {
            match kind {
                CarryKind::Decimal => {
                    let _ = writeln!(out, "{pad}pv_keep_decimal(&{slot}, {var}, {line});");
                }
                CarryKind::Text => {
                    let _ = writeln!(out, "{pad}pv_keep_text(&{slot}, {var}, {line});");
                }
            }
        }
        let _ = writeln!(out, "{pad}prpl_arena_rewind({});", self.mark);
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
            }
        }
    }

    pub(super) fn emit_cleanup(&self, out: &mut String, pad: &str) {
        for (kind, _, slot, _) in &self.carry {
            if *kind == CarryKind::Text {
                let _ = writeln!(out, "{pad}pv_free_text_carry(&{slot});");
            }
        }
    }

    pub(super) fn emit_final(&self, out: &mut String, pad: &str) {
        self.emit(out, pad);
        self.emit_cleanup(out, pad);
    }
}
