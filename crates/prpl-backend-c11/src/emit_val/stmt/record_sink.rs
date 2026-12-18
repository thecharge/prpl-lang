//! Discarded pushes can recycle the evicted value without copying it out.
use super::{PirExpr, ValEmitter};
use std::fmt::Write as _;

impl ValEmitter<'_> {
    pub(super) fn emit_record_sink(&mut self, out: &mut String, pad: &str, e: &PirExpr) -> bool {
        let PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } = e
        else {
            return false;
        };
        let [ring, item] = args.as_slice() else {
            return false;
        };
        if !matches!(receiver.as_ref(), PirExpr::Var(module, _) if module == "queue" && !self.is_any_local(module))
            || method != "push"
        {
            return false;
        }
        let target = self.emit_expr(out, ring, pad);
        let id = self.fresh("sink");
        let _ = writeln!(out, "{pad}prpl_val_t {id} = {target};");
        let value = self.emit_expr(out, item, pad);
        let _ = writeln!(out, "{pad}pv_queue_push({id}, {value}, false);");
        true
    }
}
