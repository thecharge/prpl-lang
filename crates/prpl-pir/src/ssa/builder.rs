//! PIR-to-SSA module, layout, and statement lowering.

use super::types::{
    BlockId, BoundsFact, RecordLayoutMeta, RegionId, SsaArena, SsaBlock, SsaFn, SsaInst, SsaModule,
    SsaTerminator, TaintTag, ValueId,
};
use crate::{PirExpr, PirFn, PirModule, PirStmt};
use prpl_check::{Ty, WaitKind};
use prpl_syntax::ast::{AssignOp, BinOp};
use std::collections::BTreeMap;

/// Lower a structured [`PirModule`] into an arena-allocated typed [`SsaModule`].
pub fn lower_to_ssa(module: &PirModule) -> SsaModule {
    let mut layouts = BTreeMap::new();
    for (name, schema) in &module.records {
        layouts.insert(
            name.clone(),
            compute_layout_meta(name, schema, module.packed_records.contains(name)),
        );
    }

    let mut functions = Vec::with_capacity(module.functions.len() + 1);
    let mut name_counts: BTreeMap<String, usize> = BTreeMap::new();
    for func in &module.functions {
        let mut ssa_fn = lower_fn_to_ssa(func);
        let count = name_counts.entry(ssa_fn.name.clone()).or_insert(0);
        if *count > 0 {
            ssa_fn.name = format!("{}__{}", ssa_fn.name, *count);
        }
        *count += 1;
        functions.push(ssa_fn);
    }

    if !module.main_stmts.is_empty() {
        let main_fn = PirFn {
            name: "__main".to_owned(),
            params: Vec::new(),
            param_defaults: Vec::new(),
            param_setup_ends: Vec::new(),
            has_rest_param: false,
            mut_params: Vec::new(),
            ret: Ty::Void,
            wait_kind: WaitKind::Sync,
            is_generator: false,
            has_quantity_signature: false,
            arrays: crate::array::ArraySignature::default(),
            is_isolated: false,
            is_gpu: false,
            is_checkpoint: false,
            stage_name: None,
            span_name: None,
            decorators: Vec::new(),
            is_decorator: false,
            markers: crate::CompilerMarkers::default(),
            body: module.main_stmts.clone(),
        };
        functions.push(lower_fn_to_ssa(&main_fn));
    }

    SsaModule { layouts, functions }
}

fn compute_layout_meta(
    name: &str,
    schema: &prpl_check::RecordSchema,
    packed: bool,
) -> RecordLayoutMeta {
    let mut ordered: Vec<(&str, usize, usize)> = schema
        .fields
        .iter()
        .map(|f| {
            let (sz, al) = ty_size_align(&f.ty);
            (f.name.as_str(), sz, if packed { 1 } else { al })
        })
        .collect();
    if !packed {
        ordered.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
    }
    let mut offset = 0usize;
    let mut max_align = 1usize;
    let mut fields = Vec::with_capacity(ordered.len());
    for (fname, sz, al) in ordered {
        max_align = max_align.max(al);
        if !packed && al > 1 {
            let rem = offset % al;
            if rem != 0 {
                offset += al - rem;
            }
        }
        fields.push((fname.to_owned(), offset, sz));
        offset += sz;
    }
    if !packed && max_align > 1 {
        let rem = offset % max_align;
        if rem != 0 {
            offset += max_align - rem;
        }
    }
    RecordLayoutMeta {
        name: name.to_owned(),
        packed,
        align: max_align,
        size: offset,
        fields,
    }
}

const fn ty_size_align(ty: &Ty) -> (usize, usize) {
    match ty {
        Ty::Bool => (1, 1),
        Ty::Void => (0, 1),
        Ty::Text | Ty::List(_) | Ty::Data | Ty::Result(_) => (16, 8),
        Ty::Int | Ty::Float | Ty::Decimal | Ty::Record(_) | Ty::Unknown => (8, 8),
    }
}

pub(super) struct SsaBuilder {
    pub(super) arena: SsaArena,
    pub(super) blocks: Vec<SsaBlock>,
    pub(super) cur_bb: BlockId,
    pub(super) cur_region: RegionId,
    pub(super) next_region: u32,
    pub(super) region_parents: BTreeMap<RegionId, Option<RegionId>>,
    pub(super) defer_count: u8,
    pub(super) wait_kind: WaitKind,
}

