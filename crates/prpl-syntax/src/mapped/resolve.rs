//! Specialize finite domains before ordinary record composition and lowering.
use super::{Mapping, annotations::Annotations};
use crate::ast::{
    ArrayDim, Item, LiteralType, Program, RecordFieldDecl, TextIndex, TypeArg, TypeDecl, TypeExpr,
};
use crate::parser::MAX_PARSE_DEPTH;
use crate::token::Span;
use prpl_diag::{Diagnostic, syntax};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;
type Params = BTreeMap<String, TypeExpr>;
const MAX_FIELDS: usize = 4096;
const MAX_WORK: usize = MAX_FIELDS * MAX_PARSE_DEPTH;

#[derive(Default)]
struct Resolver {
    types: BTreeMap<String, TypeDecl>,
    enums: BTreeMap<String, Vec<String>>,
    active: BTreeSet<String>,
    cache: BTreeMap<String, (TypeExpr, usize)>,
    location: (usize, Span),
    visits: usize,
    #[cfg(test)]
    expansions: usize,
}

pub(crate) fn expand(program: &mut Program, file: &str, diags: &mut Vec<Diagnostic>) {
    let mut resolver = Resolver::default();
    for item in &program.items {
        let item = match item {
            Item::Export { item, .. } => item.as_ref(),
            item => item,
        };
        match item {
            Item::TypeDecl(td) => {
                if let TypeExpr::Mapped(map) = &td.ty
                    && td.tparams.iter().any(|p| p.name == map.binder)
                {
                    diags.push(syntax::mapping(
                        file,
                        map.line,
                        map.key_span,
                        syntax::MAP_BINDER,
                    ));
                    return;
                }
                resolver.types.insert(td.name.clone(), td.clone());
            }
            Item::EnumDecl(ed) => {
                resolver.enums.insert(
                    ed.name.clone(),
                    ed.variants.iter().map(|v| v.name.clone()).collect(),
                );
            }
            _ => {}
        }
    }
    let mut walk = Annotations(
        |ty: &mut TypeExpr| {
            if diags.is_empty()
                && let Err(reason) = resolver.resolve(ty, 0)
            {
                let (line, span) = resolver.location;
                diags.push(syntax::mapping(file, line, span, &reason));
            }
        },
        |_: &mut crate::ast::Expr| {},
    );
    for item in &mut program.items {
        walk.item(item);
    }
}

impl Resolver {
    fn charge(&mut self, depth: usize) -> Result<()> {
        self.reserve(1)?;
        if depth >= MAX_PARSE_DEPTH {
            return Err(syntax::MAP_LIMIT.into());
        }
        Ok(())
    }

    fn reserve(&mut self, count: usize) -> Result<()> {
        self.visits = self.visits.saturating_add(count);
        if self.visits > MAX_WORK {
            return Err(syntax::MAP_LIMIT.into());
        }
        Ok(())
    }

    fn resolve(&mut self, ty: &mut TypeExpr, depth: usize) -> Result<()> {
        match ty {
            TypeExpr::Mapped(map) => *ty = self.mapping(map, depth)?,
            TypeExpr::Named { path, args } if path.len() == 1 => {
                let name = &path[0];
                if let Some(td) = self.types.get(name)
                    && matches!(td.ty, TypeExpr::Mapped(_))
                    && !td.tparams.is_empty()
                {
                    *ty = self.instantiate(name, args, depth)?;
                } else {
                    children(ty, |child| self.resolve(child, depth + 1))?;
                }
            }
            _ => children(ty, |child| self.resolve(child, depth + 1))?,
        }
        Ok(())
    }

    fn instantiate(&mut self, name: &str, args: &[TypeArg], depth: usize) -> Result<TypeExpr> {
        self.charge(depth)?;
        let key = format!("{name}:{args:?}");
        if let Some((_, cost)) = self.cache.get(&key) {
            self.reserve(*cost)?;
            return Ok(self.cache[&key].0.clone());
        }
        let td = &self.types[name];
        if let TypeExpr::Mapped(map) = &td.ty {
            self.location = (map.line, map.span);
        }
        if !self.active.insert(key.clone()) {
            return Err(syntax::MAP_LIMIT.into());
        }
        let params = arguments(td, args)?;
        let mut ty = td.ty.clone();
        #[cfg(test)]
        {
            self.expansions += 1;
        }
        substitute(&mut ty, &params)?;
        self.resolve(&mut ty, depth + 1)?;
        self.active.remove(&key);
        let cost = weight(&mut ty)?;
        self.reserve(cost)?;
        self.cache.insert(key, (ty.clone(), cost));
        Ok(ty)
    }

    fn domain(&mut self, ty: &TypeExpr, depth: usize) -> Result<TypeExpr> {
        self.charge(depth)?;
        match ty {
            TypeExpr::Named { path, args }
                if path.len() == 1 && self.types.contains_key(&path[0]) =>
            {
                let resolved = self.instantiate(&path[0], args, depth + 1)?;
                self.domain(&resolved, depth + 1)
            }
            TypeExpr::Mapped(map) => self.mapping(map, depth + 1),
            _ => Ok(ty.clone()),
        }
    }

