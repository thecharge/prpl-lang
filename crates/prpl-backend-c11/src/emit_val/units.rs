//! Separate arithmetic functions while keeping the allocator and fault handler in the entry unit.

use super::{ValEmitter, unboxed};
use crate::{HOSTED_HEADERS, NativeUnits, push_preamble};
use prpl_pir::visit::{Visitor, walk_expr};
use prpl_pir::{PirExpr, PirModule};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

#[derive(Default)]
struct UnitCalls(BTreeSet<String>);

impl Visitor for UnitCalls {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Text(_)
            | PirExpr::Index { .. }
            | PirExpr::Int(_)
            | PirExpr::Float(_)
            | PirExpr::Bool(_)
            | PirExpr::Var(..)
            | PirExpr::Unary { .. }
            | PirExpr::Binary { .. } => {}
            PirExpr::Call { callee, .. } => {
                if !matches!(callee.as_str(), "int" | "float" | "div" | "len") {
                    self.0.insert(callee.clone());
                }
            }
            _ => return Err(()),
        }
        walk_expr(self, expr)
    }
}

fn dependencies(emitter: &ValEmitter<'_>) -> BTreeMap<String, BTreeSet<String>> {
    let mut graph: BTreeMap<_, _> = emitter
        .module
        .functions
        .iter()
        .filter_map(|function| {
            let sig = emitter.unboxed_sigs.get(&function.name)?;
            if sig.allocates_locals
                || sig.has_mut_params()
                || sig.ret == unboxed::UTy::Text
                || sig.params.iter().any(|(_, t)| *t == unboxed::UTy::Text)
            {
                return None;
            }
            let mut calls = UnitCalls::default();
            calls.block(&function.body).ok()?;
            Some((function.name.clone(), calls.0))
        })
        .collect();
    loop {
        let available: BTreeSet<_> = graph.keys().cloned().collect();
        graph.retain(|_, imports| imports.is_subset(&available));
        if graph.len() == available.len() {
            return graph;
        }
    }
}

pub(crate) fn emit_units(module: &PirModule) -> Result<NativeUnits, String> {
    let mut emitter = ValEmitter::new(module);
    let graph = dependencies(&emitter);
    emitter.separate_units = graph.keys().cloned().collect();
    let mut functions = Vec::new();
    for function in &module.functions {
        let Some(imports) = graph.get(&function.name) else {
            continue;
        };
        let mut source = String::from("#define PRPL_NATIVE_UNIT 1\n");
        push_preamble(&mut source, HOSTED_HEADERS);
        source.push_str(include_str!("../../c_src/unboxed_views.h"));
        source.push_str("void prpl_print_i64(int64_t value);\n");
        for name in imports {
            let signature = unboxed::signature(name, &emitter.unboxed_sigs[name], true);
            let _ = writeln!(source, "{signature};");
        }
        let sig = &emitter.unboxed_sigs[&function.name];
        unboxed::emit_native_body(&mut source, function, sig, &emitter.unboxed_sigs, true);
        functions.push((function.name.clone(), source));
    }
    let mut entry = emitter.emit_all(None, HOSTED_HEADERS, false)?;
    if !functions.is_empty() {
        entry.insert_str(0, "#define PRPL_NATIVE_ROOT 1\n");
    }
    Ok(NativeUnits { entry, functions })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_and_text_return_each_prevent_splitting_an_otherwise_pure_body() {
        let parsed = prpl_syntax::parse("fn value(): int { return 7 }", "unit.prpl");
        let checked = prpl_check::check_program(&parsed.program, "unit.prpl");
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        let mut emitter = ValEmitter::new(&pir);
        assert!(dependencies(&emitter).contains_key("value"));
        for (allocates, ret) in [(true, unboxed::UTy::Int), (false, unboxed::UTy::Text)] {
            let sig = emitter.unboxed_sigs.get_mut("value").unwrap();
            sig.allocates_locals = allocates;
            sig.ret = ret;
            assert!(!dependencies(&emitter).contains_key("value"));
        }
        emitter.unboxed_sigs.get_mut("value").unwrap().ret = unboxed::UTy::Int;
        assert!(dependencies(&emitter).contains_key("value"));
    }

    #[test]
    fn separate_units_excludes_text_mut_and_allocating_fns() {
        let src = r"
fn pure_add(a: int, b: int): int {
    return a + b
}

fn greet(name: text): text {
    return `hi {name}`
}

fn take_text(s: text): int {
    return s.len
}

fn mut_bump(mut x: int): int {
    x += 1
    return x
}

fn alloc_list(n: int): int {
    let xs = fill(8, n)
    return xs[0]
}

fn main() {
    let _ = pure_add(1, 2)
    let _ = greet(`a`)
    let _ = take_text(`b`)
    let mut v = 1
    let _ = mut_bump(v)
    let _ = alloc_list(3)
}
";
        let parsed = prpl_syntax::parse(src, "units_test.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "units_test.prpl");
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        let units = emit_units(&pir).expect("emit_units");
        let names: Vec<&str> = units.functions.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"pure_add"), "pure fn should be split");
        assert!(
            !names.contains(&"greet"),
            "text-returning fn must stay in entry"
        );
        assert!(
            !names.contains(&"take_text"),
            "text-param fn must stay in entry"
        );
        assert!(
            !names.contains(&"mut_bump"),
            "mut-param fn must stay in entry"
        );
        assert!(
            !names.contains(&"alloc_list"),
            "allocating fn must stay in entry"
        );
    }
}
