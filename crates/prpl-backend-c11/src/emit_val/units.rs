//! Separate arithmetic functions while keeping the allocator and fault handler in the entry unit.

use super::{ValEmitter, module_bindings, shard_bridge, unboxed};
use crate::{HOSTED_HEADERS, NativeUnits, push_preamble};
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirStmt};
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

#[derive(Default)]
struct LoopCalls {
    inside: bool,
    callees: BTreeSet<String>,
}

impl Visitor for LoopCalls {
    type Break = std::convert::Infallible;

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
        let outer = self.inside;
        self.inside |= matches!(
            stmt,
            PirStmt::ForRange { .. }
                | PirStmt::ForEach { .. }
                | PirStmt::While { .. }
                | PirStmt::Forever { .. }
        );
        let Ok(()) = walk_stmt(self, stmt);
        self.inside = outer;
        Ok(())
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        if self.inside
            && let PirExpr::Call { callee, .. } = expr
        {
            self.callees.insert(callee.clone());
        }
        walk_expr(self, expr)
    }
}

// Include small branch-only helpers, but keep loops and larger bodies independent.
#[derive(Default)]
struct LeafBudget(usize);

impl Visitor for LeafBudget {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        self.0 += 1;
        if self.0 > 12
            || !matches!(
                stmt,
                PirStmt::If { .. } | PirStmt::Let { .. } | PirStmt::Return(Some(_))
            )
        {
            return Err(());
        }
        walk_stmt(self, stmt)
    }
}

fn small_unboxed_helpers<'a>(emitter: &'a ValEmitter<'_>) -> BTreeMap<&'a str, BTreeSet<String>> {
    emitter
        .module
        .functions
        .iter()
        .filter(|f| {
            emitter.unboxed_sigs.contains_key(&f.name)
                && LeafBudget::default().block(&f.body).is_ok()
        })
        .map(|f| {
            let mut calls = UnitCalls::default();
            let _ = calls.block(&f.body);
            (f.name.as_str(), calls.0)
        })
        .collect()
}

fn expand_hot_callees(
    seeds: &BTreeSet<String>,
    helpers: &BTreeMap<&str, BTreeSet<String>>,
) -> BTreeSet<String> {
    let mut hot = BTreeSet::new();
    let mut stack: Vec<String> = seeds
        .iter()
        .filter(|n| helpers.contains_key(n.as_str()))
        .cloned()
        .collect();
    while let Some(name) = stack.pop() {
        if !hot.insert(name.clone()) {
            continue;
        }
        if let Some(callees) = helpers.get(name.as_str()) {
            for callee in callees {
                if helpers.contains_key(callee.as_str()) && !hot.contains(callee) {
                    stack.push(callee.clone());
                }
            }
        }
    }
    hot
}

// Keep small leaves with their hot caller so the native compiler
// can inline them. Independent importers still require an external definition.
fn group_loop_leaves(emitter: &ValEmitter<'_>, graph: &mut BTreeMap<String, BTreeSet<String>>) {
    let mut hot = LoopCalls::default();
    for function in &emitter.module.functions {
        if emitter.unboxed_sigs.contains_key(&function.name) {
            let Ok(()) = hot.block(&function.body);
        }
    }
    for imported in graph.values().flatten() {
        hot.callees.remove(imported);
    }
    for function in &emitter.module.functions {
        if hot.callees.contains(&function.name)
            && graph.get(&function.name).is_some_and(BTreeSet::is_empty)
            && LeafBudget::default().block(&function.body).is_ok()
        {
            graph.remove(&function.name);
        }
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
            group_loop_leaves(emitter, &mut graph);
            return graph;
        }
    }
}

const MIN_SHARD_FUNCTIONS: usize = 4;

fn entry_loop_helpers(emitter: &ValEmitter<'_>) -> BTreeSet<String> {
    let sharded: BTreeSet<&str> = emitter
        .sharded_fns
        .iter()
        .map(|(n, _)| n.as_str())
        .collect();
    let helpers = small_unboxed_helpers(emitter);
    let mut loop_calls = LoopCalls::default();
    for f in &emitter.module.functions {
        if !sharded.contains(f.name.as_str())
            && !emitter.separate_units.contains(&f.name)
            && emitter.unboxed_sigs.contains_key(&f.name)
        {
            let Ok(()) = loop_calls.block(&f.body);
        }
    }
    expand_hot_callees(&loop_calls.callees, &helpers)
}

