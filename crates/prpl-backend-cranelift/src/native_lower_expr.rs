//! Expression, builtin, and `std/*` method lowering into Cranelift CLIF SSA.

use crate::native_abi::clif_type;
use crate::native_consts::NativeConst;
use crate::native_lower::NativeLowerer;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{InstBuilder, TrapCode, Value, types};
use cranelift_module::Module;
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirPrintPart, PirRecordField};
use prpl_syntax::ast::{BinOp, UnaryOp};

impl NativeLowerer<'_, '_> {
    pub(crate) fn lower_expr(&mut self, expr: &PirExpr) -> Result<(Value, Ty), String> {
        match expr {
            PirExpr::Int(n) => Ok((self.builder.ins().iconst(types::I64, *n), Ty::Int)),
            PirExpr::Float(f) => Ok((self.builder.ins().f64const(*f), Ty::Float)),
            PirExpr::Bool(b) => Ok((
                self.builder.ins().iconst(types::I64, i64::from(*b)),
                Ty::Bool,
            )),
            PirExpr::Text(s) => self.lower_text_lit(s),
            PirExpr::Format(parts) => self.lower_format(parts),
            PirExpr::Var(name, ty) => self.lower_var(name, ty),
            PirExpr::Unary { op, expr, .. } => self.lower_unary(*op, expr),
            PirExpr::Binary {
                op,
                left,
                right,
                ty,
                ..
            } => self.lower_binary(*op, left, right, ty),
            PirExpr::Ternary {
                cond,
                then_expr,
                else_expr,
                ty,
            } => self.lower_ternary(cond, then_expr, else_expr, ty),
            _ => self.lower_call_or_aggregate(expr),
        }
    }

