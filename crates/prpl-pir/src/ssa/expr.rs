//! PIR expression lowering into [`SsaBuilder`].

use super::builder::SsaBuilder;
use super::types::{BoundsFact, SsaInst, TaintTag, ValueId};
use crate::{PirExpr, PirIndexItem, PirOrAction, PirPrintPart, PirRecordField, PirWord};
use prpl_types::{Ty, WaitKind};

impl SsaBuilder {
    pub(super) fn lower_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::Word {
                format,
                operation,
                line,
            } => self.emit_word(*format, operation, *line),
            PirExpr::Int(n) => self.emit(
                Ty::Int,
                TaintTag::Clean,
                Some(BoundsFact {
                    min: Some(*n),
                    max: Some(*n),
                    non_zero: *n != 0,
                }),
                SsaInst::ConstInt(*n),
            ),
            PirExpr::Float(f) => {
                self.emit(Ty::Float, TaintTag::Clean, None, SsaInst::ConstFloat(*f))
            }
            PirExpr::Decimal(raw) => self.emit(
                Ty::Decimal,
                TaintTag::Clean,
                None,
                SsaInst::ConstDecimal(raw.clone()),
            ),
            PirExpr::Bool(b) => self.emit(Ty::Bool, TaintTag::Clean, None, SsaInst::ConstBool(*b)),
            PirExpr::Text(s) => self.emit(
                Ty::Text,
                TaintTag::Clean,
                None,
                SsaInst::ConstText(s.clone()),
            ),
            PirExpr::Null => self.emit_clean(Ty::Unknown, SsaInst::ConstNull),
            PirExpr::Var(n, ty) => self.emit(
                ty.clone(),
                TaintTag::Clean,
                None,
                SsaInst::LoadVar(n.clone()),
            ),
            PirExpr::ListLen(name) => self.emit(
                Ty::Int,
                TaintTag::Clean,
                Some(BoundsFact {
                    min: Some(0),
                    max: None,
                    non_zero: false,
                }),
                SsaInst::ListLen(name.clone()),
            ),
            other => self.lower_checked_expr(other),
        }
    }

    fn lower_checked_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::CheckContract {
                expr,
                guard,
                fallible,
                line,
            } => {
                let val = self.lower_expr(expr);
                self.emit_checked(
                    val,
                    SsaInst::CheckContract {
                        val,
                        guard: guard.clone(),
                        fallible: *fallible,
                        line: *line,
                    },
                )
            }
            PirExpr::CheckRecord { expr, ranges, line } => {
                let val = self.lower_expr(expr);
                self.emit_checked(
                    val,
                    SsaInst::CheckRecord {
                        val,
                        ranges: ranges.clone(),
                        line: *line,
                    },
                )
            }
            PirExpr::CheckRange {
                scalar,
                expr,
                lo,
                hi,
                message,
                line,
            } => {
                let val = self.lower_expr(expr);
                self.emit_checked(
                    val,
                    SsaInst::CheckRange {
                        scalar: *scalar,
                        val,
                        limits: (*lo, *hi, message.clone()),
                        line: *line,
                    },
                )
            }
            other => self.lower_compound_expr(other),
        }
    }

    fn emit_word(
        &mut self,
        format: prpl_syntax::bitwise::IntFormat,
        operand: &PirWord,
        line: usize,
    ) -> ValueId {
        let (operation, taint, ty) = self.lower_word(operand);
        self.emit(
            ty,
            taint,
            None,
            SsaInst::Word {
                format,
                operation,
                line,
            },
        )
    }

    fn lower_word(&mut self, operation: &PirWord) -> (PirWord<ValueId>, TaintTag, Ty) {
        let taint = |builder: &Self, id: ValueId| builder.arena.values[id.0 as usize].taint;
        match operation {
            PirWord::Magnitude(n) => (PirWord::Magnitude(*n), TaintTag::Clean, Ty::Unknown),
            PirWord::Wide(limbs, neg) => {
                (PirWord::Wide(*limbs, *neg), TaintTag::Clean, Ty::Unknown)
            }
            PirWord::Bind(expr) => {
                let value = self.lower_expr(expr);
                (PirWord::Bind(value), taint(self, value), Ty::Unknown)
            }
            PirWord::Unary(op, expr) => {
                let value = self.lower_expr(expr);
                (PirWord::Unary(*op, value), taint(self, value), Ty::Unknown)
            }
            PirWord::Binary(op, left, right) => {
                let a = self.lower_expr(left);
                let b = self.lower_expr(right);
                let tag = if taint(self, a) == TaintTag::Clean {
                    taint(self, b)
                } else {
                    TaintTag::Tainted
                };
                let ty = if op.is_comparison() {
                    Ty::Bool
                } else {
                    Ty::Unknown
                };
                (PirWord::Binary(*op, a, b), tag, ty)
            }
        }
    }

    fn lower_compound_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::Field {
                base,
                record_name,
                field,
                ty,
            } => self.emit_clean(
                ty.clone(),
                SsaInst::FieldLoad {
                    base: base.clone(),
                    record: record_name.clone(),
                    field: field.clone(),
                },
            ),
            PirExpr::Unary { op, expr, .. } => {
                let v = self.lower_expr(expr);
                let ty = self.arena.get(v).map_or(Ty::Int, |sv| sv.ty.clone());
                self.emit_clean(ty, SsaInst::Unary { op: *op, val: v })
            }
            PirExpr::Binary {
                op,
                left,
                right,
                ty,
                ..
            } => {
                let lhs = self.lower_expr(left);
                let rhs = self.lower_expr(right);
                self.emit_clean(ty.clone(), SsaInst::Binary { op: *op, lhs, rhs })
            }
            PirExpr::Call {
                callee,
                args,
                ret_ty,
                ..
            } => {
                let avals: Vec<ValueId> = args.iter().map(|a| self.lower_expr(a)).collect();
                let taint = if matches!(callee.as_str(), "read" | "env") {
                    TaintTag::Tainted
                } else {
                    TaintTag::Clean
                };
                self.emit(
                    ret_ty.clone(),
                    taint,
                    None,
                    SsaInst::Call {
                        callee: callee.clone(),
                        args: avals,
                    },
                )
            }
            PirExpr::Index {
                base, index, ty, ..
            } => {
                let b = self.lower_expr(base);
                let i = self.lower_expr(index);
                self.emit_clean(ty.clone(), SsaInst::Index { base: b, index: i })
            }
            PirExpr::OrElse {
                left,
                fallback,
                action,
                ty,
            } => self.lower_or_else_ssa(left, fallback, action, ty),
            other => self.lower_extended_expr(other),
        }
    }

    fn lower_extended_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::Format(parts) => {
                let vals: Vec<ValueId> = parts
                    .iter()
                    .map(|p| match p {
                        PirPrintPart::Lit(s) => {
                            self.emit_clean(Ty::Text, SsaInst::ConstText(s.clone()))
                        }
                        PirPrintPart::Expr(e, _) => self.lower_expr(e),
                    })
                    .collect();
                self.emit_clean(Ty::Text, SsaInst::FormatStr(vals))
            }
            PirExpr::List { items, elem_ty } => {
                let vals: Vec<ValueId> = items.iter().map(|(_, e)| self.lower_expr(e)).collect();
                self.emit_clean(Ty::List(Box::new(elem_ty.clone())), SsaInst::MakeList(vals))
            }
            PirExpr::RecordLit { fields, ty } => {
                let pairs: Vec<(String, ValueId)> = fields
                    .iter()
                    .map(|f| match f {
                        PirRecordField::Spread(e) => ("...".to_owned(), self.lower_expr(e)),
                        PirRecordField::Field { name, value } => {
                            (name.clone(), self.lower_expr(value))
                        }
                    })
                    .collect();
                self.emit_clean(ty.clone(), SsaInst::MakeRecord(pairs))
            }
            PirExpr::Range { start, end, .. } => {
                let s = self.lower_expr(start);
                let e = self.lower_expr(end);
                self.emit_clean(
                    Ty::List(Box::new(Ty::Int)),
                    SsaInst::MakeRange { start: s, end: e },
                )
            }
            PirExpr::FieldExpr {
                base, field, ty, ..
            } => {
                let b = self.lower_expr(base);
                self.emit_clean(
                    ty.clone(),
                    SsaInst::FieldAccess {
                        base: b,
                        field: field.clone(),
                    },
                )
            }
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ret_ty,
                ..
            } => self.lower_method_call_ssa(receiver, method, args, ret_ty),
            PirExpr::IndirectCall {
                callee,
                args,
                ret_ty,
            } => {
                let cv = self.lower_expr(callee);
                let avals: Vec<ValueId> = args.iter().map(|a| self.lower_expr(a)).collect();
                self.emit_clean(
                    ret_ty.clone(),
                    SsaInst::IndirectCall {
                        callee: cv,
                        args: avals,
                    },
                )
            }
            other => self.lower_typed_control_expr(other),
        }
    }

    fn lower_typed_control_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::Slice {
                base, items, ty, ..
            } => self.lower_slice_ssa(base, items, ty),
            PirExpr::As {
                expr,
                target_ty,
                target_name,
                ..
            } => {
                let v = self.lower_expr(expr);
                let taint = self.arena.get(v).map_or(TaintTag::Clean, |sv| sv.taint);
                self.emit(
                    target_ty.clone(),
                    taint,
                    None,
                    SsaInst::ValidateAs {
                        val: v,
                        target: target_name.clone(),
                    },
                )
            }
            PirExpr::Is { expr, target } => {
                let v = self.lower_expr(expr);
                self.emit_clean(
                    Ty::Bool,
                    SsaInst::TypeIs {
                        val: v,
                        target: target.clone(),
                    },
                )
            }
            PirExpr::Lambda {
                params,
                body,
                ret_ty,
            } => {
                let prev = self.push_region();
                self.lower_stmts(body);
                self.cur_region = prev;
                let pnames = params.iter().map(|(n, _)| n.clone()).collect();
                self.emit_clean(ret_ty.clone(), SsaInst::MakeClosure { params: pnames })
            }
            PirExpr::Quantity { value, .. } => {
                self.emit_clean(Ty::Float, SsaInst::ConstFloat(*value))
            }
            PirExpr::Spread(inner) => self.lower_expr(inner),
            PirExpr::Ternary {
                cond,
                then_expr,
                else_expr,
                ty,
            } => {
                let c = self.lower_expr(cond);
                let tv = self.lower_expr(then_expr);
                let ev = self.lower_expr(else_expr);
                let t1 = self.arena.get(tv).map_or(TaintTag::Clean, |sv| sv.taint);
                let t2 = self.arena.get(ev).map_or(TaintTag::Clean, |sv| sv.taint);
                let taint = if t1 == TaintTag::Clean { t2 } else { t1 };
                self.emit(
                    ty.clone(),
                    taint,
                    None,
                    SsaInst::Select {
                        cond: c,
                        then_val: tv,
                        else_val: ev,
                    },
                )
            }
            PirExpr::ForExpr(stmt, _) => {
                self.lower_stmt(stmt);
                self.emit_clean(
                    Ty::List(Box::new(Ty::Unknown)),
                    SsaInst::MakeList(Vec::new()),
                )
            }
            _ => unreachable!(),
        }
    }

    fn emit_checked(&mut self, val: ValueId, inst: SsaInst) -> ValueId {
        let input = &self.arena.values[val.0 as usize];
        self.emit(input.ty.clone(), input.taint, input.bounds.clone(), inst)
    }

    fn lower_or_else_ssa(
        &mut self,
        left: &PirExpr,
        fallback: &PirExpr,
        action: &PirOrAction,
        ty: &Ty,
    ) -> ValueId {
        let lv = self.lower_expr(left);
        let (fb_val, tag) = match action {
            PirOrAction::Default => (Some(self.lower_expr(fallback)), "default"),
            PirOrAction::Return(opt) => (opt.as_ref().map(|e| self.lower_expr(e)), "return"),
            PirOrAction::Exit(opt) => (opt.as_ref().map(|e| self.lower_expr(e)), "exit"),
            PirOrAction::Skip => (None, "skip"),
            PirOrAction::Stop => (None, "stop"),
        };
        self.emit_clean(
            ty.clone(),
            SsaInst::OrUnwrap {
                val: lv,
                fallback: fb_val,
                action: tag.to_owned(),
            },
        )
    }

    fn lower_method_call_ssa(
        &mut self,
        receiver: &PirExpr,
        method: &str,
        args: &[PirExpr],
        ret_ty: &Ty,
    ) -> ValueId {
        let is_tainted_mod = matches!(
            receiver,
            PirExpr::Var(name, _) if matches!(name.as_str(), "http" | "db" | "fs")
        );
        if is_tainted_mod || matches!(receiver, PirExpr::Var(name, _) if name == "board") {
            self.wait_kind = WaitKind::MayWait;
        }
        let rv = self.lower_expr(receiver);
        let avals: Vec<ValueId> = args.iter().map(|a| self.lower_expr(a)).collect();
        let taint = if is_tainted_mod {
            TaintTag::Tainted
        } else {
            TaintTag::Clean
        };
        self.emit(
            ret_ty.clone(),
            taint,
            None,
            SsaInst::MethodCall {
                receiver: rv,
                method: method.to_owned(),
                args: avals,
            },
        )
    }

    fn lower_slice_ssa(&mut self, base: &PirExpr, items: &[PirIndexItem], ty: &Ty) -> ValueId {
        let bv = self.lower_expr(base);
        let mut operands = Vec::new();
        for item in items {
            match item {
                PirIndexItem::Single(e) => operands.push(self.lower_expr(e)),
                PirIndexItem::Slice {
                    start, end, step, ..
                } => {
                    if let Some(s) = start {
                        operands.push(self.lower_expr(s));
                    }
                    if let Some(e) = end {
                        operands.push(self.lower_expr(e));
                    }
                    if let Some(st) = step {
                        operands.push(self.lower_expr(st));
                    }
                }
            }
        }
        self.emit_clean(ty.clone(), SsaInst::Slice { base: bv, operands })
    }
}