pub(super) fn finalize_boxed_shards(
    emitter: &mut ValEmitter<'_>,
    entry_out: &mut String,
    fns_buf: &mut String,
) {
    if !emitter.shard_boxed_fns {
        return;
    }
    shard_bridge::emit_entry_std_bridges(entry_out, &emitter.sharded_std_calls);
    let mut hot_fns: BTreeSet<String> = emitter
        .module
        .functions
        .iter()
        .filter(|f| f.markers.is_hot || f.markers.inferred_hot)
        .map(|f| f.name.clone())
        .collect();
    hot_fns.extend(entry_loop_helpers(emitter));
    if !hot_fns.is_empty() {
        let mut kept = Vec::with_capacity(emitter.sharded_fns.len());
        for (name, body) in emitter.sharded_fns.drain(..) {
            if hot_fns.contains(name.as_str()) {
                fns_buf.push_str(&body);
            } else {
                kept.push((name, body));
            }
        }
        emitter.sharded_fns = kept;
    }
    if emitter.sharded_fns.len() < MIN_SHARD_FUNCTIONS {
        for (_, body) in emitter.sharded_fns.drain(..) {
            fns_buf.push_str(&body);
        }
        return;
    }
    let mut used = BTreeSet::new();
    for (_, body) in &emitter.sharded_fns {
        shard_bridge::referenced_bridge_syms(body, &mut used);
    }
    shard_bridge::emit_entry_bridges(entry_out, &used);
}

fn hot_helper_owners<'a>(emitter: &'a ValEmitter<'_>) -> BTreeMap<&'a str, &'a str> {
    let sharded: BTreeSet<&str> = emitter
        .sharded_fns
        .iter()
        .map(|(n, _)| n.as_str())
        .collect();
    let helpers = small_unboxed_helpers(emitter);
    let mut owners = BTreeMap::new();
    for function in &emitter.module.functions {
        if !sharded.contains(function.name.as_str())
            || !emitter.unboxed_sigs.contains_key(&function.name)
        {
            continue;
        }
        let mut loop_calls = LoopCalls::default();
        let Ok(()) = loop_calls.block(&function.body);
        for callee in expand_hot_callees(&loop_calls.callees, &helpers) {
            if let Some(&cname) = sharded.get(callee.as_str()) {
                owners.entry(cname).or_insert(function.name.as_str());
            }
        }
    }
    owners
}

fn build_boxed_shards(emitter: &ValEmitter<'_>) -> Vec<(String, String)> {
    if emitter.sharded_fns.is_empty() {
        return Vec::new();
    }
    let shard_count = (emitter.sharded_fns.len() / MIN_SHARD_FUNCTIONS).clamp(2, 8);
    let owners = hot_helper_owners(emitter);
    let mut buckets: Vec<Vec<&str>> = vec![Vec::new(); shard_count];
    for (name, body) in &emitter.sharded_fns {
        let key = owners.get(name.as_str()).copied().unwrap_or(name.as_str());
        let idx = shard_bridge::shard_index(key, shard_count);
        buckets[idx].push(body.as_str());
    }
    let captured = module_bindings::captured(emitter.module);
    let mut shared_decls = String::with_capacity(4096);
    emitter.emit_shared_decls(&mut shared_decls, &captured);
    let mut shards = Vec::with_capacity(shard_count);
    for (idx, bodies) in buckets.into_iter().enumerate() {
        if bodies.is_empty() {
            continue;
        }
        let mut used = BTreeSet::new();
        let body_bytes: usize = bodies.iter().map(|b| b.len()).sum();
        for body in &bodies {
            shard_bridge::referenced_bridge_syms(body, &mut used);
        }
        let mut source = String::with_capacity(body_bytes + shared_decls.len() + 8192);
        source.push_str("#define PRPL_NATIVE_UNIT 1\n#define PRPL_SHARD_UNIT 1\n");
        push_preamble(&mut source, HOSTED_HEADERS);
        source.push_str(include_str!("../../c_src/unboxed_views.h"));
        source.push_str(include_str!("../../c_src/shard_api.h"));
        shard_bridge::emit_shard_bridge_decls(&mut source, &used);
        shard_bridge::emit_shard_std_decls(&mut source, &bodies, &emitter.sharded_std_calls);
        source.push_str(&shared_decls);
        for body in bodies {
            source.push_str(body);
        }
        shards.push((format!("shard_{idx}"), source));
    }
    shards
}

