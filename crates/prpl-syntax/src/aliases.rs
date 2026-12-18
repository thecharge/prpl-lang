//! Resolve scalar aliases shared by static checking, VM validation, and native lowering.

use crate::ast::{FnDecl, Item, Param, Pattern, Program, TypeDecl, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

/// Index type declarations, including exports, before inspecting any binding.
pub fn declarations(program: &Program) -> BTreeMap<&str, &TypeDecl> {
    program
        .items
        .iter()
        .filter_map(|item| {
            let item = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            match item {
                Item::TypeDecl(decl) => Some((decl.name.as_str(), decl)),
                _ => None,
            }
        })
        .collect()
}

/// Return inline limits or the integer limits reached through simple aliases.
/// Predicates, unions, and parameterized types need their own validation.
pub fn binding_limits<'a>(
    annotation: &'a TypeExpr,
    lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
) -> Option<&'a TypeExpr> {
    if matches!(annotation, TypeExpr::Limits { .. }) {
        return Some(annotation);
    }
    let resolved = resolve_simple(annotation, lookup)?;
    is_integer_range(resolved).then_some(resolved)
}

pub(crate) fn resolve_simple<'a>(
    annotation: &'a TypeExpr,
    lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
) -> Option<&'a TypeExpr> {
    let mut current = annotation;
    let mut visited = BTreeSet::new();
    while let TypeExpr::Named { path, args } = current {
        let [name] = path.as_slice() else { return None };
        if !args.is_empty() {
            return None;
        }
        let decl = lookup(name)?;
        if !decl.tparams.is_empty() || !visited.insert(name) {
            return None;
        }
        current = &decl.ty;
    }
    Some(current)
}

/// Resolve the declared integer range of a single required parameter.
pub fn parameter_limits<'a>(
    param: &'a Param,
    lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
) -> Option<(&'a str, &'a TypeExpr)> {
    let Pattern::Ident(name) = &param.pat else {
        return None;
    };
    if param.is_rest || param.optional {
        return None;
    }
    Some((name, integer_limits(&param.ty, lookup)?))
}

/// Resolve an integer range on an ordinary function result.
pub fn return_limits<'a>(
    fd: &'a FnDecl,
    lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
) -> Option<&'a TypeExpr> {
    let ret = fd.ret.as_ref()?;
    if ret.is_yield || ret.err_ty.is_some() {
        return None;
    }
    integer_limits(&ret.ok_ty, lookup)
}

/// Resolve a range only when the underlying scalar is an integer.
pub fn integer_limits<'a>(
    ty: &'a TypeExpr,
    lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
) -> Option<&'a TypeExpr> {
    let limits = binding_limits(ty, lookup)?;
    is_integer_range(limits).then_some(limits)
}

/// Read literal integer endpoints. Missing endpoints span the signed domain.
pub fn integer_endpoints(ty: &TypeExpr) -> Option<(i64, i64)> {
    use crate::ast::LimitBound;
    if !is_integer_range(ty) {
        return None;
    }
    let TypeExpr::Limits { lo, hi, .. } = ty else {
        return None;
    };
    let endpoint = |bound: &Option<LimitBound>, default| match bound {
        Some(LimitBound::Int(n)) => Some(*n),
        None => Some(default),
        _ => None,
    };
    let (lo, hi) = (endpoint(lo, i64::MIN)?, endpoint(hi, i64::MAX)?);
    (lo <= hi).then_some((lo, hi))
}

fn is_integer_range(ty: &TypeExpr) -> bool {
    matches!(ty, TypeExpr::Limits { base, .. } if matches!(base.as_ref(), TypeExpr::Named { path, args } if path.as_slice() == ["int"] && args.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_forward_exports_and_stops_at_other_type_forms() {
        let source = r#"type Alias = Later
export type Later = int(1, 3)
type A = B
type B = A
type UnknownAlias = Missing
type Names = text(1, 20)
type Contact = Alias | Names
type Box<T> = { value: T }
type Boxed = Box<Alias>
type Checked = int(1, 3) check(x => x == 2, "choose two")
"#;
        let parsed = crate::parse(source, "aliases.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let types = declarations(&parsed.program);
        let resolve = |name: &str| {
            let annotation = TypeExpr::Named {
                path: vec![name.to_owned()],
                args: Vec::new(),
            };
            binding_limits(&annotation, |n| types.get(n).copied()).cloned()
        };
        assert_eq!(resolve("Alias"), Some(types["Later"].ty.clone()));
        let generic = TypeExpr::Named {
            path: vec!["Box".to_owned()],
            args: Vec::new(),
        };
        assert!(resolve_simple(&generic, |n| types.get(n).copied()).is_none());
        for name in [
            "A",
            "B",
            "UnknownAlias",
            "Names",
            "Contact",
            "Box",
            "Boxed",
            "Checked",
        ] {
            assert_eq!(resolve(name), None, "{name}");
        }
    }
}

#[test]
fn required_arguments_and_plain_results_preserve_alias_ranges() {
    let source = "type Port = int(1, 65535)\nfn copy(port: Port): Port { return port }\n";
    let parsed = crate::parse(source, "ports.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let types = declarations(&parsed.program);
    let lookup = |name: &str| types.get(name).copied();
    let Item::FnDecl(function) = &parsed.program.items[1] else {
        panic!("expected function")
    };
    let (name, limits) = parameter_limits(&function.params[0], lookup).unwrap();
    assert_eq!(name, "port");
    assert_eq!(integer_endpoints(limits), Some((1, 65535)));
    assert_eq!(return_limits(function, lookup), Some(limits));
    let mut optional = function.params[0].clone();
    optional.optional = true;
    assert!(parameter_limits(&optional, lookup).is_none());
    let mut generator = function.clone();
    generator.ret.as_mut().unwrap().is_yield = true;
    assert!(return_limits(&generator, lookup).is_none());
    let mut open = limits.clone();
    let TypeExpr::Limits { lo, hi, .. } = &mut open else {
        panic!("expected limits")
    };
    *lo = None;
    *hi = None;
    assert_eq!(integer_endpoints(&open), Some((i64::MIN, i64::MAX)));
}