impl SsaBuilder {
    pub(super) fn new(wait_kind: WaitKind) -> Self {
        let root_reg = RegionId(0);
        let mut region_parents = BTreeMap::new();
        region_parents.insert(root_reg, None);
        let entry = SsaBlock {
            id: BlockId(0),
            region: root_reg,
            insts: Vec::new(),
            defer_unwind_edges: Vec::new(),
            term: SsaTerminator::Return(None),
        };
        Self {
            arena: SsaArena::default(),
            blocks: vec![entry],
            cur_bb: BlockId(0),
            cur_region: root_reg,
            next_region: 1,
            region_parents,
            defer_count: 0,
            wait_kind,
        }
    }

    pub(super) fn new_block(&mut self, region: RegionId) -> BlockId {
        #[allow(clippy::cast_possible_truncation)]
        let id = BlockId(self.blocks.len() as u32);
        self.blocks.push(SsaBlock {
            id,
            region,
            insts: Vec::new(),
            defer_unwind_edges: Vec::new(),
            term: SsaTerminator::Return(None),
        });
        id
    }

    pub(super) fn push_region(&mut self) -> RegionId {
        let id = RegionId(self.next_region);
        self.next_region += 1;
        self.region_parents.insert(id, Some(self.cur_region));
        let prev = self.cur_region;
        self.cur_region = id;
        prev
    }

    pub(super) fn emit(
        &mut self,
        ty: Ty,
        taint: TaintTag,
        bounds: Option<BoundsFact>,
        inst: SsaInst,
    ) -> ValueId {
        let vid = self.arena.alloc(ty, self.cur_region, taint, bounds, inst);
        self.blocks[self.cur_bb.0 as usize].insts.push(vid);
        vid
    }

    pub(super) fn emit_clean(&mut self, ty: Ty, inst: SsaInst) -> ValueId {
        self.emit(ty, TaintTag::Clean, None, inst)
    }

    pub(super) fn set_term(&mut self, term: SsaTerminator) {
        self.blocks[self.cur_bb.0 as usize].term = term;
    }

    pub(super) fn lower_stmts(&mut self, stmts: &[PirStmt]) {
        for s in stmts {
            self.lower_stmt(s);
        }
    }

    pub(super) fn lower_stmt(&mut self, stmt: &PirStmt) {
        match stmt {
            PirStmt::Let {
                name, ty, value, ..
            } => {
                let v = self.lower_expr(value);
                self.emit(
                    ty.clone(),
                    TaintTag::Clean,
                    None,
                    SsaInst::StoreVar {
                        name: name.clone(),
                        val: v,
                    },
                );
            }
            PirStmt::Assign {
                name, op, value, ..
            } => self.lower_assign(name, *op, value),
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => self.lower_if(cond, then_body, else_body),
            PirStmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => self.lower_for_range(var, start, end, *inclusive, body),
            PirStmt::While { cond, body } => self.lower_while(cond, body),
            PirStmt::Return(opt) => {
                let v = opt.as_ref().map(|e| self.lower_expr(e));
                self.set_term(SsaTerminator::Return(v));
            }
            PirStmt::Exit(msg) => {
                let value = msg.as_ref().map(|e| self.lower_expr(e));
                self.set_term(SsaTerminator::Exit(value));
            }
            PirStmt::Assert {
                cond,
                message,
                line,
            } => {
                let c = self.lower_expr(cond);
                let message = self.lower_expr(message);
                self.emit(
                    Ty::Void,
                    TaintTag::Clean,
                    None,
                    SsaInst::Assert {
                        cond: c,
                        message,
                        line: *line,
                    },
                );
            }
            other => self.lower_effect_stmt(other),
        }
    }

