//! Resolve named record compositions to ordered fields before checking or lowering.
use crate::ast::{Item, Program, RecordFieldDecl, TypeArg, TypeDecl, TypeExpr};
use crate::parser::MAX_PARSE_DEPTH;
use prpl_diag::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default)]
struct Fields<'a> {
    named: Vec<&'a RecordFieldDecl>,
    index: Option<&'a crate::ast::TextIndex>,
}

impl Fields<'_> {
    fn materialize(self) -> TypeExpr {
        let fields = self.named.into_iter().cloned().collect();
        match self.index {
            None => TypeExpr::Record(fields),
            Some(index) => TypeExpr::Indexed {
                fields,
                index: Box::new(index.clone()),
            },
        }
    }
}

fn declaration(item: &Item) -> Option<&TypeDecl> {
    match item {
        Item::TypeDecl(td) => Some(td),
        Item::Export { item, .. } => declaration(item),
        _ => None,
    }
}

fn is_composition(ty: &TypeExpr) -> bool {
    matches!(ty, TypeExpr::Intersection(_))
        || matches!(ty, TypeExpr::Named { path, .. } if matches!(path.as_slice(), [name] if name == "Omit"))
}

struct Resolver<'a> {
    types: BTreeMap<&'a str, &'a TypeDecl>,
    cache: BTreeMap<&'a str, Fields<'a>>,
    visiting: BTreeSet<&'a str>,
}