    fn mapping(&mut self, map: &Mapping, depth: usize) -> Result<TypeExpr> {
        self.location = (map.line, map.span);
        self.charge(depth)?;
        let domain = self.domain(&map.domain, depth + 1)?;
        self.location = (map.line, map.span);
        if map.keyof {
            return self.project_record(map, domain, depth);
        }
        if matches!(&domain, TypeExpr::Named { path, args } if path == &["text"] && args.is_empty())
        {
            return open(map, Vec::new(), &map.value, false);
        }
        let fields = self.finite(map, &domain, depth + 1)?;
        self.finish(map, fields, depth)
    }

    fn project_record(
        &mut self,
        map: &Mapping,
        domain: TypeExpr,
        depth: usize,
    ) -> Result<TypeExpr> {
        match domain {
            TypeExpr::Record(fields) => self.finish(map, fields, depth),
            TypeExpr::Indexed { fields, index } => open(map, fields, &index.value, index.readonly),
            _ => Err(syntax::MAP_VALUE.into()),
        }
    }

    fn finish(
        &mut self,
        map: &Mapping,
        mut fields: Vec<RecordFieldDecl>,
        depth: usize,
    ) -> Result<TypeExpr> {
        if fields.len() > MAX_FIELDS {
            return Err(syntax::MAP_LIMIT.into());
        }
        project(map, &mut fields)?;
        for field in &mut fields {
            self.resolve(&mut field.ty, depth + 1)?;
        }
        Ok(TypeExpr::Record(fields))
    }

    fn finite(
        &mut self,
        map: &Mapping,
        domain: &TypeExpr,
        depth: usize,
    ) -> Result<Vec<RecordFieldDecl>> {
        let mut keys = BTreeMap::new();
        self.keys(domain, &mut keys, depth)?;
        self.reserve(keys.len().saturating_mul(weight(&mut map.value.clone())?))?;
        Ok(keys
            .into_iter()
            .map(|(name, key_span)| RecordFieldDecl {
                name,
                key_span,
                key_line: map.line,
                projected: None,
                optional: false,
                ty: map.value.clone(),
                default: None,
            })
            .collect())
    }

    fn keys(
        &mut self,
        ty: &TypeExpr,
        out: &mut BTreeMap<String, Span>,
        depth: usize,
    ) -> Result<()> {
        self.charge(depth)?;
        match ty {
            TypeExpr::Literal(LiteralType::Text(name), span) => {
                out.insert(name.clone(), *span);
            }
            TypeExpr::Union(parts) => {
                for part in parts {
                    self.keys(part, out, depth + 1)?;
                }
            }
            TypeExpr::Named { path, args } if path.len() == 1 && args.is_empty() => {
                let name = &path[0];
                if let Some(variants) = self.enums.get(name) {
                    out.extend(variants.iter().map(|v| (v.clone(), self.location.1)));
                } else if self.types.contains_key(name) {
                    let inner = self.domain(ty, depth + 1)?;
                    self.keys(&inner, out, depth + 1)?;
                } else {
                    return Err(syntax::MAP_DOMAIN.into());
                }
            }
            _ => return Err(syntax::MAP_DOMAIN.into()),
        }
        if out.len() > MAX_FIELDS {
            return Err(syntax::MAP_LIMIT.into());
        }
        Ok(())
    }
}

// Charge a node per type and per 64 bytes of key or literal data. Cached
// shapes still allocate when materialized in a distinct annotation.
fn weight(ty: &mut TypeExpr) -> Result<usize> {
    let mut cost = 1 + match ty {
        TypeExpr::Literal(LiteralType::Text(text), _) => text.len() / 64,
        TypeExpr::Named { path, .. } => path.iter().map(|name| name.len() / 64).sum(),
        TypeExpr::Record(fields) | TypeExpr::Indexed { fields, .. } => {
            fields.iter().map(|f| f.name.len() / 64).sum()
        }
        _ => 0,
    };
    children(ty, |inner| {
        cost += weight(inner)?;
        if cost > MAX_WORK {
            return Err(syntax::MAP_LIMIT.into());
        }
        Ok(())
    })?;
    Ok(cost)
}

fn arguments(td: &TypeDecl, args: &[TypeArg]) -> Result<Params> {
    if td.tparams.len() != args.len() {
        return Err(syntax::MAP_ARGUMENTS.into());
    }
    td.tparams
        .iter()
        .zip(args)
        .map(|(param, arg)| match arg {
            TypeArg::Type(t) if param.value_ty.is_none() => Ok((param.name.clone(), t.clone())),
            _ => Err(syntax::MAP_ARGUMENTS.into()),
        })
        .collect()
}

fn substitute(ty: &mut TypeExpr, params: &Params) -> Result<()> {
    if let TypeExpr::Named { path, args } = ty
        && args.is_empty()
        && let [name] = path.as_slice()
        && let Some(bound) = params.get(name)
    {
        *ty = bound.clone();
        return Ok(());
    }
    children(ty, |child| substitute(child, params))
}

fn type_argument(arg: &mut TypeArg) -> Option<&mut TypeExpr> {
    match arg {
        TypeArg::Type(t) => Some(t),
        _ => None,
    }
}

