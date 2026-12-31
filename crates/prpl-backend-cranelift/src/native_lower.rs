//! Statement, control-flow, and C `main` entry-shim lowering into Cranelift CLIF SSA.

use crate::native_abi::{RuntimeFuncs, StringPool, clif_type};
use crate::native_consts::NativeConst;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{Block, InstBuilder, MemFlags, TrapCode, Type, Value, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{FuncId, Module};
use cranelift_object::ObjectModule;
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt};
use prpl_syntax::ast::AssignOp;
use std::collections::BTreeMap;

/// Shared module-level metadata needed during function lowering.
pub(crate) struct LowerEnv<'a> {
    pub func_ids: &'a BTreeMap<String, FuncId>,
    pub func_sigs: &'a BTreeMap<String, (Vec<Ty>, Ty)>,
    pub record_slots: &'a BTreeMap<(String, String), (i64, Ty)>,
    pub record_counts: &'a BTreeMap<String, i64>,
    pub module_consts: &'a BTreeMap<String, NativeConst>,
    pub rt: RuntimeFuncs,
    pub ptr_ty: Type,
}

/// Per-function Cranelift SSA lowering state.
pub(crate) struct NativeLowerer<'a, 'b> {
    pub obj_mod: &'a mut ObjectModule,
    pub strings: &'a mut StringPool,
    pub env: &'a LowerEnv<'a>,
    pub builder: FunctionBuilder<'b>,
    pub vars: BTreeMap<String, Variable>,
    pub var_tys: BTreeMap<String, Ty>,
    pub loop_stack: Vec<(Block, Block)>,
    pub ret_ty: Ty,
    pub next_var: u32,
}

impl NativeLowerer<'_, '_> {
    pub(crate) fn var_for(&mut self, name: &str, ty: &Ty) -> Variable {
        if let Some(&var) = self.vars.get(name) {
            return var;
        }
        let var = Variable::from_u32(self.next_var);
        self.next_var += 1;
        let cty = clif_type(ty, self.env.ptr_ty);
        self.builder.declare_var(var, cty);
        let init = self.zero_value(cty);
        self.builder.def_var(var, init);
        self.vars.insert(name.to_owned(), var);
        self.var_tys.insert(name.to_owned(), ty.clone());
        var
    }

    pub(crate) fn zero_value(&mut self, cty: Type) -> Value {
        if cty == types::F64 {
            self.builder.ins().f64const(0.0)
        } else {
            self.builder.ins().iconst(cty, 0)
        }
    }

    pub(crate) fn call_rt(&mut self, id: FuncId, args: &[Value]) -> Vec<Value> {
        let fref = self.obj_mod.declare_func_in_func(id, self.builder.func);
        let inst = self.builder.ins().call(fref, args);
        self.builder.inst_results(inst).to_vec()
    }

    pub(crate) fn pack_to_i64(&mut self, val: Value, ty: &Ty) -> Value {
        if matches!(ty, Ty::Float) {
            self.builder.ins().bitcast(types::I64, MemFlags::new(), val)
        } else {
            val
        }
    }

    pub(crate) fn unpack_from_i64(&mut self, raw: Value, ty: &Ty) -> Value {
        if matches!(ty, Ty::Float) {
            self.builder.ins().bitcast(types::F64, MemFlags::new(), raw)
        } else {
            raw
        }
    }

