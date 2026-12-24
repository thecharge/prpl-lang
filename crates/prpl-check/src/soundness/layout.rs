use super::CanonicalRecordLayout;
use prpl_syntax::ast::{Item, Program, TypeArg, TypeDecl, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

/// Compute canonical `(alignment DESC, name ASC)` layout for structural records
/// and preserve exact declared order for `@pack`/`@align` nominal records (`S-TYP-6`, `S-TYP-7`).
pub fn compute_record_layouts(program: &Program) -> BTreeMap<String, CanonicalRecordLayout> {
    let mut raw_records: BTreeMap<String, (&TypeDecl, bool)> = BTreeMap::new();
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::TypeDecl(td) => {
                let nominal = td
                    .decorators
                    .iter()
                    .any(|d| matches!(d.name.as_str(), "pack" | "align"));
                let mut refs = BTreeSet::new();
                collect_type_refs(&td.ty, &mut refs);
                edges.insert(td.name.clone(), refs);
                if matches!(td.ty, TypeExpr::Record(_)) {
                    raw_records.insert(td.name.clone(), (td, nominal));
                }
            }
            Item::EnumDecl(ed) => {
                let mut refs = BTreeSet::new();
                for v in &ed.variants {
                    for f in &v.fields {
                        collect_type_refs(f, &mut refs);
                    }
                }
                edges.insert(ed.name.clone(), refs);
            }
            _ => {}
        }
    }

    let recursive = find_recursive_types(&edges);
    let mut layouts = BTreeMap::new();
    for (name, (td, is_nominal)) in raw_records {
        let TypeExpr::Record(fields) = &td.ty else {
            continue;
        };
        let mut field_order: Vec<(usize, String)> = fields
            .iter()
            .map(|f| (type_alignment(&f.ty), f.name.clone()))
            .collect();
        if !is_nominal {
            // Canonical structural layout: (alignment DESC, name ASC).
            field_order.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        }
        layouts.insert(
            name.clone(),
            CanonicalRecordLayout {
                name: name.clone(),
                is_nominal,
                field_order: field_order.into_iter().map(|(_, n)| n).collect(),
                needs_boxing: recursive.contains(&name),
            },
        );
    }
    layouts
}

/// Detect recursive enum and record types requiring automatic slot boxing (`S-MEM-13`).
pub fn detect_recursive_types(program: &Program) -> BTreeSet<String> {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::TypeDecl(td) => {
                let mut refs = BTreeSet::new();
                collect_type_refs(&td.ty, &mut refs);
                edges.insert(td.name.clone(), refs);
            }
            Item::EnumDecl(ed) => {
                let mut refs = BTreeSet::new();
                for v in &ed.variants {
                    for f in &v.fields {
                        collect_type_refs(f, &mut refs);
                    }
                }
                edges.insert(ed.name.clone(), refs);
            }
            _ => {}
        }
    }
    find_recursive_types(&edges)
}

fn find_recursive_types(edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    let mut rec = BTreeSet::new();
    for start in edges.keys() {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<&str> = edges
            .get(start)
            .into_iter()
            .flat_map(|s| s.iter().map(String::as_str))
            .collect();
        while let Some(cur) = stack.pop() {
            if cur == start {
                rec.insert(start.clone());
                break;
            }
            if seen.insert(cur)
                && let Some(nexts) = edges.get(cur)
            {
                stack.extend(nexts.iter().map(String::as_str));
            }
        }
    }
    rec
}

fn collect_type_refs(ty: &TypeExpr, out: &mut BTreeSet<String>) {
    match ty {
        TypeExpr::Named { path, args } => collect_named_refs(path, args, out),
        TypeExpr::List(i) | TypeExpr::Optional(i) | TypeExpr::Array { elem: i, .. } => {
            collect_type_refs(i, out);
        }
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => {
            collect_type_refs(base, out);
        }
        TypeExpr::Union(v) | TypeExpr::Intersection(v) => {
            for t in v {
                collect_type_refs(t, out);
            }
        }
        TypeExpr::Mapped(map) => {
            collect_type_refs(&map.domain, out);
            collect_type_refs(&map.value, out);
        }
        TypeExpr::Literal(..) => {}
        TypeExpr::Record(fields) | TypeExpr::Indexed { fields, .. } => {
            if let TypeExpr::Indexed { index, .. } = ty {
                collect_type_refs(&index.value, out);
            }
            for f in fields {
                collect_type_refs(&f.ty, out);
            }
        }
        TypeExpr::Fn { params, ret } => {
            for p in params {
                collect_type_refs(p, out);
            }
            if let Some(r) = ret {
                collect_type_refs(&r.ok_ty, out);
                if let Some(e) = &r.err_ty {
                    collect_type_refs(e, out);
                }
            }
        }
    }
}

fn type_alignment(ty: &TypeExpr) -> usize {
    match ty {
        TypeExpr::Named { path, .. } => match path.last().map(String::as_str) {
            Some("bool" | "u8" | "i8") => 1,
            Some("u16" | "i16" | "f16" | "bf16") => 2,
            Some("u32" | "i32" | "f32") => 4,
            _ => 8,
        },
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => type_alignment(base),
        _ => 8,
    }
}

fn collect_named_refs(
    path: &[String],
    args: &[prpl_syntax::ast::TypeArg],
    out: &mut BTreeSet<String>,
) {
    if let Some(last) = path.last() {
        out.insert(last.clone());
    }
    for a in args {
        if let TypeArg::Type(inner) = a {
            collect_type_refs(inner, out);
        }
    }
}
