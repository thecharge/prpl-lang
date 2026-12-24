//! Derive the reference tables and editor expectations from the standard library.
use prpl_lsp::features::{build_completions, build_hover};
use prpl_stdlib::{BUILTINS, STD_MODULES, core_type_members, std_module_members};
use std::collections::BTreeMap;
use std::fmt::Write as _;

fn names<'a>(members: impl Iterator<Item = &'a str>) -> String {
    members
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn reference(examples: &str, recipes: &str) -> String {
    let mut types = String::new();
    for ty in ["text", "list", "int", "float", "bool", "record"] {
        let members = core_type_members(ty);
        let group = |method| {
            names(
                members
                    .iter()
                    .filter(|m| m.is_method == method)
                    .map(|m| m.name),
            )
        };
        let methods = members
            .iter()
            .filter(|m| m.is_method)
            .map(|m| m.name)
            .collect::<Vec<_>>();
        let mut rows = methods.chunks(10);
        let first = names(rows.next().unwrap_or_default().iter().copied());
        writeln!(types, "| `{ty}` | {} | {first} |", group(false)).unwrap();
        for row in rows {
            writeln!(types, "| `{ty}` | | {} |", names(row.iter().copied())).unwrap();
        }
    }
    let mut modules = String::new();
    for module in STD_MODULES {
        let short = module.path.strip_prefix("std/").unwrap();
        let all: Vec<&str> = std_module_members(short)
            .iter()
            .map(|member| member.name)
            .collect();
        let mark = |ok: bool| if ok { "Yes" } else { "-" };
        let embedded = if short == "stats" {
            names(
                all.iter()
                    .copied()
                    .filter(|name| module.member_targets(name).is_some_and(|t| t.embedded)),
            )
        } else {
            mark(module.targets.embedded && short != "iso").to_owned()
        };
        let gpu_ok = short == "bits";
        let compat = format!(
            "{} | {} | {} | {} | {} | {}",
            mark(true),
            mark(module.targets.native),
            mark(module.targets.native),
            mark(module.targets.wasm),
            mark(gpu_ok),
            embedded,
        );
        let mut rows = all.chunks(12);
        let first = names(rows.next().unwrap_or_default().iter().copied());
        writeln!(
            modules,
            "| `{}` | {} | {compat} | {first} |",
            module.path,
            module.capability.unwrap_or("None")
        )
        .unwrap();
        for row in rows {
            writeln!(
                modules,
                "| `{}` | | | | | | | | {} |",
                module.path,
                names(row.iter().copied())
            )
            .unwrap();
        }
    }
    prpl_config::lessons::builtin_reference(examples, &types, &modules, recipes)
}

#[test]
fn editor_catalog_matches_executable_signatures() {
    let docs = BTreeMap::new();
    let items = build_completions(&docs);
    for builtin in BUILTINS {
        let matching = items
            .iter()
            .filter(|i| i["label"] == builtin.name && i["kind"] == 3)
            .collect::<Vec<_>>();
        assert_eq!(matching.len(), 1, "{}", builtin.name);
        assert_eq!(
            matching[0]["detail"],
            format!("builtin {}", builtin.signature)
        );
        let hover = build_hover(builtin.name, &docs, &[]).unwrap();
        assert!(
            hover["contents"]["value"]
                .as_str()
                .unwrap()
                .contains(builtin.signature)
        );
    }
}