    pub(crate) fn lower_stmts(&mut self, stmts: &[PirStmt]) -> Result<bool, String> {
        for stmt in stmts {
            if self.lower_stmt(stmt)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn lower_stmt(&mut self, stmt: &PirStmt) -> Result<bool, String> {
        match stmt {
            PirStmt::Let {
                name, ty, value, ..
            } => self.lower_let(name, ty, value),
            PirStmt::Assign {
                name, op, value, ..
            } => {
                self.lower_assign(name, *op, value)?;
                Ok(false)
            }
            PirStmt::AssignTarget {
                target, op, value, ..
            } => {
                self.lower_assign_target(target, *op, value)?;
                Ok(false)
            }
            PirStmt::Print(parts) => {
                self.lower_print(parts)?;
                Ok(false)
            }
            PirStmt::Assert { cond, message, .. } => {
                self.lower_assert(cond, message)?;
                Ok(false)
            }
            PirStmt::Expr(expr) => {
                let _ = self.lower_expr(expr)?;
                Ok(false)
            }
            _ => self.lower_control_stmt(stmt),
        }
    }

    fn lower_let(&mut self, name: &str, ty: &Ty, value: &PirExpr) -> Result<bool, String> {
        let (val, actual_ty) = match value {
            PirExpr::RecordLit {
                fields,
                ty: Ty::Unknown,
            } if matches!(ty, Ty::Record(_)) => self.lower_record_lit(fields, ty)?,
            _ => self.lower_expr(value)?,
        };
        let effective = if matches!(ty, Ty::Unknown) {
            &actual_ty
        } else {
            ty
        };
        let coerced = self.coerce_value(val, &actual_ty, effective);
        let var = self.var_for(name, effective);
        self.builder.def_var(var, coerced);
        Ok(false)
    }

    fn lower_control_stmt(&mut self, stmt: &PirStmt) -> Result<bool, String> {
        match stmt {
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
            PirStmt::Forever { body } => self.lower_while(&PirExpr::Bool(true), body),
            PirStmt::Skip => self.lower_loop_jump(true),
            PirStmt::Stop => self.lower_loop_jump(false),
            PirStmt::Return(opt) => self.lower_return(opt.as_ref()),
            PirStmt::Exit(opt) => self.lower_exit(opt.as_ref()),
            _ => Err(prpl_diag::error_text!(clif_lower_unsupported_stmt).to_owned()),
        }
    }

    fn lower_loop_jump(&mut self, is_skip: bool) -> Result<bool, String> {
        let Some(&(cont_blk, brk_blk)) = self.loop_stack.last() else {
            return Err(prpl_diag::error_text!(clif_loop_control_outside).to_owned());
        };
        let target = if is_skip { cont_blk } else { brk_blk };
        self.builder.ins().jump(target, &[]);
        Ok(true)
    }

    fn lower_return(&mut self, opt: Option<&PirExpr>) -> Result<bool, String> {
        let val = if let Some(expr) = opt {
            let (v, vty) = self.lower_expr(expr)?;
            let ret_ty = self.ret_ty.clone();
            self.coerce_value(v, &vty, &ret_ty)
        } else {
            let cty = clif_type(&self.ret_ty, self.env.ptr_ty);
            self.zero_value(cty)
        };
        self.builder.ins().return_(&[val]);
        Ok(true)
    }

    fn lower_exit(&mut self, opt: Option<&PirExpr>) -> Result<bool, String> {
        let (code, msg) = match opt {
            Some(expr) => {
                let (v, vty) = self.lower_expr(expr)?;
                if matches!(vty, Ty::Text) {
                    (self.builder.ins().iconst(types::I64, 1), v)
                } else {
                    (v, self.builder.ins().iconst(self.env.ptr_ty, 0))
                }
            }
            None => (
                self.builder.ins().iconst(types::I64, 0),
                self.builder.ins().iconst(self.env.ptr_ty, 0),
            ),
        };
        self.call_rt(self.env.rt.rt_exit, &[code, msg]);
        let cty = self.builder.func.signature.returns.first().map_or_else(
            || clif_type(&self.ret_ty, self.env.ptr_ty),
            |p| p.value_type,
        );
        let zero = self.zero_value(cty);
        self.builder.ins().return_(&[zero]);
        Ok(true)
    }

    fn lower_assert(&mut self, cond: &PirExpr, message: &PirExpr) -> Result<(), String> {
        let (cv, _) = self.lower_expr(cond)?;
        let (ptr, len) = match message {
            PirExpr::Text(s) => {
                self.strings
                    .emit_slice(self.obj_mod, &mut self.builder, self.env.ptr_ty, s)?
            }
            _ => self.strings.emit_slice(
                self.obj_mod,
                &mut self.builder,
                self.env.ptr_ty,
                "assertion failed",
            )?,
        };
        self.call_rt(self.env.rt.rt_assert, &[cv, ptr, len]);
        Ok(())
    }

    fn lower_print(&mut self, parts: &[PirPrintPart]) -> Result<(), String> {
        for part in parts {
            match part {
                PirPrintPart::Lit(lit) => {
                    let (ptr, len) = self.strings.emit_slice(
                        self.obj_mod,
                        &mut self.builder,
                        self.env.ptr_ty,
                        lit,
                    )?;
                    self.call_rt(self.env.rt.print_str, &[ptr, len]);
                }
                PirPrintPart::Expr(expr, ty) => {
                    let (val, actual) = self.lower_expr(expr)?;
                    let eff = if matches!(ty, Ty::Unknown) {
                        &actual
                    } else {
                        ty
                    };
                    let val = self.coerce_value(val, &actual, eff);
                    match eff {
                        Ty::Float => {
                            self.call_rt(self.env.rt.print_f64, &[val]);
                        }
                        Ty::Bool => {
                            self.call_rt(self.env.rt.print_bool, &[val]);
                        }
                        Ty::Text => {
                            self.call_rt(self.env.rt.print_text, &[val]);
                        }
                        _ => {
                            self.call_rt(self.env.rt.print_i64, &[val]);
                        }
                    }
                }
            }
        }
        self.call_rt(self.env.rt.print_newline, &[]);
        Ok(())
    }

    fn lower_assign(&mut self, name: &str, op: AssignOp, value: &PirExpr) -> Result<(), String> {
        let Some(&var) = self.vars.get(name) else {
            return Err(prpl_diag::error_text!(clif_lower_unsupported_assign).to_owned());
        };
        let (rhs, rhs_ty) = self.lower_expr(value)?;
        let cur_ty = self
            .var_tys
            .get(name)
            .cloned()
            .unwrap_or_else(|| rhs_ty.clone());
        let cur = self.builder.use_var(var);
        let rhs = self.coerce_value(rhs, &rhs_ty, &cur_ty);
        let next = self.apply_assign_op(op, cur, rhs, &cur_ty);
        self.builder.def_var(var, next);
        Ok(())
    }

    fn lower_assign_target(
        &mut self,
        target: &PirExpr,
        op: AssignOp,
        value: &PirExpr,
    ) -> Result<(), String> {
        let (rhs, rhs_ty) = self.lower_expr(value)?;
        match target {
            PirExpr::Index {
                base, index, ty, ..
            } => {
                let (base_val, base_ty) = self.lower_expr(base)?;
                if let (Ty::Record(rec_name), PirExpr::Text(field)) = (&base_ty, index.as_ref()) {
                    let (slot, field_ty) = self.lookup_record_slot(rec_name, field, ty)?;
                    self.assign_record_slot(base_val, slot, &field_ty, op, rhs, &rhs_ty);
                    return Ok(());
                }
                let (idx_val, _) = self.lower_expr(index)?;
                let norm_idx = self.normalize_list_index(base_val, idx_val);
                let eff_ty = if matches!(ty, Ty::Unknown) {
                    &rhs_ty
                } else {
                    ty
                };
                let rhs = self.coerce_value(rhs, &rhs_ty, eff_ty);
                let next = if op == AssignOp::Set {
                    rhs
                } else {
                    let raw = self.call_rt(self.env.rt.list_get, &[base_val, norm_idx])[0];
                    let cur = self.unpack_from_i64(raw, eff_ty);
                    self.apply_assign_op(op, cur, rhs, eff_ty)
                };
                let packed = self.pack_to_i64(next, eff_ty);
                self.call_rt(self.env.rt.list_set, &[base_val, norm_idx, packed]);
                Ok(())
            }
            PirExpr::Field {
                base,
                record_name,
                field,
                ty,
            } => {
                let (slot, field_ty) = self.lookup_record_slot(record_name, field, ty)?;
                let base_var = self.var_for(base, &Ty::Record(record_name.clone()));
                let rec_ptr = self.builder.use_var(base_var);
                self.assign_record_slot(rec_ptr, slot, &field_ty, op, rhs, &rhs_ty);
                Ok(())
            }
            PirExpr::FieldExpr {
                base, field, ty, ..
            } => {
                let (rec_ptr, base_ty) = self.lower_expr(base)?;
                let Ty::Record(rec_name) = base_ty else {
                    return Err(prpl_diag::error_text!(clif_field_assign_non_record).to_owned());
                };
                let (slot, field_ty) = self.lookup_record_slot(&rec_name, field, ty)?;
                self.assign_record_slot(rec_ptr, slot, &field_ty, op, rhs, &rhs_ty);
                Ok(())
            }
            _ => Err(prpl_diag::error_text!(clif_lower_unsupported_assign).to_owned()),
        }
    }

    fn assign_record_slot(
        &mut self,
        rec_ptr: Value,
        slot: i64,
        field_ty: &Ty,
        op: AssignOp,
        rhs: Value,
        rhs_ty: &Ty,
    ) {
        let slot_val = self.builder.ins().iconst(types::I64, slot);
        let rhs = self.coerce_value(rhs, rhs_ty, field_ty);
        let next = if op == AssignOp::Set {
            rhs
        } else {
            let raw = self.call_rt(self.env.rt.rec_get, &[rec_ptr, slot_val])[0];
            let cur = self.unpack_from_i64(raw, field_ty);
            self.apply_assign_op(op, cur, rhs, field_ty)
        };
        let packed = self.pack_to_i64(next, field_ty);
        self.call_rt(self.env.rt.rec_set, &[rec_ptr, slot_val, packed]);
    }

    pub(crate) fn lookup_record_slot(
        &self,
        record_name: &str,
        field: &str,
        fallback_ty: &Ty,
    ) -> Result<(i64, Ty), String> {
        if let Some((slot, ty)) = self
            .env
            .record_slots
            .get(&(record_name.to_owned(), field.to_owned()))
        {
            return Ok((*slot, ty.clone()));
        }
        Err(format!(
            prpl_diag::error_text!(clif_unknown_record_field),
            field, record_name, fallback_ty
        ))
    }

    pub(crate) fn apply_assign_op(
        &mut self,
        op: AssignOp,
        cur: Value,
        rhs: Value,
        ty: &Ty,
    ) -> Value {
        if op == AssignOp::Set {
            return rhs;
        }
        if matches!(ty, Ty::Float) {
            return match op {
                AssignOp::Add => self.builder.ins().fadd(cur, rhs),
                AssignOp::Sub => self.builder.ins().fsub(cur, rhs),
                AssignOp::Mul => self.builder.ins().fmul(cur, rhs),
                AssignOp::Div => self.builder.ins().fdiv(cur, rhs),
                AssignOp::Set => rhs,
            };
        }
        if matches!(ty, Ty::Text) && op == AssignOp::Add {
            return self.call_rt(self.env.rt.text_concat, &[cur, rhs])[0];
        }
        match op {
            AssignOp::Add => self.emit_checked_add(cur, rhs),
            AssignOp::Sub => self.emit_checked_sub(cur, rhs),
            AssignOp::Mul => self.emit_checked_mul(cur, rhs),
            AssignOp::Div => self.emit_checked_div(cur, rhs),
            AssignOp::Set => rhs,
        }
    }

    fn lower_if(
        &mut self,
        cond: &PirExpr,
        then_body: &[PirStmt],
        else_body: &[PirStmt],
    ) -> Result<bool, String> {
        let (cv, _) = self.lower_expr(cond)?;
        let then_blk = self.builder.create_block();
        let else_blk = self.builder.create_block();
        let merge_blk = self.builder.create_block();
        self.builder.ins().brif(cv, then_blk, &[], else_blk, &[]);

        self.builder.switch_to_block(then_blk);
        self.builder.seal_block(then_blk);
        let then_term = self.lower_stmts(then_body)?;
        if !then_term {
            self.builder.ins().jump(merge_blk, &[]);
        }

        self.builder.switch_to_block(else_blk);
        self.builder.seal_block(else_blk);
        let else_term = self.lower_stmts(else_body)?;
        if !else_term {
            self.builder.ins().jump(merge_blk, &[]);
        }

        if then_term && else_term {
            self.builder.seal_block(merge_blk);
            return Ok(true);
        }
        self.builder.switch_to_block(merge_blk);
        self.builder.seal_block(merge_blk);
        Ok(false)
    }

    fn lower_for_range(
        &mut self,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        body: &[PirStmt],
    ) -> Result<bool, String> {
        let (s_val, _) = self.lower_expr(start)?;
        let (e_val, _) = self.lower_expr(end)?;
        let iv = self.var_for(var, &Ty::Int);
        self.builder.def_var(iv, s_val);

        let hdr = self.builder.create_block();
        let bblk = self.builder.create_block();
        let step_blk = self.builder.create_block();
        let exit = self.builder.create_block();
        self.builder.ins().jump(hdr, &[]);

        self.builder.switch_to_block(hdr);
        let cur = self.builder.use_var(iv);
        let cmp = if inclusive {
            IntCC::SignedLessThanOrEqual
        } else {
            IntCC::SignedLessThan
        };
        let cond = self.builder.ins().icmp(cmp, cur, e_val);
        self.builder.ins().brif(cond, bblk, &[], exit, &[]);

        self.builder.switch_to_block(bblk);
        self.builder.seal_block(bblk);
        self.loop_stack.push((step_blk, exit));
        let body_term = self.lower_stmts(body)?;
        self.loop_stack.pop();
        if !body_term {
            self.builder.ins().jump(step_blk, &[]);
        }

        self.builder.switch_to_block(step_blk);
        self.builder.seal_block(step_blk);
        let cur2 = self.builder.use_var(iv);
        if inclusive {
            let advance = self.builder.create_block();
            let more = self.builder.ins().icmp(IntCC::SignedLessThan, cur2, e_val);
            self.builder.ins().brif(more, advance, &[], exit, &[]);
            self.builder.switch_to_block(advance);
            self.builder.seal_block(advance);
        }
        let one = self.builder.ins().iconst(types::I64, 1);
        let next = self.builder.ins().iadd(cur2, one);
        self.builder.def_var(iv, next);
        self.builder.ins().jump(hdr, &[]);

        self.builder.seal_block(hdr);
        self.builder.switch_to_block(exit);
        self.builder.seal_block(exit);
        Ok(false)
    }

    fn lower_while(&mut self, cond: &PirExpr, body: &[PirStmt]) -> Result<bool, String> {
        let hdr = self.builder.create_block();
        let bblk = self.builder.create_block();
        let exit = self.builder.create_block();
        self.builder.ins().jump(hdr, &[]);

        self.builder.switch_to_block(hdr);
        let (cv, _) = self.lower_expr(cond)?;
        self.builder.ins().brif(cv, bblk, &[], exit, &[]);

        self.builder.switch_to_block(bblk);
        self.builder.seal_block(bblk);
        self.loop_stack.push((hdr, exit));
        let body_term = self.lower_stmts(body)?;
        self.loop_stack.pop();
        if !body_term {
            self.builder.ins().jump(hdr, &[]);
        }

        self.builder.seal_block(hdr);
        self.builder.switch_to_block(exit);
        self.builder.seal_block(exit);
        Ok(false)
    }

    pub(crate) fn coerce_value(&mut self, val: Value, from: &Ty, to: &Ty) -> Value {
        if matches!(from, Ty::Int) && matches!(to, Ty::Float) {
            return self.builder.ins().fcvt_from_sint(types::F64, val);
        }
        if matches!(from, Ty::Float) && matches!(to, Ty::Int) {
            return self.builder.ins().fcvt_to_sint(types::I64, val);
        }
        val
    }

    pub(crate) fn emit_checked_add(&mut self, l: Value, r: Value) -> Value {
        let (sum, ov) = self.builder.ins().sadd_overflow(l, r);
        self.builder.ins().trapnz(ov, TrapCode::INTEGER_OVERFLOW);
        sum
    }

    pub(crate) fn emit_checked_sub(&mut self, l: Value, r: Value) -> Value {
        let (diff, ov) = self.builder.ins().ssub_overflow(l, r);
        self.builder.ins().trapnz(ov, TrapCode::INTEGER_OVERFLOW);
        diff
    }

    pub(crate) fn emit_checked_mul(&mut self, l: Value, r: Value) -> Value {
        let (prod, ov) = self.builder.ins().smul_overflow(l, r);
        self.builder.ins().trapnz(ov, TrapCode::INTEGER_OVERFLOW);
        prod
    }

    pub(crate) fn emit_div_guards(&mut self, l: Value, r: Value) {
        let z = self.builder.ins().iconst(types::I64, 0);
        let dz = self.builder.ins().icmp(IntCC::Equal, r, z);
        self.builder
            .ins()
            .trapnz(dz, TrapCode::INTEGER_DIVISION_BY_ZERO);
        let min_i = self.builder.ins().iconst(types::I64, i64::MIN);
        let neg1 = self.builder.ins().iconst(types::I64, -1);
        let is_min = self.builder.ins().icmp(IntCC::Equal, l, min_i);
        let is_neg1 = self.builder.ins().icmp(IntCC::Equal, r, neg1);
        let ov = self.builder.ins().band(is_min, is_neg1);
        self.builder.ins().trapnz(ov, TrapCode::INTEGER_OVERFLOW);
    }

    pub(crate) fn emit_checked_div(&mut self, l: Value, r: Value) -> Value {
        self.emit_div_guards(l, r);
        self.builder.ins().sdiv(l, r)
    }

    pub(crate) fn normalize_list_index(&mut self, list_ptr: Value, idx: Value) -> Value {
        let zero = self.builder.ins().iconst(types::I64, 0);
        let is_neg = self.builder.ins().icmp(IntCC::SignedLessThan, idx, zero);
        let neg_blk = self.builder.create_block();
        let merge_blk = self.builder.create_block();
        self.builder.append_block_param(merge_blk, types::I64);
        self.builder
            .ins()
            .brif(is_neg, neg_blk, &[], merge_blk, &[idx]);

        self.builder.switch_to_block(neg_blk);
        self.builder.seal_block(neg_blk);
        let len = self.call_rt(self.env.rt.list_len, &[list_ptr])[0];
        let adjusted = self.builder.ins().iadd(idx, len);
        self.builder.ins().jump(merge_blk, &[adjusted]);

        self.builder.switch_to_block(merge_blk);
        self.builder.seal_block(merge_blk);
        self.builder.block_params(merge_blk)[0]
    }

    pub(crate) fn emit_checked_rem(&mut self, l: Value, r: Value) -> Value {
        let z = self.builder.ins().iconst(types::I64, 0);
        let dz = self.builder.ins().icmp(IntCC::Equal, r, z);
        self.builder
            .ins()
            .trapnz(dz, TrapCode::INTEGER_DIVISION_BY_ZERO);
        let min_i = self.builder.ins().iconst(types::I64, i64::MIN);
        let neg1 = self.builder.ins().iconst(types::I64, -1);
        let is_min = self.builder.ins().icmp(IntCC::Equal, l, min_i);
        let is_neg1 = self.builder.ins().icmp(IntCC::Equal, r, neg1);
        let is_min_neg1 = self.builder.ins().band(is_min, is_neg1);

        let zero_blk = self.builder.create_block();
        let rem_blk = self.builder.create_block();
        let merge_blk = self.builder.create_block();
        self.builder.append_block_param(merge_blk, types::I64);
        self.builder
            .ins()
            .brif(is_min_neg1, zero_blk, &[], rem_blk, &[]);

        self.builder.switch_to_block(zero_blk);
        self.builder.seal_block(zero_blk);
        let zero_res = self.builder.ins().iconst(types::I64, 0);
        self.builder.ins().jump(merge_blk, &[zero_res]);

        self.builder.switch_to_block(rem_blk);
        self.builder.seal_block(rem_blk);
        let rem_res = self.builder.ins().srem(l, r);
        self.builder.ins().jump(merge_blk, &[rem_res]);

        self.builder.switch_to_block(merge_blk);
        self.builder.seal_block(merge_blk);
        self.builder.block_params(merge_blk)[0]
    }

    pub(crate) fn emit_fcmp(&mut self, cc: FloatCC, l: Value, r: Value) -> Value {
        let c = self.builder.ins().fcmp(cc, l, r);
        self.builder.ins().uextend(types::I64, c)
    }

    pub(crate) fn emit_icmp(&mut self, cc: IntCC, l: Value, r: Value) -> Value {
        let c = self.builder.ins().icmp(cc, l, r);
        self.builder.ins().uextend(types::I64, c)
    }
}

/// Lower a user-defined PRPL function into CLIF SSA.
pub(crate) fn lower_user_fn(
    obj_mod: &mut ObjectModule,
    strings: &mut StringPool,
    env: &LowerEnv<'_>,
    ctx: &mut cranelift_codegen::Context,
    fb_ctx: &mut FunctionBuilderContext,
    func: &PirFn,
) -> Result<(), String> {
    let mut builder = FunctionBuilder::new(&mut ctx.func, fb_ctx);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);

    let mut lowerer = NativeLowerer {
        obj_mod,
        strings,
        env,
        builder,
        vars: BTreeMap::new(),
        var_tys: BTreeMap::new(),
        loop_stack: Vec::new(),
        ret_ty: func.ret.clone(),
        next_var: 0,
    };
    let entry_params: Vec<Value> = lowerer.builder.block_params(entry).to_vec();
    for ((pname, pty), val) in func.params.iter().zip(entry_params) {
        let var = lowerer.var_for(pname, pty);
        lowerer.builder.def_var(var, val);
    }
    let terminated = lowerer.lower_stmts(&func.body)?;
    if !terminated {
        let cty = clif_type(&func.ret, env.ptr_ty);
        let zero = lowerer.zero_value(cty);
        lowerer.builder.ins().return_(&[zero]);
    }
    lowerer.builder.finalize();
    Ok(())
}

/// Lower the C ABI `int main(int argc, char **argv)` entry shim.
pub(crate) fn lower_c_main(
    obj_mod: &mut ObjectModule,
    strings: &mut StringPool,
    env: &LowerEnv<'_>,
    ctx: &mut cranelift_codegen::Context,
    fb_ctx: &mut FunctionBuilderContext,
    module: &PirModule,
) -> Result<(), String> {
    let mut builder = FunctionBuilder::new(&mut ctx.func, fb_ctx);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);

