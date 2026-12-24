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
            if sig.allocates_locals || sig.has_mut_params() {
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
