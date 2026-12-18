//! Specialize fixed-length numeric array mutations. Reject rebinding, escaping and aliasing.
use super::*;
use prpl_pir::visit::walk_stmt;

struct Fixed<'a>(&'a BTreeSet<String>);

impl Visitor for Fixed<'_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Assign { name, .. } | PirStmt::Let { name, .. } if self.0.contains(name) => {
                Err(())
            }
            PirStmt::AssignTarget {
                target: PirExpr::Index { base, index, .. },
                value,
                ..
            } if matches!(base.as_ref(), PirExpr::Var(name, _) if self.0.contains(name)) => {
                self.expr(index)?;
                self.expr(value)
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Var(name, _) if self.0.contains(name) => Err(()),
            PirExpr::Index { base, index, .. } if matches!(base.as_ref(), PirExpr::Var(name, _) if self.0.contains(name)) => {
                self.expr(index)
            }
            _ => walk_expr(self, expr),
        }
    }
}

fn parameter(ty: &Ty, mutable: bool) -> Option<UTy> {
    match (ty, mutable) {
        (Ty::List(item), true) if **item == Ty::Float => Some(UTy::FloatList),
        (Ty::List(item), true) if **item == Ty::Int => Some(UTy::IntList),
        (Ty::Bool | Ty::Int | Ty::Float, false) => UTy::from_ty(ty),
        _ => None,
    }
}

fn analyze(f: &PirFn, sigs: &BTreeMap<String, UnboxedSig>) -> Option<UnboxedSig> {
    let params = f
        .params
        .iter()
        .zip(&f.mut_params)
        .map(|((name, ty), m)| Some((name.clone(), parameter(ty, *m)?)))
        .collect::<Option<Vec<_>>>()?;
    let arrays = params
        .iter()
        .filter(|(_, ty)| ty.list_accessor().is_some())
        .map(|(n, _)| n.clone())
        .collect();
    Fixed(&arrays).block(&f.body).ok()?;
    let mut env = params.iter().cloned().collect();
    let mut allocates_locals = false;
    check_block(&f.body, &mut env, sigs, &mut allocates_locals).then_some(UnboxedSig {
        params,
        ret: UTy::Void,
        allocates_locals,
    })
}

pub(in crate::emit_val) fn emit(
    out: &mut String,
    f: &PirFn,
    sigs: &BTreeMap<String, UnboxedSig>,
    overloaded: &BTreeSet<String>,
    names: &BTreeSet<String>,
) -> bool {
    if !f.mut_params.contains(&true)
        || f.ret != Ty::Void
        || f.is_decorator
        || f.is_gpu
        || f.is_generator
        || super::super::has_call_modifiers(f)
        || overloaded.contains(f.name.split('$').next().unwrap_or(&f.name))
    {
        return false;
    }
    let mut shadowed = ShadowedCalls(
        names
            .iter()
            .map(String::as_str)
            .filter(|name| super::super::helpers::is_known_c11_builtin(name))
            .collect(),
    );
    if !shadowed.0.is_empty() && shadowed.block(&f.body).is_err() {
        return false;
    }
    let Some(sig) = analyze(f, sigs) else {
        return false;
    };
    emit_native_body(out, f, &sig, sigs, false);
    let header = super::super::helpers::fn_c_signature(f, false);
    let _ = writeln!(out, "{header} {{");
    let mut args = Vec::new();
    for (name, ty) in &sig.params {
        let value = match ty {
            UTy::IntList => format!("prpl_mut_i64(prpl_p_{name})"),
            UTy::FloatList => format!("prpl_mut_f64(prpl_p_{name})"),
            _ => ty.unbox_argument(&format!("prpl_v_{name}")),
        };
        let _ = writeln!(out, "    {} arg_{name} = {value};", ty.c_type());
        args.push(format!("arg_{name}"));
    }
    let _ = writeln!(
        out,
        "    prpl_ufn_{}({});\n    return pv_null();\n}}",
        f.name,
        args.join(", ")
    );
    true
}
