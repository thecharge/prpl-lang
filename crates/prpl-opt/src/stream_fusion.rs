//! Proof-Carrying Pure Stream Fusion PIR lowering (`Task 9.4`).
//!
//! Fuses pure `map`/`filter`/`reduce`/`take` chains into single-pass PIR loops
//! (`PirExpr::ForExpr` or fused `reduce`) with zero intermediate list allocation,
//! ONLY when [`PcoLedger::select_if_proved`] issues [`OptEvidence::Proved`].
//! Side-effecting stages fail closed (`OptEvidence::Unknown`) and remain unfused.
//! Checked arithmetic and evaluation order are preserved verbatim so overflow (`F002`)
//! and fault semantics match the VM oracle identically.

use crate::OptReport;
use crate::facts::ModuleFacts;
use crate::pco::{OptEvidence, OptKind, PcoLedger, expr_is_pure};
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirModule, PirStmt};
use prpl_syntax::ast::BinOp;

/// Run PCO-gated pure stream fusion over `module`, recording every decision in `ledger`.
pub fn lower_pure_stream_fusion(
    module: &mut PirModule,
    ledger: &mut PcoLedger,
    report: &mut OptReport,
) {
    let facts = ModuleFacts::analyze(module);
    let has_user_take = module.functions.iter().any(|f| f.name == "take");
    let mut counter = 0usize;

    for func in &mut module.functions {
        let mut ctx = FusionCtx {
            facts: &facts,
            function: &func.name,
            has_user_take,
            counter: &mut counter,
            ledger,
            report,
        };
        ctx.fuse_stmts(&mut func.body);
    }

    if !module.main_stmts.is_empty() {
        let mut ctx = FusionCtx {
            facts: &facts,
            function: "<main>",
            has_user_take,
            counter: &mut counter,
            ledger,
            report,
        };
        ctx.fuse_stmts(&mut module.main_stmts);
    }
}

struct FusionCtx<'a> {
    facts: &'a ModuleFacts,
    function: &'a str,
    has_user_take: bool,
    counter: &'a mut usize,
    ledger: &'a mut PcoLedger,
    report: &'a mut OptReport,
}

