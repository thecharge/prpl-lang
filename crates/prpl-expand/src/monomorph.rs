//! Generic function and type monomorphizer (`S-TYP-16`, `S-FN-4`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    ArrayDim, FnDecl, Item, Param, Program, RetType, TypeArg, TypeDecl, TypeExpr,
};
use std::collections::BTreeMap;

/// Maximum instantiation nesting depth guarding against runaway generic recursion.
pub const MAX_MONO_DEPTH: usize = 32;

/// One requested concrete instantiation of a generic function or type.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstantiationKey {
    /// Original generic declaration name (e.g. `"identity"` or `"Box"`).
    pub name: String,
    /// Concrete type/value arguments as canonical strings (e.g. `["int"]`).
    pub args: Vec<String>,
}

impl InstantiationKey {
    /// Deterministic mangled symbol name (e.g. `"identity__int"`).
    pub fn mangled_name(&self) -> String {
        if self.args.is_empty() {
            self.name.clone()
        } else {
            format!("{}__{}", self.name, self.args.join("__"))
        }
    }
}

/// Output of deterministic generic monomorphization.
#[derive(Debug, Clone)]
pub struct MonomorphResult {
    /// Program containing concrete monomorphized declarations in sorted order.
    pub program: Program,
    /// Map of `(generic_name, args) -> mangled_name`.
    pub instantiations: BTreeMap<InstantiationKey, String>,
    /// Diagnostics if arity or depth limits fail.
    pub diags: Vec<Diagnostic>,
}

/// Monomorphize generic `fn` and `type` declarations for every requested [`InstantiationKey`].
pub fn monomorphize_program(
    program: &Program,
    requests: &[InstantiationKey],
    file: &str,
) -> MonomorphResult {
    let mut generic_fns: BTreeMap<String, &FnDecl> = BTreeMap::new();
    let mut generic_types: BTreeMap<String, &TypeDecl> = BTreeMap::new();
    let mut items = Vec::new();

    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::FnDecl(f) if !f.tparams.is_empty() => {
                generic_fns.insert(f.name.clone(), f);
            }
            Item::TypeDecl(t) if !t.tparams.is_empty() => {
                generic_types.insert(t.name.clone(), t);
            }
            _ => items.push(item.clone()),
        }
    }

    let mut diags = Vec::new();
    let mut instantiations = BTreeMap::new();
    let mut sorted_reqs: Vec<InstantiationKey> = requests.to_vec();
    sorted_reqs.sort();
    sorted_reqs.dedup();

    if sorted_reqs.len() > MAX_MONO_DEPTH * 8 {
        diags.push(Diagnostic::error(
            "E017",
            file,
            1,
            "generic monomorphization limit exceeded",
            "Too many generic instantiations were requested in one compilation unit.",
            "Reduce recursive generic instantiations.",
        ));
    }

    for req in sorted_reqs {
        if let Some((item, mangled)) =
            specialize_request(&req, &generic_fns, &generic_types, file, &mut diags)
        {
            items.push(item);
            instantiations.insert(req, mangled);
        }
    }

    MonomorphResult {
        program: Program { items },
        instantiations,
        diags,
    }
}

