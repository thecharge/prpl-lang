//! Scalar constraints retained on an open record's storage location.
use crate::aliases::resolve_simple;
use crate::ast::{LiteralType, TypeDecl, TypeExpr};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A required field carrying a distinct literal on each variant, in union order.
#[derive(Clone, Debug)]
pub struct Discriminator {
    /// Name common to every variant.
    pub name: String,
    /// One exact value per variant.
    pub tags: Vec<LiteralType>,
}

impl Discriminator {
    /// Find a field suitable for choosing exactly one validator.
    pub fn resolve<'a>(
        members: &'a [TypeExpr],
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
    ) -> Option<Self> {
        let rows = members
            .iter()
            .map(|member| match resolve_simple(member, &lookup)? {
                TypeExpr::Record(fields) => Some(fields),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        for field in *rows.first()? {
            let mut tags = Vec::new();
            for fields in &rows {
                let Some(f) = fields.iter().find(|f| f.name == field.name && !f.optional) else {
                    break;
                };
                let Some(TypeExpr::Literal(tag, _)) = resolve_simple(&f.ty, &lookup) else {
                    break;
                };
                if tags.contains(tag) {
                    break;
                }
                tags.push(tag.clone());
            }
            if tags.len() == rows.len() {
                return Some(Self {
                    name: field.name.clone(),
                    tags,
                });
            }
        }
        None
    }
}

/// One alternative accepted for a present dictionary entry.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Entry {
    /// An exact tag or value.
    Literal(LiteralType),
    /// An integer.
    Int,
    /// A floating-point value.
    Float,
    /// Any text.
    Text,
    /// Either truth value.
    Bool,
    /// An explicit null.
    Null,
}

impl Entry {
    /// Scalar alternatives use exact input kinds in unions and dictionaries.
    #[must_use]
    pub fn primitive(name: &str) -> Option<Self> {
        Some(match name {
            "int" => Self::Int,
            "bool" => Self::Bool,
            "text" => Self::Text,
            "float" => Self::Float,
            "null" => Self::Null,
            _ => return None,
        })
    }
}

/// Resolved rules used by both assignment engines. Absence is distinct from null.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordContract {
    /// Constraints for named fields, including any narrower literal tags.
    pub fields: BTreeMap<String, Vec<Entry>>,
    /// Allowed alternatives for other keys.
    pub index: Vec<Entry>,
    /// Keys that must be present in a complete validated record.
    pub required: Vec<String>,
}

impl RecordContract {
    /// Resolve an inline or aliased text dictionary.
    pub fn resolve<'a>(
        ty: &'a TypeExpr,
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
    ) -> Option<Arc<Self>> {
        let TypeExpr::Indexed { fields, index } = resolve_simple(ty, &lookup)? else {
            return None;
        };
        let compile = |ty| entries(ty, &lookup, 0, &mut 4096);
        let required = fields
            .iter()
            .filter(|f| !f.optional && f.default.is_none())
            .map(|f| f.name.clone())
            .collect();
        let fields = fields
            .iter()
            .map(|f| (f.name.clone(), compile(&f.ty)))
            .collect();
        Some(Arc::new(Self {
            fields,
            required,
            index: compile(&index.value),
        }))
    }

    /// The named type takes precedence after declaration compatibility checking.
    pub fn for_key(&self, key: &str) -> &[Entry] {
        self.fields.get(key).unwrap_or(&self.index)
    }
}

fn entries<'a>(
    ty: &'a TypeExpr,
    lookup: &impl Fn(&str) -> Option<&'a TypeDecl>,
    depth: usize,
    fuel: &mut usize,
) -> Vec<Entry> {
    if depth >= crate::parser::MAX_PARSE_DEPTH || *fuel == 0 {
        return Vec::new();
    }
    *fuel -= 1;
    let ty = resolve_simple(ty, lookup).unwrap_or(ty);
    match ty {
        TypeExpr::Union(items) => items
            .iter()
            .flat_map(|t| entries(t, lookup, depth + 1, fuel))
            .collect(),
        TypeExpr::Optional(inner) => {
            let mut values = entries(inner, lookup, depth + 1, fuel);
            values.push(Entry::Null);
            values
        }
        TypeExpr::Literal(value, _) => vec![Entry::Literal(value.clone())],
        TypeExpr::Named { path, args } if args.is_empty() => path
            .last()
            .and_then(|name| Entry::primitive(name))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}