    let arg_count = builder.block_params(entry)[0];
    let arg_values = builder.block_params(entry)[1];

    let mut lowerer = NativeLowerer {
        obj_mod,
        strings,
        env,
        builder,
        vars: BTreeMap::new(),
        var_tys: BTreeMap::new(),
        loop_stack: Vec::new(),
        ret_ty: Ty::Int,
        next_var: 0,
    };
    let terminated = lowerer.lower_stmts(&module.main_stmts)?;
    if !terminated {
        let rc = emit_prpl_main_call(&mut lowerer, module, arg_count, arg_values);
        lowerer.builder.ins().return_(&[rc]);
    }
    lowerer.builder.finalize();
    Ok(())
}

fn emit_prpl_main_call(
    lowerer: &mut NativeLowerer<'_, '_>,
    module: &PirModule,
    arg_count: Value,
    arg_values: Value,
) -> Value {
    let Some(main_fn) = module.functions.iter().find(|f| f.name == "main") else {
        return lowerer.builder.ins().iconst(types::I32, 0);
    };
    let Some(&fid) = lowerer.env.func_ids.get("main") else {
        return lowerer.builder.ins().iconst(types::I32, 0);
    };
    let call_args = if main_fn.params.len() == 1 {
        let args_list = lowerer.call_rt(lowerer.env.rt.args_init, &[arg_count, arg_values])[0];
        vec![args_list]
    } else {
        Vec::new()
    };
    let fref = lowerer
        .obj_mod
        .declare_func_in_func(fid, lowerer.builder.func);
    let call = lowerer.builder.ins().call(fref, &call_args);
    if matches!(main_fn.ret, Ty::Int) {
        let ret = lowerer.builder.inst_results(call)[0];
        lowerer.builder.ins().ireduce(types::I32, ret)
    } else {
        lowerer.builder.ins().iconst(types::I32, 0)
    }
}