    fn lower_assign(&mut self, name: &str, op: AssignOp, value: &PirExpr) {
        let rhs = self.lower_expr(value);
        let stored = if op == AssignOp::Set {
            rhs
        } else {
            let cur = self.emit(
                Ty::Int,
                TaintTag::Clean,
                None,
                SsaInst::LoadVar(name.to_owned()),
            );
            let bin = match op {
                AssignOp::Add => BinOp::Add,
                AssignOp::Sub => BinOp::Sub,
                AssignOp::Mul => BinOp::Mul,
                AssignOp::Div => BinOp::Div,
                AssignOp::Set => unreachable!(),
            };
            self.emit(
                Ty::Int,
                TaintTag::Clean,
                None,
                SsaInst::Binary {
                    op: bin,
                    lhs: cur,
                    rhs,
                },
            )
        };
        self.emit(
            Ty::Void,
            TaintTag::Clean,
            None,
            SsaInst::StoreVar {
                name: name.to_owned(),
                val: stored,
            },
        );
    }

    fn lower_effect_stmt(&mut self, stmt: &PirStmt) {
        match stmt {
            PirStmt::Defer(expr) => self.lower_defer_stmt(expr),
            PirStmt::Yield(expr) => {
                self.wait_kind = WaitKind::MayWait;
                let v = self.lower_expr(expr);
                self.emit_clean(Ty::Void, SsaInst::Yield(v));
            }
            PirStmt::MemLimit { limit_bytes, body } => {
                let prev_reg = self.push_region();
                self.emit_clean(
                    Ty::Void,
                    SsaInst::MemLimitEnter {
                        bytes: *limit_bytes,
                    },
                );
                self.lower_stmts(body);
                self.emit_clean(Ty::Void, SsaInst::MemLimitExit);
                self.cur_region = prev_reg;
            }
            PirStmt::Print(parts) => self.lower_print_stmt(parts),
            PirStmt::Expr(e) => {
                let _ = self.lower_expr(e);
            }
            PirStmt::LoadCsv { .. } | PirStmt::LetPattern { .. } | PirStmt::AssignTarget { .. } => {
                self.lower_binding_stmt(stmt);
            }
            PirStmt::ForRecordList {
                var,
                record_name,
                list_var,
                body,
            } => self.lower_for_record_list_ssa(var, record_name, list_var, body),
            PirStmt::CapFor {
                var,
                start,
                end,
                inclusive,
                cap,
                body,
            } => {
                self.wait_kind = WaitKind::MayWait;
                let _ = self.emit_clean(
                    Ty::Int,
                    SsaInst::ConstInt(i64::try_from(*cap).unwrap_or(i64::MAX)),
                );
                self.lower_for_range(var, start, end, *inclusive, body);
            }
            PirStmt::Forever { body } => {
                let prev = self.push_region();
                self.lower_stmts(body);
                self.cur_region = prev;
            }
            PirStmt::ForEach {
                pat_names,
                iter,
                cap,
                body,
            } => self.lower_for_each_ssa(pat_names, iter, *cap, body),
            PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Let { .. }
            | PirStmt::Assign { .. }
            | PirStmt::If { .. }
            | PirStmt::ForRange { .. }
            | PirStmt::While { .. }
            | PirStmt::Return(_)
            | PirStmt::Exit(_)
            | PirStmt::Assert { .. } => {}
        }
    }

    fn lower_defer_stmt(&mut self, expr: &PirExpr) {
        let action = self.lower_expr(expr);
        let slot = self.defer_count;
        self.defer_count = self.defer_count.saturating_add(1);
        self.emit_clean(Ty::Void, SsaInst::RegisterDefer { slot, action });
        let unwind_bb = self.new_block(self.cur_region);
        self.blocks[self.cur_bb.0 as usize]
            .defer_unwind_edges
            .push(unwind_bb);
    }

    fn lower_print_stmt(&mut self, parts: &[crate::PirPrintPart]) {
        let vals: Vec<ValueId> = parts
            .iter()
            .map(|p| match p {
                crate::PirPrintPart::Lit(s) => {
                    self.emit_clean(Ty::Text, SsaInst::ConstText(s.clone()))
                }
                crate::PirPrintPart::Expr(e, _) => self.lower_expr(e),
            })
            .collect();
        self.emit_clean(Ty::Void, SsaInst::Print(vals));
    }

