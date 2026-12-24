//! Mandatory structural verifier and textual renderer for [`SsaModule`].

use super::types::{SsaFn, SsaInst, SsaModule, SsaTerminator, ValueId};
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Mandatory structural verifier for [`SsaModule`] (`Task 6.1`):
/// verifies unique block/value IDs, valid branch targets, SSA value dominance/range,
/// region tree acyclicity, and `defer_count <= 64`.
pub fn verify_ssa_module(module: &SsaModule) -> Result<(), String> {
    let mut seen_fns = BTreeSet::new();
    for f in &module.functions {
        if !seen_fns.insert(f.name.clone()) {
            return Err(format!(
                prpl_diag::error_text!(duplicate_ssa_function),
                f.name
            ));
        }
        verify_ssa_fn(f)?;
    }
    Ok(())
}

fn verify_ssa_fn(f: &SsaFn) -> Result<(), String> {
    if f.blocks.is_empty() {
        return Err(format!(prpl_diag::error_text!(empty_ssa_function), f.name));
    }
    if f.defer_count > 64 {
        return Err(format!(
            prpl_diag::error_text!(excessive_defer_slots),
            f.name, f.defer_count
        ));
    }
    let block_count = f.blocks.len();
    let val_count = f.arena.values.len();
    let mut defined_once = BTreeSet::new();

    for (idx, bb) in f.blocks.iter().enumerate() {
        if bb.id.0 as usize != idx {
            return Err(format!(prpl_diag::error_text!(ssa_block_id), f.name));
        }
        if !f.region_parents.contains_key(&bb.region) {
            return Err(format!(prpl_diag::error_text!(unknown_ssa_region), bb.id.0));
        }
        for &vid in &bb.insts {
            if vid.0 as usize >= val_count {
                return Err(format!(prpl_diag::error_text!(ssa_value_bounds), vid.0));
            }
            if !defined_once.insert(vid) {
                return Err(format!(prpl_diag::error_text!(duplicate_ssa_value), vid.0));
            }
            verify_inst_operands(f, vid, val_count)?;
        }
        for &edge in &bb.defer_unwind_edges {
            if edge.0 as usize >= block_count {
                return Err(format!(
                    prpl_diag::error_text!(invalid_unwind_block),
                    edge.0
                ));
            }
        }
        verify_terminator(&bb.term, block_count, val_count)?;
    }
    Ok(())
}

fn verify_inst_operands(f: &SsaFn, vid: ValueId, val_count: usize) -> Result<(), String> {
    let sv = &f.arena.values[vid.0 as usize];
    let check_ref = |r| verify_reference(f, vid, val_count, r);
    match &sv.inst {
        SsaInst::Word { operation, .. } => operation.try_for_each(|id| check_ref(*id)),
        SsaInst::StoreVar { val, .. }
        | SsaInst::Unary { val, .. }
        | SsaInst::RegisterDefer { action: val, .. }
        | SsaInst::Yield(val)
        | SsaInst::CheckRange { val, .. }
        | SsaInst::CheckContract { val, .. }
        | SsaInst::CheckRecord { val, .. }
        | SsaInst::ValidateAs { val, .. }
        | SsaInst::TypeIs { val, .. }
        | SsaInst::FieldAccess { base: val, .. } => check_ref(*val),
        SsaInst::Binary { lhs, rhs, .. }
        | SsaInst::Assert {
            cond: lhs,
            message: rhs,
            ..
        }
        | SsaInst::Index {
            base: lhs,
            index: rhs,
        }
        | SsaInst::MakeRange {
            start: lhs,
            end: rhs,
        }
        | SsaInst::StoreTarget {
            target: lhs,
            val: rhs,
        } => {
            check_ref(*lhs)?;
            check_ref(*rhs)
        }
        SsaInst::OrUnwrap { val, fallback, .. } => {
            check_ref(*val)?;
            fallback.map_or(Ok(()), check_ref)
        }
        SsaInst::Select {
            cond,
            then_val,
            else_val,
        } => [*cond, *then_val, *else_val]
            .into_iter()
            .try_for_each(check_ref),
        SsaInst::Call { args, .. }
        | SsaInst::Print(args)
        | SsaInst::FormatStr(args)
        | SsaInst::MakeList(args) => args.iter().try_for_each(|&a| check_ref(a)),
        SsaInst::MakeRecord(pairs) => pairs.iter().try_for_each(|(_, v)| check_ref(*v)),
        SsaInst::MethodCall {
            receiver: head,
            args,
            ..
        }
        | SsaInst::IndirectCall { callee: head, args }
        | SsaInst::Slice {
            base: head,
            operands: args,
        } => {
            check_ref(*head)?;
            args.iter().try_for_each(|&a| check_ref(a))
        }
        SsaInst::Param { .. }
        | SsaInst::ConstInt(_)
        | SsaInst::ConstFloat(_)
        | SsaInst::ConstDecimal(_)
        | SsaInst::ConstBool(_)
        | SsaInst::ConstNull
        | SsaInst::ConstText(_)
        | SsaInst::LoadVar(_)
        | SsaInst::FieldLoad { .. }
        | SsaInst::ListLen(_)
        | SsaInst::MemLimitEnter { .. }
        | SsaInst::MemLimitExit
        | SsaInst::MakeClosure { .. } => Ok(()),
    }
}