impl FusionCtx<'_> {
    fn next_site(&mut self, tag: &str) -> String {
        let id = *self.counter;
        *self.counter += 1;
        format!("stream_fusion:{tag}#{id}")
    }

    fn next_tmp(&mut self, prefix: &str) -> String {
        let id = *self.counter;
        *self.counter += 1;
        format!("_pco_{prefix}_{id}")
    }

    fn fuse_stmts(&mut self, stmts: &mut [PirStmt]) {
        for stmt in stmts {
            match stmt {
                PirStmt::Let { value, .. }
                | PirStmt::Assign { value, .. }
                | PirStmt::Expr(value)
                | PirStmt::Return(Some(value))
                | PirStmt::Yield(value) => self.fuse_expr(value),
                PirStmt::If {
                    cond,
                    then_body,
                    else_body,
                } => {
                    self.fuse_expr(cond);
                    self.fuse_stmts(then_body);
                    self.fuse_stmts(else_body);
                }
                PirStmt::ForRange { body, .. }
                | PirStmt::ForEach { body, .. }
                | PirStmt::While { body, .. }
                | PirStmt::Forever { body }
                | PirStmt::CapFor { body, .. }
                | PirStmt::ForRecordList { body, .. }
                | PirStmt::MemLimit { body, .. } => self.fuse_stmts(body),
                _ => {}
            }
        }
    }

    fn fuse_expr(&mut self, expr: &mut PirExpr) {
        match expr {
            PirExpr::Call { args, .. } => {
                for a in args.iter_mut() {
                    self.fuse_expr(a);
                }
            }
            PirExpr::MethodCall { receiver, args, .. } => {
                self.fuse_expr(receiver);
                for a in args.iter_mut() {
                    self.fuse_expr(a);
                }
            }
            PirExpr::Binary { left, right, .. } => {
                self.fuse_expr(left);
                self.fuse_expr(right);
            }
            PirExpr::Unary { expr: inner, .. } => self.fuse_expr(inner),
            PirExpr::ForExpr(stmt, _) => self.fuse_stmts(std::slice::from_mut(stmt.as_mut())),
            _ => {}
        }

        if self.try_fuse_take_take(expr) {
            return;
        }
        if self.try_fuse_method_chain(expr) {
            return;
        }
        let _ = self.try_fuse_call_chain(expr);
    }

    fn try_fuse_take_take(&mut self, expr: &mut PirExpr) -> bool {
        if self.has_user_take {
            return false;
        }
        let PirExpr::Call { callee, args, .. } = expr else {
            return false;
        };
        if callee != "take" || args.len() != 2 {
            return false;
        }
        let PirExpr::Int(n2) = args[1] else {
            return false;
        };
        let PirExpr::Call {
            callee: inner_c,
            args: inner_args,
            ..
        } = &args[0]
        else {
            return false;
        };
        if inner_c != "take" || inner_args.len() != 2 {
            return false;
        }
        let PirExpr::Int(n1) = inner_args[1] else {
            return false;
        };
        if n1 < 0 || n2 < 0 {
            return false;
        }
        let site = self.next_site("take_take");
        let pure = expr_is_pure(&inner_args[0], self.facts);
        let evidence = if pure {
            OptEvidence::Proved
        } else {
            OptEvidence::Unknown
        };
        if !self.ledger.select_if_proved(
            OptKind::PureStreamFusion,
            self.function,
            site,
            evidence,
            if pure {
                "pure nested take(take(s, n1), n2) fused to take(s, min(n1, n2))"
            } else {
                "stream source has potential side effects; keep unfused"
            },
        ) {
            return false;
        }
        let src = inner_args[0].clone();
        args[0] = src;
        args[1] = PirExpr::Int(n1.min(n2));
        self.report.streams_fused += 1;
        true
    }

    fn try_fuse_method_chain(&mut self, expr: &mut PirExpr) -> bool {
        let PirExpr::MethodCall {
            receiver,
            method: outer_m,
            args: outer_args,
            line,
            ..
        } = expr
        else {
            return false;
        };
        let PirExpr::MethodCall {
            receiver: src,
            method: inner_m,
            args: inner_args,
            ..
        } = receiver.as_ref()
        else {
            return false;
        };

        let fused = match (inner_m.as_str(), outer_m.as_str()) {
            ("map", "map") => self.fuse_map_map(src, inner_args, outer_args, *line),
            ("filter", "map") => self.fuse_filter_map(src, inner_args, outer_args, *line),
            ("map", "filter") => self.fuse_map_filter(src, inner_args, outer_args, *line),
            ("filter", "filter") => self.fuse_filter_filter(src, inner_args, outer_args, *line),
            ("map", "reduce") => self.fuse_map_reduce(src, inner_args, outer_args, *line),
            ("filter", "reduce") => self.fuse_filter_reduce(src, inner_args, outer_args, *line),
            _ => None,
        };

        if let Some(replacement) = fused {
            *expr = replacement;
            self.report.streams_fused += 1;
            return true;
        }
        false
    }

    fn try_fuse_call_chain(&mut self, expr: &mut PirExpr) -> bool {
        let PirExpr::Call {
            callee: outer_c,
            args: outer_args,
            line,
            ..
        } = expr
        else {
            return false;
        };
        if !matches!(outer_c.as_str(), "map" | "filter") || outer_args.len() != 2 {
            return false;
        }
        let PirExpr::Call {
            callee: inner_c,
            args: inner_args,
            ..
        } = &outer_args[0]
        else {
            return false;
        };
        if !matches!(inner_c.as_str(), "map" | "filter") || inner_args.len() != 2 {
            return false;
        }
        let src = &inner_args[0];
        let inner_fn = std::slice::from_ref(&inner_args[1]);
        let outer_fn = std::slice::from_ref(&outer_args[1]);
        let fused = match (inner_c.as_str(), outer_c.as_str()) {
            ("map", "map") => self.fuse_map_map(src, inner_fn, outer_fn, *line),
            ("filter", "map") => self.fuse_filter_map(src, inner_fn, outer_fn, *line),
            ("map", "filter") => self.fuse_map_filter(src, inner_fn, outer_fn, *line),
            ("filter", "filter") => self.fuse_filter_filter(src, inner_fn, outer_fn, *line),
            _ => None,
        };
        if let Some(replacement) = fused {
            *expr = replacement;
            self.report.streams_fused += 1;
            return true;
        }
        false
    }

    fn certify_pair(&mut self, label: &str, f1: &PirExpr, f2: &PirExpr) -> bool {
        let site = self.next_site(label);
        let pure = expr_is_pure(f1, self.facts) && expr_is_pure(f2, self.facts);
        let evidence = if pure {
            OptEvidence::Proved
        } else {
            OptEvidence::Unknown
        };
        self.ledger.select_if_proved(
            OptKind::PureStreamFusion,
            self.function,
            site,
            evidence,
            if pure {
                format!(
                    "pure stream chain `{label}` fused into single pass without intermediate list"
                )
            } else {
                format!("stream chain `{label}` has potential side effects; keep unfused")
            },
        )
    }

    fn fuse_map_map(
        &mut self,
        src: &PirExpr,
        inner_args: &[PirExpr],
        outer_args: &[PirExpr],
        line: usize,
    ) -> Option<PirExpr> {
        let ([f], [g]) = (inner_args, outer_args) else {
            return None;
        };
        let (p1, e1, t1) = extract_unary_lambda(f, self.facts)?;
        let (p2, e2, _) = extract_unary_lambda(g, self.facts)?;
        if !self.certify_pair("map_map", f, g) {
            return None;
        }
        let elem = self.next_tmp("x");
        let mid = self.next_tmp("m");
        let first_val = rename_var(e1, &p1, &elem);
        let second_val = rename_var(e2, &p2, &mid);
        let loop_stmt = PirStmt::ForEach {
            pat_names: vec![elem],
            iter: src.clone(),
            cap: None,
            body: vec![
                PirStmt::Let {
                    input: None,
                    array: None,
                    name: mid,
                    ty: t1,
                    value: first_val,
                },
                PirStmt::Yield(second_val),
            ],
        };
        Some(PirExpr::ForExpr(Box::new(loop_stmt), line))
    }

    fn fuse_filter_map(
        &mut self,
        src: &PirExpr,
        inner_args: &[PirExpr],
        outer_args: &[PirExpr],
        line: usize,
    ) -> Option<PirExpr> {
        let ([pred], [f]) = (inner_args, outer_args) else {
            return None;
        };
        let (p_pred, e_pred, _) = extract_unary_lambda(pred, self.facts)?;
        let (p_map, e_map, _) = extract_unary_lambda(f, self.facts)?;
        if !self.certify_pair("filter_map", pred, f) {
            return None;
        }
        let elem = self.next_tmp("x");
        let cond = rename_var(e_pred, &p_pred, &elem);
        let mapped = rename_var(e_map, &p_map, &elem);
        let loop_stmt = PirStmt::ForEach {
            pat_names: vec![elem],
            iter: src.clone(),
            cap: None,
            body: vec![PirStmt::If {
                cond,
                then_body: vec![PirStmt::Yield(mapped)],
                else_body: Vec::new(),
            }],
        };
        Some(PirExpr::ForExpr(Box::new(loop_stmt), line))
    }

    fn fuse_map_filter(
        &mut self,
        src: &PirExpr,
        inner_args: &[PirExpr],
        outer_args: &[PirExpr],
        line: usize,
    ) -> Option<PirExpr> {
        let ([f], [pred]) = (inner_args, outer_args) else {
            return None;
        };
        let (p_map, e_map, t_map) = extract_unary_lambda(f, self.facts)?;
        let (p_pred, e_pred, _) = extract_unary_lambda(pred, self.facts)?;
        if !self.certify_pair("map_filter", f, pred) {
            return None;
        }
        let elem = self.next_tmp("x");
        let mid = self.next_tmp("m");
        let mapped = rename_var(e_map, &p_map, &elem);
        let cond = rename_var(e_pred, &p_pred, &mid);
        let loop_stmt = PirStmt::ForEach {
            pat_names: vec![elem],
            iter: src.clone(),
            cap: None,
            body: vec![
                PirStmt::Let {
                    input: None,
                    array: None,
                    name: mid.clone(),
                    ty: t_map.clone(),
                    value: mapped,
                },
                PirStmt::If {
                    cond,
                    then_body: vec![PirStmt::Yield(PirExpr::Var(mid, t_map))],
                    else_body: Vec::new(),
                },
            ],
        };
        Some(PirExpr::ForExpr(Box::new(loop_stmt), line))
    }

    fn fuse_filter_filter(
        &mut self,
        src: &PirExpr,
        inner_args: &[PirExpr],
        outer_args: &[PirExpr],
        line: usize,
    ) -> Option<PirExpr> {
        let ([p1], [p2]) = (inner_args, outer_args) else {
            return None;
        };
        let (n1, e1, _) = extract_unary_lambda(p1, self.facts)?;
        let (n2, e2, _) = extract_unary_lambda(p2, self.facts)?;
        if !self.certify_pair("filter_filter", p1, p2) {
            return None;
        }
        let elem = self.next_tmp("x");
        let c1 = rename_var(e1, &n1, &elem);
        let c2 = rename_var(e2, &n2, &elem);
        let combined = PirExpr::Binary {
            line,
            op: BinOp::And,
            left: Box::new(c1),
            right: Box::new(c2),
            ty: Ty::Bool,
        };
        let loop_stmt = PirStmt::ForEach {
            pat_names: vec![elem.clone()],
            iter: src.clone(),
            cap: None,
            body: vec![PirStmt::If {
                cond: combined,
                then_body: vec![PirStmt::Yield(PirExpr::Var(elem, Ty::Unknown))],
                else_body: Vec::new(),
            }],
        };
        Some(PirExpr::ForExpr(Box::new(loop_stmt), line))
    }

    fn fuse_map_reduce(
        &mut self,
        src: &PirExpr,
        inner_args: &[PirExpr],
        outer_args: &[PirExpr],
        line: usize,
    ) -> Option<PirExpr> {
        let ([f], [init, acc]) = (inner_args, outer_args) else {
            return None;
        };
        let (p_map, e_map, t_map) = extract_unary_lambda(f, self.facts)?;
        let (p_acc, p_item, e_acc, ret_ty) = extract_binary_lambda(acc, self.facts)?;
        if !self.certify_pair("map_reduce", f, acc) {
            return None;
        }
        let acc_var = self.next_tmp("acc");
        let elem = self.next_tmp("x");
        let mid = self.next_tmp("m");
        let mapped = rename_var(e_map, &p_map, &elem);
        let combined = rename_var(&rename_var(e_acc, &p_acc, &acc_var), &p_item, &mid);
        let fused_lambda = PirExpr::Lambda {
            params: vec![(acc_var, ret_ty.clone()), (elem, Ty::Unknown)],
            body: vec![
                PirStmt::Let {
                    input: None,
                    array: None,
                    name: mid,
                    ty: t_map,
                    value: mapped,
                },
                PirStmt::Return(Some(combined)),
            ],
            ret_ty: ret_ty.clone(),
        };
        Some(PirExpr::MethodCall {
            line,
            receiver: Box::new(src.clone()),
            method: "reduce".to_owned(),
            args: vec![init.clone(), fused_lambda],
            ret_ty,
        })
    }

    fn fuse_filter_reduce(
        &mut self,
        src: &PirExpr,
        inner_args: &[PirExpr],
        outer_args: &[PirExpr],
        line: usize,
    ) -> Option<PirExpr> {
        let ([pred], [init, acc]) = (inner_args, outer_args) else {
            return None;
        };
        let (p_pred, e_pred, _) = extract_unary_lambda(pred, self.facts)?;
        let (p_acc, p_item, e_acc, ret_ty) = extract_binary_lambda(acc, self.facts)?;
        if !self.certify_pair("filter_reduce", pred, acc) {
            return None;
        }
        let acc_var = self.next_tmp("acc");
        let elem = self.next_tmp("x");
        let cond = rename_var(e_pred, &p_pred, &elem);
        let combined = rename_var(&rename_var(e_acc, &p_acc, &acc_var), &p_item, &elem);
        let fused_lambda = PirExpr::Lambda {
            params: vec![(acc_var.clone(), ret_ty.clone()), (elem, Ty::Unknown)],
            body: vec![
                PirStmt::If {
                    cond,
                    then_body: vec![PirStmt::Return(Some(combined))],
                    else_body: Vec::new(),
                },
                PirStmt::Return(Some(PirExpr::Var(acc_var, ret_ty.clone()))),
            ],
            ret_ty: ret_ty.clone(),
        };
        Some(PirExpr::MethodCall {
            line,
            receiver: Box::new(src.clone()),
            method: "reduce".to_owned(),
            args: vec![init.clone(), fused_lambda],
            ret_ty,
        })
    }
}