    fn lower_binding_stmt(&mut self, stmt: &PirStmt) {
        match stmt {
            PirStmt::LoadCsv { var_name, path, .. } => {
                let p = self.emit(
                    Ty::Text,
                    TaintTag::Tainted,
                    None,
                    SsaInst::ConstText(path.clone()),
                );
                self.emit(
                    Ty::Data,
                    TaintTag::Tainted,
                    None,
                    SsaInst::StoreVar {
                        name: var_name.clone(),
                        val: p,
                    },
                );
            }
            PirStmt::LetPattern {
                names, ty, value, ..
            } => {
                let v = self.lower_expr(value);
                for name in names {
                    self.emit_clean(
                        ty.clone(),
                        SsaInst::StoreVar {
                            name: name.clone(),
                            val: v,
                        },
                    );
                }
            }
            PirStmt::AssignTarget { target, value, .. } => {
                let t = self.lower_expr(target);
                let v = self.lower_expr(value);
                self.emit_clean(Ty::Void, SsaInst::StoreTarget { target: t, val: v });
            }
            PirStmt::Let { .. }
            | PirStmt::Assign { .. }
            | PirStmt::If { .. }
            | PirStmt::ForRange { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
    }

    fn lower_for_record_list_ssa(
        &mut self,
        var: &str,
        record_name: &str,
        list_var: &str,
        body: &[PirStmt],
    ) {
        let list_v = self.emit_clean(
            Ty::List(Box::new(Ty::Record(record_name.to_owned()))),
            SsaInst::LoadVar(list_var.to_owned()),
        );
        let prev = self.push_region();
        self.emit_clean(
            Ty::Record(record_name.to_owned()),
            SsaInst::StoreVar {
                name: var.to_owned(),
                val: list_v,
            },
        );
        self.lower_stmts(body);
        self.cur_region = prev;
    }

    fn lower_for_each_ssa(
        &mut self,
        pat_names: &[String],
        iter: &PirExpr,
        cap: Option<usize>,
        body: &[PirStmt],
    ) {
        if cap.is_some() {
            self.wait_kind = WaitKind::MayWait;
        }
        let iter_v = self.lower_expr(iter);
        let prev = self.push_region();
        for name in pat_names {
            self.emit_clean(
                Ty::Unknown,
                SsaInst::StoreVar {
                    name: name.clone(),
                    val: iter_v,
                },
            );
        }
        self.lower_stmts(body);
        self.cur_region = prev;
    }

    fn lower_if(&mut self, cond: &PirExpr, then_body: &[PirStmt], else_body: &[PirStmt]) {
        let c = self.lower_expr(cond);
        let then_bb = self.new_block(self.cur_region);
        let else_bb = self.new_block(self.cur_region);
        let merge_bb = self.new_block(self.cur_region);
        self.set_term(SsaTerminator::Branch {
            cond: c,
            then_bb,
            else_bb,
        });

        self.cur_bb = then_bb;
        self.lower_stmts(then_body);
        if matches!(
            self.blocks[self.cur_bb.0 as usize].term,
            SsaTerminator::Return(None)
        ) {
            self.set_term(SsaTerminator::Jump(merge_bb));
        }

        self.cur_bb = else_bb;
        self.lower_stmts(else_body);
        if matches!(
            self.blocks[self.cur_bb.0 as usize].term,
            SsaTerminator::Return(None)
        ) {
            self.set_term(SsaTerminator::Jump(merge_bb));
        }

        self.cur_bb = merge_bb;
    }

    fn lower_for_range(
        &mut self,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        body: &[PirStmt],
    ) {
        let s_val = self.lower_expr(start);
        let e_val = self.lower_expr(end);
        self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::StoreVar {
                name: var.to_owned(),
                val: s_val,
            },
        );
        let head_bb = self.new_block(self.cur_region);
        let body_bb = self.new_block(self.cur_region);
        let exit_bb = self.new_block(self.cur_region);
        self.set_term(SsaTerminator::Jump(head_bb));

        self.cur_bb = head_bb;
        let cur = self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::LoadVar(var.to_owned()),
        );
        let cond = self.emit(
            Ty::Bool,
            TaintTag::Clean,
            None,
            SsaInst::Binary {
                op: if inclusive { BinOp::Le } else { BinOp::Lt },
                lhs: cur,
                rhs: e_val,
            },
        );
        self.set_term(SsaTerminator::Branch {
            cond,
            then_bb: body_bb,
            else_bb: exit_bb,
        });

        self.cur_bb = body_bb;
        let prev_reg = self.push_region();
        self.lower_stmts(body);
        let one = self.emit(Ty::Int, TaintTag::Clean, None, SsaInst::ConstInt(1));
        let cur2 = self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::LoadVar(var.to_owned()),
        );
        if inclusive {
            self.advance_unless_last(cur2, e_val, exit_bb);
        }
        let next = self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::Binary {
                op: BinOp::Add,
                lhs: cur2,
                rhs: one,
            },
        );
        self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::StoreVar {
                name: var.to_owned(),
                val: next,
            },
        );
        self.cur_region = prev_reg;
        self.set_term(SsaTerminator::Jump(head_bb));
        self.cur_bb = exit_bb;
    }

    fn advance_unless_last(&mut self, current: ValueId, end: ValueId, exit: BlockId) {
        let advance = self.new_block(self.cur_region);
        let more = self.emit(
            Ty::Bool,
            TaintTag::Clean,
            None,
            SsaInst::Binary {
                op: BinOp::Lt,
                lhs: current,
                rhs: end,
            },
        );
        self.set_term(SsaTerminator::Branch {
            cond: more,
            then_bb: advance,
            else_bb: exit,
        });
        self.cur_bb = advance;
    }

    fn lower_while(&mut self, cond_expr: &PirExpr, body: &[PirStmt]) {
        let head_bb = self.new_block(self.cur_region);
        let body_bb = self.new_block(self.cur_region);
        let exit_bb = self.new_block(self.cur_region);
        self.set_term(SsaTerminator::Jump(head_bb));

        self.cur_bb = head_bb;
        let c = self.lower_expr(cond_expr);
        self.set_term(SsaTerminator::Branch {
            cond: c,
            then_bb: body_bb,
            else_bb: exit_bb,
        });

        self.cur_bb = body_bb;
        self.lower_stmts(body);
        self.set_term(SsaTerminator::Jump(head_bb));
        self.cur_bb = exit_bb;
    }
}