    fn lower_call_or_aggregate(&mut self, expr: &PirExpr) -> Result<(Value, Ty), String> {
        match expr {
            PirExpr::Call {
                callee,
                args,
                ret_ty,
                ..
            } => self.lower_call(callee, args, ret_ty),
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ret_ty,
                ..
            } => self.lower_method_call(receiver, method, args, ret_ty),
            PirExpr::List { items, elem_ty } => self.lower_list_lit(items, elem_ty),
            PirExpr::ListLen(name) => Ok(self.lower_list_len(name)),
            PirExpr::Index {
                base, index, ty, ..
            } => self.lower_index(base, index, ty),
            PirExpr::RecordLit { fields, ty } => self.lower_record_lit(fields, ty),
            PirExpr::Field {
                base,
                record_name,
                field,
                ty,
            } => self.lower_field(base, record_name, field, ty),
            PirExpr::FieldExpr {
                base, field, ty, ..
            } => self.lower_field_expr(base, field, ty),
            _ => Err(prpl_diag::error_text!(clif_lower_unsupported_expr).to_owned()),
        }
    }

    fn lower_text_lit(&mut self, s: &str) -> Result<(Value, Ty), String> {
        let (ptr, len) =
            self.strings
                .emit_slice(self.obj_mod, &mut self.builder, self.env.ptr_ty, s)?;
        let txt = self.call_rt(self.env.rt.text_new, &[ptr, len])[0];
        Ok((txt, Ty::Text))
    }

    fn lower_format(&mut self, parts: &[PirPrintPart]) -> Result<(Value, Ty), String> {
        let mut acc: Option<Value> = None;
        for part in parts {
            let piece = match part {
                PirPrintPart::Lit(s) => self.lower_text_lit(s)?.0,
                PirPrintPart::Expr(expr, ty) => {
                    let (val, actual) = self.lower_expr(expr)?;
                    let eff = if matches!(ty, Ty::Unknown) {
                        &actual
                    } else {
                        ty
                    };
                    let val = self.coerce_value(val, &actual, eff);
                    match eff {
                        Ty::Text => val,
                        Ty::Float => self.call_rt(self.env.rt.text_from_f64, &[val])[0],
                        Ty::Bool => self.call_rt(self.env.rt.text_from_bool, &[val])[0],
                        _ => self.call_rt(self.env.rt.text_from_i64, &[val])[0],
                    }
                }
            };
            acc = Some(match acc {
                None => piece,
                Some(prev) => self.call_rt(self.env.rt.text_concat, &[prev, piece])[0],
            });
        }
        let result = match acc {
            Some(v) => v,
            None => self.lower_text_lit("")?.0,
        };
        Ok((result, Ty::Text))
    }

    fn lower_var(&mut self, name: &str, ty: &Ty) -> Result<(Value, Ty), String> {
        if let Some(&var) = self.vars.get(name) {
            let eff_ty = self
                .var_tys
                .get(name)
                .cloned()
                .unwrap_or_else(|| ty.clone());
            return Ok((self.builder.use_var(var), eff_ty));
        }
        if let Some(mc) = self.env.module_consts.get(name) {
            return match mc {
                NativeConst::Int(n) => Ok((self.builder.ins().iconst(types::I64, *n), Ty::Int)),
                NativeConst::Float(f) => Ok((self.builder.ins().f64const(*f), Ty::Float)),
                NativeConst::Bool(b) => Ok((
                    self.builder.ins().iconst(types::I64, i64::from(*b)),
                    Ty::Bool,
                )),
                NativeConst::Text(s) => self.lower_text_lit(s),
            };
        }
        Err(prpl_diag::error_text!(clif_lower_unsupported_expr).to_owned())
    }

    fn lower_unary(&mut self, op: UnaryOp, expr: &PirExpr) -> Result<(Value, Ty), String> {
        let (inner, ty) = self.lower_expr(expr)?;
        match op {
            UnaryOp::Neg => {
                if matches!(ty, Ty::Float) {
                    Ok((self.builder.ins().fneg(inner), Ty::Float))
                } else {
                    let zero = self.builder.ins().iconst(types::I64, 0);
                    Ok((self.emit_checked_sub(zero, inner), Ty::Int))
                }
            }
            UnaryOp::Complement => Ok((self.builder.ins().bnot(inner), Ty::Int)),
            UnaryOp::Not => {
                let zero = self.builder.ins().iconst(types::I64, 0);
                let is_z = self.builder.ins().icmp(IntCC::Equal, inner, zero);
                Ok((self.builder.ins().uextend(types::I64, is_z), Ty::Bool))
            }
        }
    }

    fn lower_binary(
        &mut self,
        op: BinOp,
        left: &PirExpr,
        right: &PirExpr,
        hint_ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        if matches!(op, BinOp::And | BinOp::Or) {
            return self.lower_short_circuit(op == BinOp::And, left, right);
        }
        let (l, lty) = self.lower_expr(left)?;
        let (r, rty) = self.lower_expr(right)?;
        if matches!(lty, Ty::Text) || matches!(rty, Ty::Text) {
            return self.lower_text_binary(op, l, r);
        }
        if matches!(lty, Ty::Float) || matches!(rty, Ty::Float) {
            let lf = self.coerce_value(l, &lty, &Ty::Float);
            let rf = self.coerce_value(r, &rty, &Ty::Float);
            return self.lower_float_binary(op, lf, rf);
        }
        let val = self.lower_int_binary(op, l, r);
        let res_ty = if is_cmp_op(op) {
            Ty::Bool
        } else if matches!(hint_ty, Ty::Unknown) {
            Ty::Int
        } else {
            hint_ty.clone()
        };
        Ok((val, res_ty))
    }

    fn lower_short_circuit(
        &mut self,
        is_and: bool,
        left: &PirExpr,
        right: &PirExpr,
    ) -> Result<(Value, Ty), String> {
        let (lv, _) = self.lower_expr(left)?;
        let rhs_blk = self.builder.create_block();
        let short_blk = self.builder.create_block();
        let merge_blk = self.builder.create_block();
        self.builder.append_block_param(merge_blk, types::I64);

        if is_and {
            self.builder.ins().brif(lv, rhs_blk, &[], short_blk, &[]);
        } else {
            self.builder.ins().brif(lv, short_blk, &[], rhs_blk, &[]);
        }

        self.builder.switch_to_block(short_blk);
        self.builder.seal_block(short_blk);
        let short_val = self.builder.ins().iconst(types::I64, i64::from(!is_and));
        self.builder.ins().jump(merge_blk, &[short_val]);

        self.builder.switch_to_block(rhs_blk);
        self.builder.seal_block(rhs_blk);
        let (rv, _) = self.lower_expr(right)?;
        let z = self.builder.ins().iconst(types::I64, 0);
        let rb = self.emit_icmp(IntCC::NotEqual, rv, z);
        self.builder.ins().jump(merge_blk, &[rb]);

        self.builder.switch_to_block(merge_blk);
        self.builder.seal_block(merge_blk);
        Ok((self.builder.block_params(merge_blk)[0], Ty::Bool))
    }

    fn lower_text_binary(&mut self, op: BinOp, l: Value, r: Value) -> Result<(Value, Ty), String> {
        match op {
            BinOp::Add => Ok((self.call_rt(self.env.rt.text_concat, &[l, r])[0], Ty::Text)),
            BinOp::Eq => Ok((self.call_rt(self.env.rt.text_eq, &[l, r])[0], Ty::Bool)),
            BinOp::Ne => {
                let eq = self.call_rt(self.env.rt.text_eq, &[l, r])[0];
                let z = self.builder.ins().iconst(types::I64, 0);
                Ok((self.emit_icmp(IntCC::Equal, eq, z), Ty::Bool))
            }
            _ => Err(format!(
                prpl_diag::error_text!(clif_unsupported_text_binop),
                op
            )),
        }
    }

    fn lower_float_binary(&mut self, op: BinOp, l: Value, r: Value) -> Result<(Value, Ty), String> {
        match op {
            BinOp::Add => Ok((self.builder.ins().fadd(l, r), Ty::Float)),
            BinOp::Sub => Ok((self.builder.ins().fsub(l, r), Ty::Float)),
            BinOp::Mul => Ok((self.builder.ins().fmul(l, r), Ty::Float)),
            BinOp::Div => Ok((self.builder.ins().fdiv(l, r), Ty::Float)),
            BinOp::Rem => {
                let zero = self.builder.ins().f64const(0.0);
                let is_zero = self.builder.ins().fcmp(FloatCC::Equal, r, zero);
                self.builder
                    .ins()
                    .trapnz(is_zero, TrapCode::INTEGER_DIVISION_BY_ZERO);
                Ok((self.call_rt(self.env.rt.fmod_f64, &[l, r])[0], Ty::Float))
            }
            BinOp::Pow => Ok((self.call_rt(self.env.rt.pow_f64, &[l, r])[0], Ty::Float)),
            BinOp::Eq => Ok((self.emit_fcmp(FloatCC::Equal, l, r), Ty::Bool)),
            BinOp::Ne => Ok((self.emit_fcmp(FloatCC::NotEqual, l, r), Ty::Bool)),
            BinOp::Lt => Ok((self.emit_fcmp(FloatCC::LessThan, l, r), Ty::Bool)),
            BinOp::Le => Ok((self.emit_fcmp(FloatCC::LessThanOrEqual, l, r), Ty::Bool)),
            BinOp::Gt => Ok((self.emit_fcmp(FloatCC::GreaterThan, l, r), Ty::Bool)),
            BinOp::Ge => Ok((self.emit_fcmp(FloatCC::GreaterThanOrEqual, l, r), Ty::Bool)),
            BinOp::And | BinOp::Or | BinOp::Bit(_) => {
                Err(prpl_diag::error_text!(clif_lower_unsupported_expr).to_owned())
            }
        }
    }

    fn lower_int_binary(&mut self, op: BinOp, l: Value, r: Value) -> Value {
        match op {
            BinOp::Bit(bit) => self.lower_bit_op(bit, l, r),
            BinOp::Add => self.emit_checked_add(l, r),
            BinOp::Sub => self.emit_checked_sub(l, r),
            BinOp::Mul => self.emit_checked_mul(l, r),
            BinOp::Div => self.emit_checked_div(l, r),
            BinOp::Rem => self.emit_checked_rem(l, r),
            BinOp::Pow => self.call_rt(self.env.rt.pow_i64, &[l, r])[0],
            BinOp::Eq => self.emit_icmp(IntCC::Equal, l, r),
            BinOp::Ne => self.emit_icmp(IntCC::NotEqual, l, r),
            BinOp::Lt => self.emit_icmp(IntCC::SignedLessThan, l, r),
            BinOp::Le => self.emit_icmp(IntCC::SignedLessThanOrEqual, l, r),
            BinOp::Gt => self.emit_icmp(IntCC::SignedGreaterThan, l, r),
            BinOp::Ge => self.emit_icmp(IntCC::SignedGreaterThanOrEqual, l, r),
            BinOp::And | BinOp::Or => l,
        }
    }

    fn lower_bit_op(&mut self, bit: prpl_syntax::bitwise::BitOp, l: Value, r: Value) -> Value {
        use prpl_syntax::bitwise::BitOp;
        if bit.is_shift() {
            let bad = self
                .builder
                .ins()
                .icmp_imm(IntCC::UnsignedGreaterThan, r, bit.limit());
            self.builder.ins().trapnz(bad, TrapCode::INTEGER_OVERFLOW);
        }
        match bit {
            BitOp::And => self.builder.ins().band(l, r),
            BitOp::Or => self.builder.ins().bor(l, r),
            BitOp::Xor => self.builder.ins().bxor(l, r),
            BitOp::Shl | BitOp::LimitedLeft(_) => self.builder.ins().ishl(l, r),
            BitOp::Shr | BitOp::LimitedRight(_) => self.builder.ins().sshr(l, r),
            BitOp::Ushr | BitOp::LimitedLogical(_) => self.builder.ins().ushr(l, r),
        }
    }

    fn lower_ternary(
        &mut self,
        cond: &PirExpr,
        then_expr: &PirExpr,
        else_expr: &PirExpr,
        ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        let (cv, _) = self.lower_expr(cond)?;
        let then_blk = self.builder.create_block();
        let else_blk = self.builder.create_block();
        let merge_blk = self.builder.create_block();
        let res_cty = clif_type(ty, self.env.ptr_ty);
        self.builder.append_block_param(merge_blk, res_cty);
        self.builder.ins().brif(cv, then_blk, &[], else_blk, &[]);

        self.builder.switch_to_block(then_blk);
        self.builder.seal_block(then_blk);
        let (tv, tty) = self.lower_expr(then_expr)?;
        let tv = self.coerce_value(tv, &tty, ty);
        self.builder.ins().jump(merge_blk, &[tv]);

        self.builder.switch_to_block(else_blk);
        self.builder.seal_block(else_blk);
        let (ev, ety) = self.lower_expr(else_expr)?;
        let ev = self.coerce_value(ev, &ety, ty);
        self.builder.ins().jump(merge_blk, &[ev]);

        self.builder.switch_to_block(merge_blk);
        self.builder.seal_block(merge_blk);
        let out_ty = if matches!(ty, Ty::Unknown) {
            tty
        } else {
            ty.clone()
        };
        Ok((self.builder.block_params(merge_blk)[0], out_ty))
    }

    fn lower_call(
        &mut self,
        callee: &str,
        args: &[PirExpr],
        ret_ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        if let Some(res) = self.try_lower_builtin(callee, args)? {
            return Ok(res);
        }
        let Some(&fid) = self.env.func_ids.get(callee) else {
            return Err(format!(
                prpl_diag::error_text!(clif_undeclared_function),
                callee
            ));
        };
        let (param_tys, fn_ret) = self
            .env
            .func_sigs
            .get(callee)
            .cloned()
            .unwrap_or_else(|| (Vec::new(), ret_ty.clone()));
        let mut vals = Vec::with_capacity(args.len());
        for (i, arg) in args.iter().enumerate() {
            let (v, vty) = self.lower_expr(arg)?;
            let coerced = param_tys
                .get(i)
                .map_or(v, |pty| self.coerce_value(v, &vty, pty));
            vals.push(coerced);
        }
        let fref = self.obj_mod.declare_func_in_func(fid, self.builder.func);
        let call = self.builder.ins().call(fref, &vals);
        Ok((self.builder.inst_results(call)[0], fn_ret))
    }

    fn try_lower_builtin(
        &mut self,
        callee: &str,
        args: &[PirExpr],
    ) -> Result<Option<(Value, Ty)>, String> {
        match (callee, args) {
            ("len", [arg]) => Ok(Some(self.lower_builtin_len(arg)?)),
            ("abs", [arg]) => Ok(Some(self.lower_builtin_abs(arg)?)),
            ("min" | "max", [lhs, rhs]) => Ok(Some(self.lower_builtin_minmax(
                callee == "min",
                lhs,
                rhs,
            )?)),
            ("int", [arg]) => {
                let (v, ty) = self.lower_expr(arg)?;
                Ok(Some((self.coerce_value(v, &ty, &Ty::Int), Ty::Int)))
            }
            ("float", [arg]) => {
                let (v, ty) = self.lower_expr(arg)?;
                Ok(Some((self.coerce_value(v, &ty, &Ty::Float), Ty::Float)))
            }
            ("text", [arg]) => Ok(Some(self.lower_builtin_text(arg)?)),
            ("sqrt", [arg]) => {
                let (v, ty) = self.lower_expr(arg)?;
                let vf = self.coerce_value(v, &ty, &Ty::Float);
                Ok(Some((
                    self.call_rt(self.env.rt.math_sqrt, &[vf])[0],
                    Ty::Float,
                )))
            }
            _ => Ok(None),
        }
    }

    fn lower_builtin_len(&mut self, arg: &PirExpr) -> Result<(Value, Ty), String> {
        let (v, ty) = self.lower_expr(arg)?;
        let fid = if matches!(ty, Ty::Text) {
            self.env.rt.text_len
        } else {
            self.env.rt.list_len
        };
        Ok((self.call_rt(fid, &[v])[0], Ty::Int))
    }

    fn lower_builtin_abs(&mut self, arg: &PirExpr) -> Result<(Value, Ty), String> {
        let (v, ty) = self.lower_expr(arg)?;
        if matches!(ty, Ty::Float) {
            Ok((self.call_rt(self.env.rt.math_abs_f64, &[v])[0], Ty::Float))
        } else {
            Ok((self.builder.ins().iabs(v), Ty::Int))
        }
    }

    fn lower_builtin_minmax(
        &mut self,
        is_min: bool,
        lhs: &PirExpr,
        rhs: &PirExpr,
    ) -> Result<(Value, Ty), String> {
        let (a, aty) = self.lower_expr(lhs)?;
        let (b, bty) = self.lower_expr(rhs)?;
        if matches!(aty, Ty::Float) || matches!(bty, Ty::Float) {
            let af = self.coerce_value(a, &aty, &Ty::Float);
            let bf = self.coerce_value(b, &bty, &Ty::Float);
            let out = if is_min {
                self.builder.ins().fmin(af, bf)
            } else {
                self.builder.ins().fmax(af, bf)
            };
            return Ok((out, Ty::Float));
        }
        let cc = if is_min {
            IntCC::SignedLessThan
        } else {
            IntCC::SignedGreaterThan
        };
        let cond = self.builder.ins().icmp(cc, a, b);
        Ok((self.builder.ins().select(cond, a, b), Ty::Int))
    }

    fn lower_builtin_text(&mut self, arg: &PirExpr) -> Result<(Value, Ty), String> {
        let (v, ty) = self.lower_expr(arg)?;
        let out = match ty {
            Ty::Text => v,
            Ty::Float => self.call_rt(self.env.rt.text_from_f64, &[v])[0],
            Ty::Bool => self.call_rt(self.env.rt.text_from_bool, &[v])[0],
            _ => self.call_rt(self.env.rt.text_from_i64, &[v])[0],
        };
        Ok((out, Ty::Text))
    }

    fn lower_method_call(
        &mut self,
        receiver: &PirExpr,
        method: &str,
        args: &[PirExpr],
        ret_ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        if let PirExpr::Var(name, _) = receiver {
            match name.as_str() {
                "bits" => return self.lower_bits_method(method, args),
                "text" => return self.lower_text_method(method, args),
                "math" => return self.lower_math_method(method, args),
                _ => {}
            }
        }
        let (recv, recv_ty) = self.lower_expr(receiver)?;
        match method {
            "len" => {
                let fid = if matches!(recv_ty, Ty::Text) {
                    self.env.rt.text_len
                } else {
                    self.env.rt.list_len
                };
                Ok((self.call_rt(fid, &[recv])[0], Ty::Int))
            }
            "push" if args.len() == 1 => {
                let (v, vty) = self.lower_expr(&args[0])?;
                let packed = self.pack_to_i64(v, &vty);
                self.call_rt(self.env.rt.list_push, &[recv, packed]);
                Ok((self.builder.ins().iconst(types::I64, 0), ret_ty.clone()))
            }
            _ => Err(format!(
                prpl_diag::error_text!(clif_lower_unsupported_method),
                method
            )),
        }
    }

    fn lower_bits_method(&mut self, method: &str, args: &[PirExpr]) -> Result<(Value, Ty), String> {
        let a = self.lower_expr(&args[0])?.0;
        if args.len() == 1 {
            let res = match method {
                "not" => self.builder.ins().bnot(a),
                "popcount" => self.builder.ins().popcnt(a),
                "clz" => self.builder.ins().clz(a),
                "ctz" => self.builder.ins().ctz(a),
                _ => {
                    return Err(format!(
                        prpl_diag::error_text!(clif_unsupported_unary_bits),
                        method
                    ));
                }
            };
            return Ok((res, Ty::Int));
        }
        let b = self.lower_expr(&args[1])?.0;
        self.lower_bits_binary(method, a, b)
    }

    fn lower_bits_binary(
        &mut self,
        method: &str,
        a: Value,
        b: Value,
    ) -> Result<(Value, Ty), String> {
        let res = match method {
            "wrap_add" => self.builder.ins().iadd(a, b),
            "wrap_sub" => self.builder.ins().isub(a, b),
            "wrap_mul" => self.builder.ins().imul(a, b),
            "and" => self.builder.ins().band(a, b),
            "or" => self.builder.ins().bor(a, b),
            "xor" => self.builder.ins().bxor(a, b),
            "shl" => self.builder.ins().ishl(a, b),
            "shr" => self.builder.ins().ushr(a, b),
            "rotl" => self.builder.ins().rotl(a, b),
            "rotr" => self.builder.ins().rotr(a, b),
            _ => {
                return Err(format!(
                    prpl_diag::error_text!(clif_unsupported_binary_bits),
                    method
                ));
            }
        };
        Ok((res, Ty::Int))
    }

    fn lower_text_method(&mut self, method: &str, args: &[PirExpr]) -> Result<(Value, Ty), String> {
        match method {
            "byte_len" => {
                let s = self.lower_expr(&args[0])?.0;
                Ok((self.call_rt(self.env.rt.text_byte_len, &[s])[0], Ty::Int))
            }
            "byte_at" => {
                let s = self.lower_expr(&args[0])?.0;
                let idx = self.lower_expr(&args[1])?.0;
                Ok((
                    self.call_rt(self.env.rt.text_byte_at, &[s, idx])[0],
                    Ty::Int,
                ))
            }
            "slice" => {
                let s = self.lower_expr(&args[0])?.0;
                let lo = self.lower_expr(&args[1])?.0;
                let hi = self.lower_expr(&args[2])?.0;
                Ok((
                    self.call_rt(self.env.rt.text_slice, &[s, lo, hi])[0],
                    Ty::Text,
                ))
            }
            "len" => {
                let s = self.lower_expr(&args[0])?.0;
                Ok((self.call_rt(self.env.rt.text_len, &[s])[0], Ty::Int))
            }
            _ => Err(format!(
                prpl_diag::error_text!(clif_unsupported_text_method),
                method
            )),
        }
    }

    fn lower_math_method(&mut self, method: &str, args: &[PirExpr]) -> Result<(Value, Ty), String> {
        let (v, ty) = self.lower_expr(&args[0])?;
        let vf = self.coerce_value(v, &ty, &Ty::Float);
        let fid = match method {
            "sqrt" => self.env.rt.math_sqrt,
            "abs" => self.env.rt.math_abs_f64,
            "floor" => self.env.rt.math_floor,
            "ceil" => self.env.rt.math_ceil,
            "sin" => self.env.rt.math_sin,
            "cos" => self.env.rt.math_cos,
            _ => {
                return Err(format!(
                    prpl_diag::error_text!(clif_unsupported_math_method),
                    method
                ));
            }
        };
        Ok((self.call_rt(fid, &[vf])[0], Ty::Float))
    }

    fn lower_list_lit(
        &mut self,
        items: &[(bool, PirExpr)],
        elem_ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        let cap = i64::try_from(items.len().max(4)).unwrap_or(4);
        let cap_val = self.builder.ins().iconst(types::I64, cap);
        let list = self.call_rt(self.env.rt.list_new, &[cap_val])[0];
        let mut inferred = elem_ty.clone();
        for (_, item) in items {
            let (val, vty) = self.lower_expr(item)?;
            if matches!(inferred, Ty::Unknown) {
                inferred = vty.clone();
            }
            let coerced = self.coerce_value(val, &vty, &inferred);
            let packed = self.pack_to_i64(coerced, &inferred);
            self.call_rt(self.env.rt.list_push, &[list, packed]);
        }
        Ok((list, Ty::List(Box::new(inferred))))
    }

    fn lower_list_len(&mut self, name: &str) -> (Value, Ty) {
        let ty = self
            .var_tys
            .get(name)
            .cloned()
            .unwrap_or(Ty::List(Box::new(Ty::Int)));
        let var = self.var_for(name, &ty);
        let ptr = self.builder.use_var(var);
        let fid = if matches!(ty, Ty::Text) {
            self.env.rt.text_len
        } else {
            self.env.rt.list_len
        };
        (self.call_rt(fid, &[ptr])[0], Ty::Int)
    }

    fn lower_index(
        &mut self,
        base: &PirExpr,
        index: &PirExpr,
        ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        let (base_val, base_ty) = self.lower_expr(base)?;
        let (idx_val, _) = self.lower_expr(index)?;
        let elem_ty = match (&base_ty, ty) {
            (_, t) if !matches!(t, Ty::Unknown) => t.clone(),
            (Ty::List(inner), _) => (**inner).clone(),
            _ => Ty::Int,
        };
        let norm_idx = self.normalize_list_index(base_val, idx_val);
        let raw = self.call_rt(self.env.rt.list_get, &[base_val, norm_idx])[0];
        Ok((self.unpack_from_i64(raw, &elem_ty), elem_ty))
    }

    pub(crate) fn lower_record_lit(
        &mut self,
        fields: &[PirRecordField],
        ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        let Ty::Record(rec_name) = ty else {
            return Err(prpl_diag::error_text!(clif_record_lit_named).to_owned());
        };
        let count = self
            .env
            .record_counts
            .get(rec_name)
            .copied()
            .unwrap_or_else(|| i64::try_from(fields.len()).unwrap_or(0));
        let cnt_val = self.builder.ins().iconst(types::I64, count);
        let rec_ptr = self.call_rt(self.env.rt.rec_new, &[cnt_val])[0];
        for field in fields {
            if let PirRecordField::Field { name, value } = field {
                let (val, vty) = self.lower_expr(value)?;
                let (slot, field_ty) = self.lookup_record_slot(rec_name, name, &vty)?;
                let coerced = self.coerce_value(val, &vty, &field_ty);
                let packed = self.pack_to_i64(coerced, &field_ty);
                let slot_val = self.builder.ins().iconst(types::I64, slot);
                self.call_rt(self.env.rt.rec_set, &[rec_ptr, slot_val, packed]);
            }
        }
        Ok((rec_ptr, ty.clone()))
    }

    fn lower_field(
        &mut self,
        base: &str,
        record_name: &str,
        field: &str,
        ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        let (slot, field_ty) = self.lookup_record_slot(record_name, field, ty)?;
        let var = self.var_for(base, &Ty::Record(record_name.to_owned()));
        let rec_ptr = self.builder.use_var(var);
        let slot_val = self.builder.ins().iconst(types::I64, slot);
        let raw = self.call_rt(self.env.rt.rec_get, &[rec_ptr, slot_val])[0];
        Ok((self.unpack_from_i64(raw, &field_ty), field_ty))
    }

    fn lower_field_expr(
        &mut self,
        base: &PirExpr,
        field: &str,
        ty: &Ty,
    ) -> Result<(Value, Ty), String> {
        let (rec_ptr, base_ty) = self.lower_expr(base)?;
        let Ty::Record(rec_name) = base_ty else {
            return Err(format!(
                prpl_diag::error_text!(clif_field_read_non_record),
                field
            ));
        };
        let (slot, field_ty) = self.lookup_record_slot(&rec_name, field, ty)?;
        let slot_val = self.builder.ins().iconst(types::I64, slot);
        let raw = self.call_rt(self.env.rt.rec_get, &[rec_ptr, slot_val])[0];
        Ok((self.unpack_from_i64(raw, &field_ty), field_ty))
    }
}

const fn is_cmp_op(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
    )
}