fn children(ty: &mut TypeExpr, mut visit: impl FnMut(&mut TypeExpr) -> Result<()>) -> Result<()> {
    match ty {
        TypeExpr::Mapped(map) => {
            visit(&mut map.domain)?;
            visit(&mut map.value)?;
        }
        TypeExpr::Named { args, .. } => args
            .iter_mut()
            .filter_map(type_argument)
            .try_for_each(visit)?,
        TypeExpr::Indexed { fields, index } => {
            visit(&mut index.value)?;
            fields.iter_mut().try_for_each(|f| visit(&mut f.ty))?;
        }
        TypeExpr::Record(fields) => fields.iter_mut().try_for_each(|f| visit(&mut f.ty))?,
        other => other_children(other, visit)?,
    }
    Ok(())
}

fn other_children(
    ty: &mut TypeExpr,
    mut visit: impl FnMut(&mut TypeExpr) -> Result<()>,
) -> Result<()> {
    match ty {
        TypeExpr::Optional(base)
        | TypeExpr::List(base)
        | TypeExpr::Array { elem: base, .. }
        | TypeExpr::Check { base, .. }
        | TypeExpr::Limits { base, .. } => visit(base)?,
        TypeExpr::Union(parts) | TypeExpr::Intersection(parts) => {
            parts.iter_mut().try_for_each(visit)?;
        }
        TypeExpr::Fn { params, ret } => {
            params.iter_mut().try_for_each(&mut visit)?;
            if let Some(r) = ret {
                visit(&mut r.ok_ty)?;
                r.err_ty.iter_mut().try_for_each(visit)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn open(
    map: &Mapping,
    mut fields: Vec<RecordFieldDecl>,
    value: &TypeExpr,
    readonly: bool,
) -> Result<TypeExpr> {
    if map.remap.is_some() {
        return Err(syntax::OPEN_REMAP.into());
    }
    project(map, &mut fields)?;
    let value = projected(&map.value, map, value)?;
    Ok(TypeExpr::Indexed {
        fields,
        index: Box::new(TextIndex {
            readonly: map.readonly.unwrap_or(readonly),
            binder: map.binder.clone(),
            span: map.span,
            line: map.line,
            value,
        }),
    })
}

fn projected(template: &TypeExpr, map: &Mapping, input: &TypeExpr) -> Result<TypeExpr> {
    if let TypeExpr::Array { elem, dims } = template
        && matches!(dims.as_slice(), [ArrayDim::Named(key)] if key == &map.binder)
    {
        if !map.keyof || **elem != map.domain {
            return Err(syntax::MAP_VALUE.into());
        }
        return Ok(input.clone());
    }
    let mut result = template.clone();
    children(&mut result, |child| {
        *child = projected(child, map, input)?;
        Ok(())
    })?;
    Ok(result)
}

fn project(map: &Mapping, fields: &mut [RecordFieldDecl]) -> Result<()> {
    let mut names = BTreeSet::new();
    let marker = format!("{{{}}}", map.binder);
    let mut remaining = crate::parser::MAX_SOURCE_BYTES;
    for f in fields {
        if let Some(template) = &map.remap {
            if template.replace(&marker, "").contains(['{', '}']) {
                return Err(syntax::MAP_REMAP.into());
            }
            let size = template.len().saturating_add(
                template
                    .matches(&marker)
                    .count()
                    .saturating_mul(f.name.len()),
            );
            remaining = remaining.checked_sub(size).ok_or(syntax::MAP_LIMIT)?;
            f.name = template.replace(&marker, &f.name);
            if !names.insert(f.name.clone()) {
                return Err(syntax::duplicate_projection(&f.name));
            }
        }
        f.ty = projected(&map.value, map, &f.ty)?;
        f.default = None;
        f.optional = map.optional.unwrap_or(f.optional);
        f.projected = Some(map.readonly.or(f.projected).unwrap_or(false));
    }
    Ok(())
}

#[test]
fn repeated_substitution_is_cached_per_domain() {
    let source = "type Patch<T> = { [k in keyof T]?: T[k] }\ntype Row = { id: int }\ntype Other = { id: text }";
    let parsed = crate::parse(source, "types.prpl");
    assert!(parsed.diags.is_empty());
    let mut resolver = Resolver::default();
    for (name, td) in crate::aliases::declarations(&parsed.program) {
        resolver.types.insert(name.to_owned(), td.clone());
    }
    let apply = |ctx: &mut Resolver, name: &str| {
        ctx.instantiate(
            "Patch",
            &[TypeArg::Type(TypeExpr::Named {
                path: vec![name.into()],
                args: Vec::new(),
            })],
            0,
        )
        .unwrap()
    };
    let first = apply(&mut resolver, "Row");
    let start = resolver.expansions;
    assert!(start > 0);
    for _ in 0..100 {
        assert_eq!(apply(&mut resolver, "Row"), first);
    }
    assert_eq!(resolver.expansions, start);
    assert_ne!(apply(&mut resolver, "Other"), first);
    assert!(resolver.expansions > start);
}