fn lower_fn_to_ssa(func: &PirFn) -> SsaFn {
    let mut b = SsaBuilder::new(func.wait_kind);
    for (idx, (name, ty)) in func.params.iter().enumerate() {
        b.emit(
            ty.clone(),
            TaintTag::Clean,
            None,
            SsaInst::Param {
                index: idx,
                name: name.clone(),
            },
        );
    }
    b.lower_stmts(&func.body);
    SsaFn {
        name: func.name.clone(),
        wait_kind: b.wait_kind,
        ret: func.ret.clone(),
        arena: b.arena,
        blocks: b.blocks,
        region_parents: b.region_parents,
        defer_count: b.defer_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssa::verify::verify_ssa_module;

    #[test]
    fn lowers_for_record_list_and_cap_for_headers() {
        let mut b = SsaBuilder::new(WaitKind::Sync);
        b.lower_stmts(&[
            PirStmt::ForRecordList {
                var: "row".into(),
                record_name: "Row".into(),
                list_var: "rows".into(),
                body: vec![],
            },
            PirStmt::CapFor {
                var: "i".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Var("n".into(), Ty::Int),
                inclusive: false,
                cap: 4,
                body: vec![],
            },
        ]);
        let f = SsaFn {
            name: "t".into(),
            wait_kind: b.wait_kind,
            ret: Ty::Void,
            arena: b.arena,
            blocks: b.blocks,
            region_parents: b.region_parents,
            defer_count: b.defer_count,
        };
        let m = SsaModule {
            layouts: BTreeMap::new(),
            functions: vec![f],
        };
        verify_ssa_module(&m).expect("valid SSA");
        let insts = &m.functions[0].arena.values;
        assert_eq!(m.functions[0].wait_kind, WaitKind::MayWait);
        let has = |p: fn(&SsaInst) -> bool| insts.iter().any(|v| p(&v.inst));
        assert!(has(|i| matches!(i, SsaInst::LoadVar(n) if n == "rows")));
        assert!(has(
            |i| matches!(i, SsaInst::StoreVar { name, .. } if name == "row")
        ));
        assert!(has(|i| matches!(i, SsaInst::LoadVar(n) if n == "n")));
        assert!(has(|i| matches!(i, SsaInst::ConstInt(4))));
    }
}