pub(crate) fn emit_units(module: &PirModule) -> Result<NativeUnits, String> {
    let mut emitter = ValEmitter::new(module);
    let graph = dependencies(&emitter);
    emitter.separate_units = graph.keys().cloned().collect();
    emitter.runtime_layout = super::RuntimeLayout::Separate;
    emitter.shard_boxed_fns =
        module.build_meta.memory.is_none() && module.functions.len() >= MIN_SHARD_FUNCTIONS;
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
        let mut unit_tables = BTreeSet::new();
        unboxed::consts::used_tables_in_fn(function, &emitter.module_consts, &mut unit_tables);
        unboxed::consts::emit_extern_decls(&mut source, &emitter.module_consts, &unit_tables);
        let sig = &emitter.unboxed_sigs[&function.name];
        super::features::emit_cluster_section_attr(&mut source, function);
        unboxed::emit_native_body(
            &mut source,
            function,
            sig,
            &emitter.unboxed_sigs,
            &emitter.module_consts,
            true,
        );
        functions.push((function.name.clone(), source));
    }
    let mut entry = emitter.emit_all(None, HOSTED_HEADERS, false)?;
    functions.extend(build_boxed_shards(&emitter));
    if !functions.is_empty() {
        entry.insert_str(0, "#define PRPL_NATIVE_ROOT 1\n");
    }
    let mut runtime = Vec::new();
    if ValEmitter::module_uses_unicode_case(module) {
        runtime.push((
            "unicode_case".to_owned(),
            crate::c_runtime::PRPL_VAL_RUNTIME_UNICODE_CASE_UNIT.to_owned(),
        ));
    }
    if emitter.uses_data && emitter.uses_yaml {
        runtime.push(("libyaml".to_owned(), super::data::libyaml_unit_source()));
    }
    Ok(NativeUnits {
        entry,
        runtime,
        functions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score_units(helper: &str, values: &str) -> NativeUnits {
        let src = format!(
            r"
{helper}
fn total(n: int): int {{
    let values = {values}
    let mut score = 0
    for i in 0..n {{
        score += n + weight(i)
    }}
    return score + len(values)
}}
print(total(4))
"
        );
        let parsed = prpl_syntax::parse(&src, "score.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "score.prpl");
        assert!(checked.diags.is_empty(), "{:?}", checked.diags);
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        emit_units(&pir).unwrap()
    }

    fn assert_local_weight(units: &NativeUnits) {
        assert!(units.functions.is_empty());
        assert!(
            units
                .entry
                .contains("static inline int64_t prpl_ufn_weight(int64_t prpl_uv_x) {")
        );
    }

    fn assert_separate_weight(units: &NativeUnits) {
        let (_, source) = units
            .functions
            .iter()
            .find(|(name, _)| name == "weight")
            .expect("independent weight unit");
        assert!(source.contains("int64_t prpl_ufn_weight(int64_t prpl_uv_x) {"));
        assert!(
            !units
                .entry
                .contains("static inline int64_t prpl_ufn_weight(")
        );
    }

    #[test]
    fn loop_leaf_budget_counts_returns_inside_branches() {
        // One binding, five branches with returns, and the final return total twelve.
        let boundary = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-c11/units_loop_leaf_budget_counts_returns_inside_branches.prpl"
        ));
        assert_local_weight(&score_units(boundary, "fill(n, 1)"));
        let larger = boundary.replace("return 21", "let bonus = y + 16\n        return bonus");
        assert_separate_weight(&score_units(&larger, "fill(n, 1)"));
    }

    #[test]
    fn nested_writes_and_imports_keep_loop_helpers_independent() {
        let write = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-c11/units_nested_writes_and_imports_keep_loop_helpers_inde.prpl"
        ));
        assert_separate_weight(&score_units(write, "fill(n, 1)"));
        let imports = r"