fn extract_unary_lambda<'a>(
    expr: &'a PirExpr,
    facts: &ModuleFacts,
) -> Option<(String, &'a PirExpr, Ty)> {
    let PirExpr::Lambda {
        params,
        body,
        ret_ty,
    } = expr
    else {
        return None;
    };
    let [(param, _)] = params.as_slice() else {
        return None;
    };
    let [PirStmt::Return(Some(ret_expr))] = body.as_slice() else {
        return None;
    };
    // Still return the lambda even if impure so `certify_pair` records an explicit
    // `OptEvidence::Unknown` fallback certificate instead of silently skipping it.
    let _ = facts;
    Some((param.clone(), ret_expr, ret_ty.clone()))
}

fn extract_binary_lambda<'a>(
    expr: &'a PirExpr,
    facts: &ModuleFacts,
) -> Option<(String, String, &'a PirExpr, Ty)> {
    let PirExpr::Lambda {
        params,
        body,
        ret_ty,
    } = expr
    else {
        return None;
    };
    let [(p1, _), (p2, _)] = params.as_slice() else {
        return None;
    };
    let [PirStmt::Return(Some(ret_expr))] = body.as_slice() else {
        return None;
    };
    let _ = facts;
    Some((p1.clone(), p2.clone(), ret_expr, ret_ty.clone()))
}

