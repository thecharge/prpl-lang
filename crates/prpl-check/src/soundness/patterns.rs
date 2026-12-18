//! Infer local binding types from record and list patterns.
use super::SoundTy;
use prpl_syntax::ast::{ListPatItem, Pattern, RecPatField};
use std::collections::BTreeMap;

type Bindings = BTreeMap<String, SoundTy>;

/// Introduce every named part of the pattern into the current lexical scope.
pub(super) fn bind_pattern(env: &mut super::LocalBindings, pattern: &Pattern, ty: SoundTy) {
    match pattern {
        Pattern::Ident(name) => bind_name(env, name, ty),
        Pattern::Record(fields) => bind_record(env, fields, &ty),
        Pattern::List(items) => bind_list(env, items, ty),
    }
}

fn bind_name(env: &mut super::LocalBindings, name: &str, ty: SoundTy) {
    if name != "_" {
        env.insert(name.to_owned(), ty);
    }
}

fn bind_record(env: &mut super::LocalBindings, pattern: &[RecPatField], ty: &SoundTy) {
    let fields = match ty {
        SoundTy::AppliedRecord(inner, _) => return bind_record(env, pattern, inner),
        SoundTy::Record { fields, .. } => Some(fields),
        _ => None,
    };
    for field in pattern {
        match field {
            RecPatField::Field { name, pat, default } => {
                let declared = fields.and_then(|map| map.get(name));
                // The default can supply a different type when the field is absent.
                let ty = match declared {
                    Some(SoundTy::Optional(_)) if default.is_some() => SoundTy::Unknown,
                    Some(ty) => ty.clone(),
                    None => SoundTy::Unknown,
                };
                bind_pattern(env, pat, ty);
            }
            RecPatField::Rest(name) => {
                let ty = fields.map_or(SoundTy::Unknown, |fields| record_rest(pattern, fields));
                bind_name(env, name, ty);
            }
        }
    }
}

fn record_rest(pattern: &[RecPatField], fields: &Bindings) -> SoundTy {
    let mut remaining = fields.clone();
    for field in pattern {
        if let RecPatField::Field { name, .. } = field {
            remaining.remove(name);
        }
    }
    SoundTy::Record {
        name: None,
        fields: remaining,
        nominal: false,
    }
}

fn bind_list(env: &mut super::LocalBindings, items: &[ListPatItem], ty: SoundTy) {
    let element = match ty {
        SoundTy::List(inner) => *inner,
        _ => SoundTy::Unknown,
    };
    for item in items {
        match item {
            ListPatItem::Item { pat, default } => {
                let ty = if default.is_some() {
                    SoundTy::Unknown
                } else {
                    element.clone()
                };
                bind_pattern(env, pat, ty);
            }
            ListPatItem::Rest(name) => {
                bind_name(env, name, SoundTy::List(Box::new(element.clone())));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bindings, SoundTy, bind_pattern};
    use prpl_syntax::ast::{Item, Stmt};

    #[test]
    fn only_a_default_can_replace_an_optional_value() {
        let optional = SoundTy::Optional(Box::new(SoundTy::Text));
        let ty = SoundTy::Record {
            name: None,
            fields: Bindings::from([("label".into(), optional.clone())]),
            nominal: false,
        };
        for (binding, expected) in [("label", optional), ("label = false", SoundTy::Unknown)] {
            let source = format!("let {{ {binding} }} = row");
            let parsed = prpl_syntax::parse(&source, "row.prpl");
            assert!(parsed.diags.is_empty());
            let Item::Stmt(Stmt::Let { pat, .. }) = &parsed.program.items[0] else {
                panic!("expected a let pattern");
            };
            let mut env = super::super::LocalBindings::default();
            bind_pattern(&mut env, pat, ty.clone());
            assert_eq!(env.get("label"), Some(&expected));
        }
    }

    #[test]
    fn nested_patterns_keep_the_unconsumed_fields_and_list_element_type() {
        let parsed = prpl_syntax::parse("let { tags: [tag, ...more], ...rest } = row", "row.prpl");
        assert!(parsed.diags.is_empty());
        let Item::Stmt(Stmt::Let { pat, .. }) = &parsed.program.items[0] else {
            panic!("expected a let pattern");
        };
        let list = SoundTy::List(Box::new(SoundTy::Text));
        let ty = SoundTy::Record {
            name: None,
            fields: Bindings::from([
                ("tags".into(), list.clone()),
                ("online".into(), SoundTy::Bool),
            ]),
            nominal: false,
        };
        let mut env = super::super::LocalBindings::default();
        bind_pattern(&mut env, pat, ty);
        assert_eq!(env.get("tag"), Some(&SoundTy::Text));
        assert_eq!(env.get("more"), Some(&list));
        let Some(SoundTy::Record { fields, .. }) = env.get("rest") else {
            panic!("expected a record for rest");
        };
        assert_eq!(*fields, Bindings::from([("online".into(), SoundTy::Bool)]));
    }
}