fn adjust(x: int): int { return x + 1 }
fn weight(x: int): int { return adjust(x) }
";
        let units = score_units(imports, "fill(n, 1)");
        assert_separate_weight(&units);
        assert!(units.functions.iter().any(|(name, _)| name == "adjust"));
    }

    #[test]
    fn only_a_scalar_loop_caller_groups_a_nested_arithmetic_call() {
        let helper = "fn weight(x: int): int { return x + 1 }";
        let boxed = score_units(helper, "[`low`, `high`]");
        assert!(!boxed.entry.contains("prpl_ufn_total("));
        assert_separate_weight(&boxed);
        let unboxed = score_units(helper, "[1, 2]");
        assert!(unboxed.entry.contains("prpl_ufn_total("));
        assert_local_weight(&unboxed);
    }

    #[test]
    fn loop_leaf_is_local_unless_an_independent_unit_imports_it() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-c11/units_loop_leaf_is_local_unless_an_independent_unit_im.prpl"
        ));
        let emit = |src: &str| {
            let parsed = prpl_syntax::parse(src, "loop.prpl");
            assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
            let checked = prpl_check::check_program(&parsed.program, "loop.prpl");
            assert!(checked.diags.is_empty(), "{:?}", checked.diags);
            let pir = prpl_pir::lower_program(&parsed.program, &checked);
            emit_units(&pir).unwrap()
        };
        let local = emit(source);
        assert!(
            local
                .entry
                .contains("static inline bool prpl_ufn_eligible(")
        );
        assert_eq!(local.functions.len(), 1);
        assert_eq!(local.functions[0].0, "cold");
        let branch =
            emit(&source.replace("return x >= 2", "if x < 2 { return false }\n return true"));
        assert_eq!(branch.functions.len(), 1);
        assert_eq!(branch.functions[0].0, "cold");
        let shared =
            emit(&source.replace("return x + 1", "if eligible(x) { return x + 1 }\n return x"));
        assert!(shared.functions.iter().any(|(name, _)| name == "eligible"));
        let edited = emit(&source.replace("x >= 2", "x >= 3"));
        assert_ne!(local.entry, edited.entry);
        assert_eq!(local.functions, edited.functions);
        assert_eq!(local.entry, emit(source).entry);
    }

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
        let src = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-c11/units_separate_units_excludes_text_mut_and_allocating_.prpl"
        ));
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

    #[test]
    fn boxed_functions_shard_deterministically_and_isolate_single_function_edits() {
        let mut src = String::new();
        for i in 0..70 {
            let _ = writeln!(
                src,
                "fn fmt_{i}(x: text): text {{\n    let items = [x, `v{i}`]\n    return items[0] + `:` + items[1]\n}}"
            );
        }
        src.push_str("print(fmt_0(`a`) + `,` + fmt_69(`b`))\n");
        let emit = |code: &str| {
            let parsed = prpl_syntax::parse(code, "sharded.prpl");
            assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
            let checked = prpl_check::check_program(&parsed.program, "sharded.prpl");
            assert!(checked.diags.is_empty(), "{:?}", checked.diags);
            let pir = prpl_pir::lower_program(&parsed.program, &checked);
            emit_units(&pir).unwrap()
        };
        let a = emit(&src);
        let b = emit(&src);
        assert_eq!(a.entry, b.entry);
        assert_eq!(a.functions, b.functions);
        let shard_count = a
            .functions
            .iter()
            .filter(|(n, _)| n.starts_with("shard_"))
            .count();
        assert!(shard_count >= 2, "expected boxed shards, got {shard_count}");
        // Editing one function in-place must leave entry.c and all other shards byte-for-byte identical.
        let edited = emit(&src.replace("`v0`", "`w0`"));
        assert_eq!(a.entry, edited.entry);
        let changed: Vec<&str> = a
            .functions
            .iter()
            .zip(&edited.functions)
            .filter_map(|((n, s1), (_, s2))| (s1 != s2).then_some(n.as_str()))
            .collect();
        assert_eq!(
            changed.len(),
            1,
            "expected 1 changed shard, got {changed:?}"
        );
    }

    #[test]
    fn small_programs_below_shard_threshold_stay_single_tu() {
        let mut src = String::from("let shared = 7\n");
        for i in 0..3 {
            let _ = writeln!(
                src,
                "fn helper_{i}(x: text): text {{ return x + `:{i}` + text(shared) }}"
            );
        }
        src.push_str("print(helper_0(`ok`) + helper_2(`done`))\n");
        let parsed = prpl_syntax::parse(&src, "small.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "small.prpl");
        assert!(checked.diags.is_empty(), "{:?}", checked.diags);
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        let units = emit_units(&pir).unwrap();
        assert!(
            !units.functions.iter().any(|(n, _)| n.starts_with("shard_")),
            "3-fn program below MIN_SHARD_FUNCTIONS must not split into boxed shards"
        );
        assert!(units.entry.contains("static prpl_val_t prpl_v_shared;"));
    }
}