fn specialize_request(
    req: &InstantiationKey,
    generic_fns: &BTreeMap<String, &FnDecl>,
    generic_types: &BTreeMap<String, &TypeDecl>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) -> Option<(Item, String)> {
    if let Some(fd) = generic_fns.get(&req.name) {
        if fd.tparams.len() != req.args.len() {
            diags.push(Diagnostic::error(
                "E005",
                file,
                fd.line,
                format!(
                    "generic function '{}' expects {} type arguments, got {}",
                    fd.name,
                    fd.tparams.len(),
                    req.args.len()
                ),
                "Generic specialization requires an exact type argument count.",
                "Pass the exact number of generic type arguments.",
            ));
            return None;
        }
        let subst: BTreeMap<String, String> = fd
            .tparams
            .iter()
            .map(|tp| tp.name.clone())
            .zip(req.args.iter().cloned())
            .collect();
        let mangled = req.mangled_name();
        return Some((Item::FnDecl(specialize_fn(fd, &mangled, &subst)), mangled));
    }
    if let Some(td) = generic_types.get(&req.name) {
        if td.tparams.len() != req.args.len() {
            diags.push(Diagnostic::error(
                "E005",
                file,
                td.line,
                format!(
                    "generic type '{}' expects {} type arguments, got {}",
                    td.name,
                    td.tparams.len(),
                    req.args.len()
                ),
                "Generic type specialization requires an exact argument count.",
                "Pass the exact number of type parameters.",
            ));
            return None;
        }
        let subst: BTreeMap<String, String> = td
            .tparams
            .iter()
            .map(|tp| tp.name.clone())
            .zip(req.args.iter().cloned())
            .collect();
        let mangled = req.mangled_name();
        let mut spec = (*td).clone();
        spec.name.clone_from(&mangled);
        spec.tparams.clear();
        spec.ty = subst_type_expr(&td.ty, &subst);
        return Some((Item::TypeDecl(spec), mangled));
    }
    None
}

fn specialize_fn(fd: &FnDecl, mangled: &str, subst: &BTreeMap<String, String>) -> FnDecl {
    let params = fd
        .params
        .iter()
        .map(|p| Param {
            ty: subst_type_expr(&p.ty, subst),
            ..p.clone()
        })
        .collect();
    let ret = fd.ret.as_ref().map(|r| RetType {
        is_yield: r.is_yield,
        ok_ty: subst_type_expr(&r.ok_ty, subst),
        err_ty: r.err_ty.as_ref().map(|e| subst_type_expr(e, subst)),
    });
    FnDecl {
        name: mangled.to_owned(),
        tparams: Vec::new(),
        params,
        ret,
        ..fd.clone()
    }
}

fn subst_type_expr(ty: &TypeExpr, subst: &BTreeMap<String, String>) -> TypeExpr {
    match ty {
        TypeExpr::Named { path, args } => {
            let next_path = if path.len() == 1
                && let Some(rep) = subst.get(&path[0])
            {
                vec![rep.clone()]
            } else {
                path.clone()
            };
            let next_args = args
                .iter()
                .map(|a| match a {
                    TypeArg::Type(t) => TypeArg::Type(subst_type_expr(t, subst)),
                    other => other.clone(),
                })
                .collect();
            TypeExpr::Named {
                path: next_path,
                args: next_args,
            }
        }
        TypeExpr::List(inner) => TypeExpr::List(Box::new(subst_type_expr(inner, subst))),
        TypeExpr::Optional(inner) => TypeExpr::Optional(Box::new(subst_type_expr(inner, subst))),
        TypeExpr::Array { elem, dims } => {
            let next_dims = dims
                .iter()
                .map(|d| match d {
                    ArrayDim::Named(n) => subst
                        .get(n)
                        .and_then(|v| v.parse::<usize>().ok())
                        .map_or_else(|| d.clone(), ArrayDim::Fixed),
                    ArrayDim::Fixed(_) => d.clone(),
                })
                .collect();
            TypeExpr::Array {
                elem: Box::new(subst_type_expr(elem, subst)),
                dims: next_dims,
            }
        }
        TypeExpr::Record(fields) => TypeExpr::Record(
            fields
                .iter()
                .map(|f| prpl_syntax::ast::RecordFieldDecl {
                    ty: subst_type_expr(&f.ty, subst),
                    ..f.clone()
                })
                .collect(),
        ),
        TypeExpr::Union(v) => {
            TypeExpr::Union(v.iter().map(|t| subst_type_expr(t, subst)).collect())
        }
        TypeExpr::Intersection(v) => {
            TypeExpr::Intersection(v.iter().map(|t| subst_type_expr(t, subst)).collect())
        }
        other => other.clone(),
    }
}
