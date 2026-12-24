//! Keep loop-carried decimal results live across iteration and final rewinds.
use super::{PirExpr, PirStmt, ValEmitter};
use std::fmt::Write as _;

pub(super) struct Rewind {
    mark: String,
    carry: Vec<(String, String, usize)>,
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
        for (name, line) in names {
            let var = self.var_ref(&name);
            let slot = self.fresh("decimal");
            let _ = writeln!(
                out,
                "{pad}prpl_decimal_carry {slot} = {{.initial = {var}.tag == PV_DECIMAL ? {var}.as.s : NULL}};"
            );
            carry.push((var, slot, line));
        }
        Some(Rewind { mark, carry })
    }
}

impl Rewind {
    pub(super) fn emit(&self, out: &mut String, pad: &str) {
        for (var, slot, line) in &self.carry {
            let _ = writeln!(out, "{pad}pv_keep_decimal(&{slot}, {var}, {line});");
        }
        let _ = writeln!(out, "{pad}prpl_arena_rewind({});", self.mark);
        for (var, slot, _) in &self.carry {
            let _ = writeln!(out, "{pad}if ({slot}.text[0]) {var} = pv_dec({slot}.text);");
        }
    }
}