fn rename_var(expr: &PirExpr, from: &str, to: &str) -> PirExpr {
    match expr {
        PirExpr::Var(name, ty) if name == from => PirExpr::Var(to.to_owned(), ty.clone()),
        PirExpr::Unary { line, op, expr } => PirExpr::Unary {
            line: *line,
            op: *op,
            expr: Box::new(rename_var(expr, from, to)),
        },
        PirExpr::Binary {
            line,
            op,
            left,
            right,
            ty,
        } => PirExpr::Binary {
            line: *line,
            op: *op,
            left: Box::new(rename_var(left, from, to)),
            right: Box::new(rename_var(right, from, to)),
            ty: ty.clone(),
        },
        PirExpr::Call {
            line,
            callee,
            args,
            ret_ty,
        } => PirExpr::Call {
            line: *line,
            callee: callee.clone(),
            args: args.iter().map(|a| rename_var(a, from, to)).collect(),
            ret_ty: ret_ty.clone(),
        },
        PirExpr::MethodCall {
            line,
            receiver,
            method,
            args,
            ret_ty,
        } => PirExpr::MethodCall {
            line: *line,
            receiver: Box::new(rename_var(receiver, from, to)),
            method: method.clone(),
            args: args.iter().map(|a| rename_var(a, from, to)).collect(),
            ret_ty: ret_ty.clone(),
        },
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ty,
        } => PirExpr::Ternary {
            cond: Box::new(rename_var(cond, from, to)),
            then_expr: Box::new(rename_var(then_expr, from, to)),
            else_expr: Box::new(rename_var(else_expr, from, to)),
            ty: ty.clone(),
        },
        PirExpr::Index {
            line,
            base,
            index,
            ty,
        } => PirExpr::Index {
            line: *line,
            base: Box::new(rename_var(base, from, to)),
            index: Box::new(rename_var(index, from, to)),
            ty: ty.clone(),
        },
        other => other.clone(),
    }
}
