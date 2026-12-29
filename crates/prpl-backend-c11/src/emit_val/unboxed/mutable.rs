//! Specialize mutable numeric/bool array and scalar mutations without escaping or rebinding.
use super::*;
use prpl_pir::visit::walk_stmt;

struct Fixed<'a> {
    arrays: &'a BTreeSet<String>,
    sigs: &'a BTreeMap<String, UnboxedSig>,
}

impl Fixed<'_> {
    fn is_tracked(&self, expr: &PirExpr) -> bool {
        matches!(expr, PirExpr::Var(name, _) if self.arrays.contains(name))
    }

    fn visit_call_args(&mut self, args: &[PirExpr]) -> Result<(), ()> {
        for arg in args {
            if !self.is_tracked(arg) {
                self.expr(arg)?;
            }
        }
        Ok(())
    }
}

impl Visitor for Fixed<'_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Assign { name, .. } | PirStmt::Let { name, .. }
                if self.arrays.contains(name) =>
            {
                Err(())
            }
            PirStmt::AssignTarget {
                target: PirExpr::Index { base, index, .. },
                value,
                ..
            } if self.is_tracked(base) => {
                self.expr(index)?;
                self.expr(value)
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Var(name, _) if self.arrays.contains(name) => Err(()),
            PirExpr::Index { base, index, .. } if self.is_tracked(base) => self.expr(index),
            PirExpr::Field { base, field, .. } if field == "len" && self.arrays.contains(base) => {
                Ok(())
            }
            PirExpr::FieldExpr { base, field, .. } if field == "len" && self.is_tracked(base) => {
                Ok(())
            }
            PirExpr::Call { callee, args, .. }
                if callee == "len" || self.sigs.contains_key(callee.as_str()) =>
            {
                self.visit_call_args(args)
            }
            _ => walk_expr(self, expr),
        }
    }
}

fn parameter(ty: &Ty, mutable: bool) -> Option<UTy> {
    let uty = UTy::from_ty(ty)?;
    if uty == UTy::Void {
        return None;
    }
    if mutable {
        matches!(
            uty,
            UTy::IntList | UTy::FloatList | UTy::BoolList | UTy::Int | UTy::Float | UTy::Bool
        )
        .then_some(uty)
    } else {
        Some(uty)
    }
}

pub(super) fn candidate(f: &PirFn, overloaded: &BTreeSet<String>) -> Option<UnboxedSig> {
    if !f.mut_params.contains(&true)
        || f.is_decorator
        || f.is_gpu
        || f.is_generator
        || super::super::has_call_modifiers(f)
        || overloaded.contains(f.name.split('$').next().unwrap_or(&f.name))
    {
        return None;
    }
    let ret = UTy::from_ty(&f.ret)?;
    if matches!(
        ret,
        UTy::IntList | UTy::FloatList | UTy::BoolList | UTy::TextList
    ) {
        return None;
    }
    let params = f
        .params
        .iter()
        .zip(&f.mut_params)
        .map(|((name, ty), m)| Some((name.clone(), parameter(ty, *m)?)))
        .collect::<Option<Vec<_>>>()?;
    Some(UnboxedSig {
        params,
        mut_params: f.mut_params.clone(),
        ret,
        allocates_locals: false,
    })
}

pub(super) fn check_fixed(
    f: &PirFn,
    sig: &UnboxedSig,
    sigs: &BTreeMap<String, UnboxedSig>,
) -> bool {
    let arrays: BTreeSet<String> = sig
        .params
        .iter()
        .zip(&sig.mut_params)
        .filter(|((_, ty), m)| **m && ty.list_accessor().is_some())
        .map(|((n, _), _)| n.clone())
        .collect();
    if arrays.is_empty() {
        return true;
    }
    Fixed {
        arrays: &arrays,
        sigs,
    }
    .block(&f.body)
    .is_ok()
}

fn emit_mut_unbox(out: &mut String, sig: &UnboxedSig) {
    for ((name, ty), &is_mut) in sig.params.iter().zip(&sig.mut_params) {
        if !is_mut {
            continue;
        }
        let value = match ty {
            UTy::IntList => format!("prpl_mut_i64(prpl_p_{name})"),
            UTy::FloatList => format!("prpl_mut_f64(prpl_p_{name})"),
            UTy::BoolList => format!("prpl_mut_bool(prpl_p_{name})"),
            _ => ty.unbox_argument(&format!("(*prpl_p_{name})")),
        };
        let _ = writeln!(out, "    {} arg_{name} = {value};", ty.c_type());
    }
}

fn emit_scalar_writebacks(out: &mut String, sig: &UnboxedSig) {
    for ((name, ty), &is_mut) in sig.params.iter().zip(&sig.mut_params) {
        if is_mut && ty.list_accessor().is_none() {
            let boxed = box_scalar(*ty, &format!("arg_{name}"));
            let _ = writeln!(out, "    *prpl_p_{name} = {boxed};");
        }
    }
}

pub(in crate::emit_val) fn emit_wrapper(
    out: &mut String,
    f: &PirFn,
    sig: &UnboxedSig,
    external: bool,
) {
    let header = super::super::helpers::fn_c_signature_linked(f, false, external);
    let _ = writeln!(out, "{header} {{");
    emit_mut_unbox(out, sig);
    let needs_conv_mark = sig
        .params
        .iter()
        .zip(&sig.mut_params)
        .any(|((_, t), m)| !*m && t.list_accessor().is_some())
        && sig.ret != UTy::Text;
    if needs_conv_mark {
        let _ = writeln!(out, "    prpl_arena_mark_t _cmark = prpl_arena_save();");
    }
    let mut args = Vec::with_capacity(sig.params.len());
    for ((name, ty), &is_mut) in sig.params.iter().zip(&sig.mut_params) {
        if !is_mut {
            let value = ty.unbox_argument(&format!("prpl_v_{name}"));
            let _ = writeln!(out, "    {} arg_{name} = {value};", ty.c_type());
        }
        args.push(if is_mut && ty.list_accessor().is_none() {
            format!("&arg_{name}")
        } else {
            format!("arg_{name}")
        });
    }
    let call = format!("prpl_ufn_{}({})", f.name, args.join(", "));
    if sig.ret == UTy::Void {
        let _ = writeln!(out, "    {call};");
    } else {
        let _ = writeln!(out, "    {} _ur = {call};", sig.ret.c_type());
    }
    emit_scalar_writebacks(out, sig);
    if needs_conv_mark {
        let _ = writeln!(out, "    prpl_arena_rewind(_cmark);");
    }
    let ret_val = if sig.ret == UTy::Void {
        "pv_null()".to_owned()
    } else {
        box_return(sig.ret, "_ur")
    };
    let _ = writeln!(out, "    return {ret_val};\n}}");
}

fn box_scalar(ty: UTy, expr: &str) -> String {
    match ty {
        UTy::Int => format!("pv_int({expr})"),
        UTy::Float => format!("pv_float({expr})"),
        UTy::Bool => format!("pv_bool({expr})"),
        _ => "pv_null()".to_owned(),
    }
}

fn box_return(ty: UTy, expr: &str) -> String {
    match ty {
        UTy::Text => format!("pv_text_n({expr}.ptr, (size_t){expr}.len)"),
        _ => box_scalar(ty, expr),
    }
}