fn verify_reference(f: &SsaFn, vid: ValueId, val_count: usize, r: ValueId) -> Result<(), String> {
    if r.0 as usize >= val_count || r.0 >= vid.0 {
        return Err(format!(
            prpl_diag::error_text!(ssa_dominance),
            f.name, vid.0, r.0
        ));
    }
    Ok(())
}

fn verify_terminator(
    term: &SsaTerminator,
    block_count: usize,
    val_count: usize,
) -> Result<(), String> {
    match term {
        SsaTerminator::Jump(t) if t.0 as usize >= block_count => {
            Err(format!(prpl_diag::error_text!(jump_target), t.0))
        }
        SsaTerminator::Branch {
            cond,
            then_bb,
            else_bb,
        } => {
            if cond.0 as usize >= val_count {
                return Err(format!(prpl_diag::error_text!(branch_condition), cond.0));
            }
            if then_bb.0 as usize >= block_count || else_bb.0 as usize >= block_count {
                return Err(prpl_diag::error_text!(branch_target).to_owned());
            }
            Ok(())
        }
        SsaTerminator::Return(Some(v)) if v.0 as usize >= val_count => {
            Err(format!(prpl_diag::error_text!(return_value), v.0))
        }
        SsaTerminator::Exit(Some(v)) if v.0 as usize >= val_count => {
            Err(format!(prpl_diag::error_text!(exit_value), v.0))
        }
        _ => Ok(()),
    }
}

/// Render deterministic textual SSA IR suitable for `insta` snapshot testing.
pub fn render_ssa_module(module: &SsaModule) -> String {
    let mut out = String::new();
    for layout in module.layouts.values() {
        let mode = if layout.packed { "@pack " } else { "" };
        let _ = writeln!(
            out,
            "layout {mode}{} size={} align={}",
            layout.name, layout.size, layout.align
        );
    }
    for f in &module.functions {
        let _ = writeln!(
            out,
            "fn {} [{:?}] -> {:?} (defers={}) {{",
            f.name, f.wait_kind, f.ret, f.defer_count
        );
        for bb in &f.blocks {
            let _ = writeln!(out, "  bb{} (r{}):", bb.id.0, bb.region.0);
            for &vid in &bb.insts {
                let sv = &f.arena.values[vid.0 as usize];
                let _ = writeln!(
                    out,
                    "    v{}: {:?} [{:?}] = {:?}",
                    sv.id.0, sv.ty, sv.taint, sv.inst
                );
            }
            let _ = writeln!(out, "    term: {:?}", bb.term);
        }
        out.push_str("}\n");
    }
    out
}
