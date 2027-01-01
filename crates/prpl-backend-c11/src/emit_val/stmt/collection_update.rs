//! Self-assigning persistent collection updates (`map.set`, `set.add`, `graph.add_node`, `graph.add_edge`).

use super::super::ValEmitter;
use super::set_item_can_borrow;
use prpl_pir::PirExpr;
use std::fmt::Write as _;

enum CollectionUpdate<'a> {
    MapSet(&'a PirExpr, &'a PirExpr),
    SetAdd(&'a PirExpr),
    GraphAddNode(&'a PirExpr),
    GraphAddEdge(&'a PirExpr, Option<&'a PirExpr>),
}

fn update_arguments<'a>(
    target: &str,
    module: &str,
    method: &str,
    args: &'a [PirExpr],
) -> Option<CollectionUpdate<'a>> {
    let (PirExpr::Var(source, _), rest) = args.split_first()? else {
        return None;
    };
    if source != target {
        return None;
    }
    match (module, method, rest) {
        ("map" | "std/map", "set", [key, item]) => Some(CollectionUpdate::MapSet(key, item)),
        ("set" | "std/set", "add", [item]) if set_item_can_borrow(item) => {
            Some(CollectionUpdate::SetAdd(item))
        }
        ("graph" | "std/graph", "add_node", [key]) => Some(CollectionUpdate::GraphAddNode(key)),
        ("graph" | "std/graph", "add_edge", [enodes]) => {
            Some(CollectionUpdate::GraphAddEdge(enodes, None))
        }
        ("graph" | "std/graph", "add_edge", [enodes, weight]) => {
            Some(CollectionUpdate::GraphAddEdge(enodes, Some(weight)))
        }
        _ => None,
    }
}

impl ValEmitter<'_> {
    pub(super) fn emit_collection_update(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        value: &PirExpr,
    ) -> bool {
        let PirExpr::MethodCall {
            receiver,
            method,
            args,
            line,
            ..
        } = value
        else {
            return false;
        };
        let PirExpr::Var(module, _) = receiver.as_ref() else {
            return false;
        };
        if self.is_any_local(module)
            || !self.is_any_local(name)
            || args
                .iter()
                .any(|a| matches!(a, PirExpr::Spread(_)) || self.may_write_var(a, name))
        {
            return false;
        }
        let Some(update) = update_arguments(name, module, method, args) else {
            return false;
        };
        let lhs = self.var_ref(name);
        let saved = self.fresh("site");
        let _ = writeln!(out, "{pad}int {saved} = prpl_allocation_site({line});");
        match update {
            CollectionUpdate::MapSet(key, item) => {
                let mark = self.fresh("mm");
                let _ = writeln!(out, "{pad}prpl_arena_mark_t {mark} = prpl_arena_save();");
                let key_slot = self.fresh("key");
                let key = self.emit_expr(out, key, pad);
                let _ = writeln!(out, "{pad}prpl_val_t {key_slot} = {key};");
                let item = self.emit_expr(out, item, pad);
                let _ = writeln!(
                    out,
                    "{pad}{lhs} = pv_map_update_reclaim({lhs}, {key_slot}, {item}, true, {mark});"
                );
            }
            CollectionUpdate::SetAdd(item) => {
                let item = self.emit_expr(out, item, pad);
                let _ = writeln!(out, "{pad}{lhs} = pv_set_update({lhs}, {item}, true);");
            }
            CollectionUpdate::GraphAddNode(key) => {
                let key = self.emit_expr(out, key, pad);
                let _ = writeln!(
                    out,
                    "{pad}{lhs} = pv_graph_add_node_update({lhs}, {key}, true);"
                );
            }
            CollectionUpdate::GraphAddEdge(enodes, weight) => {
                let enodes_slot = self.fresh("enodes");
                let enodes = self.emit_expr(out, enodes, pad);
                let _ = writeln!(out, "{pad}prpl_val_t {enodes_slot} = {enodes};");
                let weight_c = match weight {
                    Some(w) => self.emit_expr(out, w, pad),
                    None => "pv_int(0)".to_owned(),
                };
                let _ = writeln!(
                    out,
                    "{pad}{lhs} = pv_graph_add_edge_update({lhs}, {enodes_slot}, {weight_c}, true);"
                );
            }
        }
        let _ = writeln!(out, "{pad}prpl_allocation_site({saved});");
        true
    }

    pub(super) fn emit_self_push(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        lhs: &str,
        item: &PirExpr,
    ) {
        let scope_depth = self.active_loop_scopes.len();
        let in_parent =
            scope_depth > 0 && !self.local_vars.last().is_some_and(|s| s.contains(name));
        let reclaim = !in_parent && matches!(item, PirExpr::RecordLit { .. } | PirExpr::Format(_));
        let mark = reclaim.then(|| {
            let m = self.fresh("pm");
            let _ = writeln!(out, "{pad}prpl_arena_mark_t {m} = prpl_arena_save();");
            m
        });
        let rv = self.emit_expr(out, item, pad);
        if matches!(item, PirExpr::CheckContract { .. }) {
            let tmp = self.fresh("item");
            let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {rv};");
            if in_parent {
                let _ = writeln!(
                    out,
                    "{pad}if (!g_prpl_in_fault) pv_self_push_in_parent(&({lhs}), {tmp}, {scope_depth});"
                );
            } else {
                let _ = writeln!(
                    out,
                    "{pad}if (!g_prpl_in_fault) pv_self_push(&({lhs}), {tmp});"
                );
            }
        } else if let Some(m) = mark {
            let _ = writeln!(out, "{pad}pv_self_push_reclaim(&({lhs}), {rv}, {m});");
        } else if in_parent {
            let _ = writeln!(
                out,
                "{pad}pv_self_push_in_parent(&({lhs}), {rv}, {scope_depth});"
            );
        } else {
            let _ = writeln!(out, "{pad}pv_self_push(&({lhs}), {rv});");
        }
    }
}