impl<'a> Resolver<'a> {
    fn named(&mut self, name: &'a str) -> Result<Fields<'a>, String> {
        if let Some(fields) = self.cache.get(name) {
            return Ok(fields.clone());
        }
        let td = self
            .types
            .get(name)
            .ok_or_else(|| prpl_diag::syntax::unknown_record(name))?;
        if !td.tparams.is_empty() {
            return Err(prpl_diag::syntax::generic_record(name));
        }
        if self.visiting.len() >= MAX_PARSE_DEPTH || !self.visiting.insert(name) {
            return Err(prpl_diag::syntax::cyclic_record(name));
        }
        let result = self.fields(&td.ty);
        self.visiting.remove(name);
        let fields = result?;
        self.cache.insert(name, fields.clone());
        Ok(fields)
    }

    fn fields(&mut self, ty: &'a TypeExpr) -> Result<Fields<'a>, String> {
        match ty {
            TypeExpr::Record(fields) => Ok(Fields {
                named: fields.iter().collect(),
                index: None,
            }),
            TypeExpr::Indexed { fields, index } => Ok(Fields {
                named: fields.iter().collect(),
                index: Some(index),
            }),
            TypeExpr::Intersection(parts) => self.combine(parts),
            TypeExpr::Named { path, args } => match path.as_slice() {
                [name] if name == "Omit" => self.omit(args),
                [name] if args.is_empty() => self.named(name),
                _ => Err(prpl_diag::syntax::CONCRETE_RECORD_REQUIRED.into()),
            },
            _ => Err(prpl_diag::syntax::RECORD_REQUIRED.into()),
        }
    }

    fn combine(&mut self, parts: &'a [TypeExpr]) -> Result<Fields<'a>, String> {
        let mut ordered = Fields::default();
        let mut positions = BTreeMap::new();
        for part in parts {
            let resolved = self.fields(part)?;
            if let Some(index) = resolved.index
                && let Some(previous) = ordered.index.replace(index)
                && previous.value != index.value
            {
                return Err(prpl_diag::syntax::CONFLICTING_INDEXES.into());
            }
            for field in resolved.named {
                let position = positions.entry(&field.name).or_insert(ordered.named.len());
                if *position == ordered.named.len() {
                    ordered.named.push(field);
                } else {
                    ordered.named[*position] = field;
                }
            }
        }
        Ok(ordered)
    }

    fn omit(&mut self, args: &'a [TypeArg]) -> Result<Fields<'a>, String> {
        let [TypeArg::Type(base), TypeArg::Type(keys)] = args else {
            return Err(prpl_diag::syntax::OMIT_ARGUMENTS.into());
        };
        let mut fields = self.fields(base)?;
        let mut excluded = BTreeSet::new();
        let keys = match keys {
            TypeExpr::Union(keys) => keys.as_slice(),
            one => std::slice::from_ref(one),
        };
        let names: BTreeSet<_> = fields
            .named
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        for key in keys {
            let TypeExpr::Named { path, args } = key else {
                return Err(prpl_diag::syntax::OMIT_KEY.into());
            };
            let [name] = path.as_slice() else {
                return Err(prpl_diag::syntax::OMIT_KEY.into());
            };
            if !args.is_empty() || !names.contains(name.as_str()) {
                return Err(prpl_diag::syntax::unknown_omit_field(name));
            }
            excluded.insert(name.as_str());
        }
        fields
            .named
            .retain(|field| !excluded.contains(field.name.as_str()));
        Ok(fields)
    }
}

pub(crate) fn expand(program: &mut Program, file: &str, diags: &mut Vec<Diagnostic>) {
    let declarations = program.items.iter().filter_map(declaration);
    if !declarations.clone().any(|td| is_composition(&td.ty)) {
        return;
    }
    let mut resolver = Resolver {
        types: declarations
            .clone()
            .map(|td| (td.name.as_str(), td))
            .collect(),
        cache: BTreeMap::new(),
        visiting: BTreeSet::new(),
    };
    let mut expanded = BTreeMap::new();
    for td in declarations.filter(|td| is_composition(&td.ty)) {
        // Preserve abstract intersections for tools that inspect unresolved package signatures.
        if let TypeExpr::Intersection(parts) = &td.ty
            && parts.iter().all(|part| matches!(part, TypeExpr::Named { path, args }
                if args.is_empty() && path.last().is_some_and(|name| !resolver.types.contains_key(name.as_str()))))
        {
            continue;
        }
        match resolver.fields(&td.ty) {
            Ok(fields) => {
                expanded.insert(td.name.clone(), fields.materialize());
            }
            Err(msg) => diags.push(prpl_diag::syntax::record_composition(file, td.line, msg)),
        }
    }
    for item in &mut program.items {
        let item = match item {
            Item::Export { item, .. } => item.as_mut(),
            other => other,
        };
        if let Item::TypeDecl(td) = item
            && let Some(fields) = expanded.remove(&td.name)
        {
            td.ty = fields;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn override_preserves_field_order_and_replaces_the_whole_definition() {
        let src = "type Source = { id: int = 2, hidden: bool, tag: int }\ntype Out = { ...Omit<Source, hidden |\n tag\n>, extra: bool, id?: text }";
        let result = parse(src, "record.prpl");
        assert!(result.diags.is_empty(), "{:?}", result.diags);
        let ty = &declaration(&result.program.items[1]).unwrap().ty;
        let TypeExpr::Record(fields) = ty else {
            panic!("expected record fields")
        };
        assert_eq!(
            fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["id", "extra"]
        );
        assert!(fields[0].optional);
        assert!(fields[0].default.is_none());
        assert_eq!(
            fields[0].guard_scalar(),
            Some(crate::ast::GuardScalar::Text)
        );
    }

    #[test]
    fn exported_compositions_preserve_scalar_field_shapes() {
        use crate::ast::GuardScalar::{Bool, Float, Int, Text};
        let source = "export type Base = { a: int, b: float, c: text, d: bool }\nexport type View = { ...Base, extra: int[], unit: float<m>, qualified: pkg.T }";
        let result = parse(source, "export.prpl");
        assert!(result.diags.is_empty(), "{:?}", result.diags);
        let ty = &declaration(&result.program.items[1]).unwrap().ty;
        let TypeExpr::Record(fields) = ty else {
            panic!("expected exported fields")
        };
        assert_eq!(
            fields
                .iter()
                .map(RecordFieldDecl::guard_scalar)
                .collect::<Vec<_>>(),
            [
                Some(Int),
                Some(Float),
                Some(Text),
                Some(Bool),
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn diagnoses_invalid_sources_and_key_lists() {
        for (src, message) in [
            (
                "type A = { id: int }\ntype B = { ...A<int> }",
                "concrete record",
            ),
            ("type A = { ...Missing }", "unknown record Missing"),
            ("type A = { ...A }", "cyclic"),
            ("type A = { ...int[] }", "expected a record"),
            ("type A<T> = { x: T }\ntype B = { ...A }", "generic A"),
            ("type A = { ...pkg.Record }", "concrete record"),
            ("type A = Omit<{id: int}, id[]>", "plain field name"),
            ("type A = Omit<{id: int}, pkg.id>", "plain field name"),
            ("type A = Omit<{id: int}, typo>", "unknown Omit field typo"),
            ("type A = Omit<{id: int}>", "Omit expects a record"),
        ] {
            assert!(
                parse(src, "record.prpl")
                    .diags
                    .iter()
                    .any(|d| d.message.contains(message)),
                "{src}"
            );
        }
    }
}
