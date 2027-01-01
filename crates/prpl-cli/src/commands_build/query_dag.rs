//! Persistent per-function `SymbolFacets` incremental cache and compiler query DAG
//! integration (`Task 5.6`, `prpl_query::red_green`, `prpl_query::pipeline`).
//!
//! Computes deterministic per-function semantic facets from lowered PIR (signature/ABI,
//! IR body, effects, security markers, resource markers, and debug metadata), persists
//! them to `fn_facets.json` across builds, propagates callee ABI/effect invalidations,
//! and skips redundant PIR optimization for unchanged cached functions.

use prpl_pir::visit::{Visitor, walk_expr};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use prpl_query::pipeline::{eval_expand, eval_type_sig};
use prpl_query::red_green::SymbolFacets;
use prpl_query::{QueryDb, current_exe_sha256};
use prpl_syntax::ast::{Item, Program};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const FACETS_CACHE_VERSION: u64 = 1;

/// Persisted per-function semantic facet entry stored in `fn_facets.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CachedFnEntry {
    pub facets: SymbolFacets,
    pub callees: Vec<String>,
    pub opt_level: u8,
    pub backend: String,
    pub target_flags: String,
}

/// On-disk JSON store for cross-build per-function `SymbolFacets` early cutoff.
#[derive(Debug, Clone, Default)]
pub(crate) struct FacetsCacheFile {
    pub version: u64,
    pub compiler_sha256: String,
    pub entries: BTreeMap<String, CachedFnEntry>,
}

/// Summary of per-function incremental cache evaluation for a single build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct IncrementalReport {
    pub total_fns: usize,
    pub cutoff_hits: usize,
    pub unchanged_fns: Vec<String>,
    pub invalidated_fns: Vec<String>,
}

struct CalleeCollector {
    callees: BTreeSet<String>,
}

impl Visitor for CalleeCollector {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if let PirExpr::Call { callee, .. } = expr {
            self.callees.insert(callee.clone());
        }
        walk_expr(self, expr)
    }
}

fn collect_stmt_callees(stmts: &[PirStmt]) -> Vec<String> {
    let mut collector = CalleeCollector {
        callees: BTreeSet::new(),
    };
    let _ = collector.block(stmts);
    collector.callees.into_iter().collect()
}

/// Compute deterministic [`SymbolFacets`] and direct callees for a lowered [`PirFn`].
pub(crate) fn compute_pir_fn_facets(func: &PirFn) -> (SymbolFacets, Vec<String>) {
    let abi_repr = format!(
        "fn {}({:?})->{:?}|w={:?}|g={}|i={}|s={:?}",
        func.name,
        func.params,
        func.ret,
        func.wait_kind,
        func.is_generator,
        func.is_isolated,
        func.stage_name
    );
    let ir_repr = format!("{:?}", func.body);
    let effects_repr = format!(
        "w={:?}|pure={}|ipure={}|span={:?}",
        func.wait_kind, func.markers.is_pure, func.markers.inferred_pure, func.span_name
    );
    let security_repr = format!(
        "noalias={}|ro={:?}|align={:?}",
        func.markers.is_noalias, func.markers.readonly_params, func.markers.align_bytes
    );
    let resource_repr = format!(
        "hot={}|cold={}|ihot={}|icold={}",
        func.markers.is_hot,
        func.markers.is_cold,
        func.markers.inferred_hot,
        func.markers.inferred_cold
    );
    let debug_repr = format!("{}|{:?}", func.name, func.param_defaults);
    let facets = SymbolFacets {
        ir_digest: QueryDb::digest_bytes(ir_repr.as_bytes()),
        abi_digest: QueryDb::digest_bytes(abi_repr.as_bytes()),
        effects_digest: QueryDb::digest_bytes(effects_repr.as_bytes()),
        security_digest: QueryDb::digest_bytes(security_repr.as_bytes()),
        resource_digest: QueryDb::digest_bytes(resource_repr.as_bytes()),
        debug_digest: QueryDb::digest_bytes(debug_repr.as_bytes()),
    };
    (facets, collect_stmt_callees(&func.body))
}

fn compute_main_facets(pir: &PirModule) -> (SymbolFacets, Vec<String>) {
    let body_repr = format!("{:?}", pir.main_stmts);
    let ir_digest = QueryDb::digest_bytes(body_repr.as_bytes());
    let abi_digest = QueryDb::digest_bytes(b"__main__");
    let facets = SymbolFacets {
        ir_digest: ir_digest.clone(),
        abi_digest,
        effects_digest: ir_digest.clone(),
        security_digest: QueryDb::digest_bytes(b"main:sec"),
        resource_digest: QueryDb::digest_bytes(b"main:res"),
        debug_digest: ir_digest,
    };
    (facets, collect_stmt_callees(&pir.main_stmts))
}

fn default_facets_cache_path() -> PathBuf {
    if let Ok(custom) = std::env::var(prpl_constants::CACHE_DIR_ENV)
        && !custom.is_empty()
    {
        return PathBuf::from(custom).join("fn_facets.json");
    }
    if let Ok(xdg) = std::env::var(prpl_constants::env::XDG_CACHE_HOME)
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("prpl").join("fn_facets.json");
    }
    if let Ok(home) = std::env::var(prpl_constants::env::HOME)
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".cache")
            .join("prpl")
            .join("fn_facets.json");
    }
    PathBuf::from(prpl_constants::CACHE_DIR_NAME).join("fn_facets.json")
}

fn compiler_fingerprint() -> String {
    let ver = env!("CARGO_PKG_VERSION");
    let Ok(exe) = std::env::current_exe() else {
        return ver.to_owned();
    };
    let Ok(meta) = fs::metadata(&exe) else {
        return ver.to_owned();
    };
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("{ver}:{}:{mtime_ns}", meta.len())
}

fn cache_disabled() -> bool {
    std::env::var(prpl_constants::env::NO_CACHE).as_deref() == Ok("1")
}

fn empty_cache(compiler_sha: &str) -> FacetsCacheFile {
    FacetsCacheFile {
        version: FACETS_CACHE_VERSION,
        compiler_sha256: compiler_sha.to_owned(),
        entries: BTreeMap::new(),
    }
}

fn parse_cached_entry(val: &Value) -> Option<CachedFnEntry> {
    let obj = val.as_object()?;
    let facets_val = obj.get("facets")?;
    let facets: SymbolFacets = serde_json::from_value(facets_val.clone()).ok()?;
    let callees = obj
        .get("callees")?
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().map(ToOwned::to_owned))
        .collect();
    let opt_level = u8::try_from(obj.get("opt_level")?.as_u64()?).ok()?;
    let backend = obj.get("backend")?.as_str()?.to_owned();
    let target_flags = obj.get("target_flags")?.as_str()?.to_owned();
    Some(CachedFnEntry {
        facets,
        callees,
        opt_level,
        backend,
        target_flags,
    })
}

fn entry_to_json(entry: &CachedFnEntry) -> Option<Value> {
    let mut map = Map::new();
    map.insert(
        "facets".to_owned(),
        serde_json::to_value(&entry.facets).ok()?,
    );
    map.insert(
        "callees".to_owned(),
        Value::Array(entry.callees.iter().cloned().map(Value::String).collect()),
    );
    map.insert("opt_level".to_owned(), Value::from(entry.opt_level));
    map.insert("backend".to_owned(), Value::String(entry.backend.clone()));
    map.insert(
        "target_flags".to_owned(),
        Value::String(entry.target_flags.clone()),
    );
    Some(Value::Object(map))
}

fn load_facets_cache(path: &Path, compiler_sha: &str) -> FacetsCacheFile {
    let Ok(raw) = fs::read_to_string(path) else {
        return empty_cache(compiler_sha);
    };
    let Ok(root) = serde_json::from_str::<Value>(&raw) else {
        return empty_cache(compiler_sha);
    };
    if root.get("version").and_then(Value::as_u64) != Some(FACETS_CACHE_VERSION)
        || root.get("compiler_sha256").and_then(Value::as_str) != Some(compiler_sha)
    {
        return empty_cache(compiler_sha);
    }
    let mut entries = BTreeMap::new();
    if let Some(obj) = root.get("entries").and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(entry) = parse_cached_entry(v) {
                entries.insert(k.clone(), entry);
            }
        }
    }
    FacetsCacheFile {
        version: FACETS_CACHE_VERSION,
        compiler_sha256: compiler_sha.to_owned(),
        entries,
    }
}

fn save_facets_cache(path: &Path, cache: &FacetsCacheFile) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let mut entries_map = Map::new();
    for (k, v) in &cache.entries {
        if let Some(val) = entry_to_json(v) {
            entries_map.insert(k.clone(), val);
        }
    }
    let mut root = Map::new();
    root.insert("version".to_owned(), Value::from(cache.version));
    root.insert(
        "compiler_sha256".to_owned(),
        Value::String(cache.compiler_sha256.clone()),
    );
    root.insert("entries".to_owned(), Value::Object(entries_map));
    let Ok(json) = serde_json::to_vec(&Value::Object(root)) else {
        return;
    };
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    if fs::write(&tmp, &json).is_ok() && fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        let _ = fs::write(path, &json);
    }
}

fn semantics_equal(a: &SymbolFacets, b: &SymbolFacets) -> bool {
    a.ir_digest == b.ir_digest
        && a.abi_digest == b.abi_digest
        && a.effects_digest == b.effects_digest
        && a.security_digest == b.security_digest
        && a.resource_digest == b.resource_digest
}

fn classify_dirty_functions(
    file: &str,
    current: &BTreeMap<String, (SymbolFacets, Vec<String>)>,
    cache: &FacetsCacheFile,
    opt_level: u8,
    backend: &str,
    target_flags: &str,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut abi_changed = BTreeSet::new();
    let mut directly_dirty = BTreeSet::new();
    for (name, (facets, _)) in current {
        let key = format!("{file}::{name}");
        match cache.entries.get(&key) {
            Some(prev)
                if prev.opt_level == opt_level
                    && prev.backend == backend
                    && prev.target_flags == target_flags
                    && semantics_equal(&prev.facets, facets) => {}
            Some(prev) => {
                directly_dirty.insert(name.clone());
                if prev.facets.abi_digest != facets.abi_digest
                    || prev.facets.effects_digest != facets.effects_digest
                {
                    abi_changed.insert(name.clone());
                }
            }
            None => {
                directly_dirty.insert(name.clone());
                abi_changed.insert(name.clone());
            }
        }
    }
    (directly_dirty, abi_changed)
}

/// Evaluate per-function `SymbolFacets` against the persistent cache, propagating
/// callee ABI/effect changes and saving updated facets back to disk.
pub(crate) fn evaluate_incremental_facets(
    file: &str,
    pir: &PirModule,
    opt_level: u8,
    backend: &str,
    target_flags: &str,
    cache_path_override: Option<&Path>,
) -> IncrementalReport {
    let compiler_sha = compiler_fingerprint();
    let persist = cache_path_override.is_some() || !cache_disabled();
    let path = cache_path_override.map_or_else(default_facets_cache_path, Path::to_path_buf);
    let mut cache = if persist {
        load_facets_cache(&path, &compiler_sha)
    } else {
        empty_cache(&compiler_sha)
    };

    let mut current: BTreeMap<String, (SymbolFacets, Vec<String>)> = BTreeMap::new();
    for func in &pir.functions {
        current.insert(func.name.clone(), compute_pir_fn_facets(func));
    }
    let (directly_dirty, abi_changed) =
        classify_dirty_functions(file, &current, &cache, opt_level, backend, target_flags);

    let mut unchanged_fns = Vec::new();
    let mut invalidated_fns = Vec::new();
    for (name, (facets, callees)) in &current {
        let callee_dirty = callees.iter().any(|c| abi_changed.contains(c));
        if directly_dirty.contains(name) || callee_dirty {
            invalidated_fns.push(name.clone());
        } else {
            unchanged_fns.push(name.clone());
        }
        cache.entries.insert(
            format!("{file}::{name}"),
            CachedFnEntry {
                facets: facets.clone(),
                callees: callees.clone(),
                opt_level,
                backend: backend.to_owned(),
                target_flags: target_flags.to_owned(),
            },
        );
    }

    let (main_facets, main_callees) = compute_main_facets(pir);
    cache.entries.insert(
        format!("{file}::__main__"),
        CachedFnEntry {
            facets: main_facets,
            callees: main_callees,
            opt_level,
            backend: backend.to_owned(),
            target_flags: target_flags.to_owned(),
        },
    );

    if persist {
        save_facets_cache(&path, &cache);
    }

    IncrementalReport {
        total_fns: current.len(),
        cutoff_hits: unchanged_fns.len(),
        unchanged_fns,
        invalidated_fns,
    }
}

fn opt_fn_cache() -> &'static Mutex<BTreeMap<String, PirFn>> {
    static CACHE: OnceLock<Mutex<BTreeMap<String, PirFn>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn opt_cache_key(compiler_sha: &str, opt_level: u8, facets: &SymbolFacets) -> String {
    format!(
        "{compiler_sha}:{opt_level}:{}:{}",
        facets.ir_digest, facets.abi_digest
    )
}

fn lookup_cached_fns(
    functions: &[PirFn],
    pre_keys: &[String],
    unchanged_set: &BTreeSet<&str>,
) -> Vec<Option<PirFn>> {
    let mut cached_hits = Vec::with_capacity(functions.len());
    if let Ok(guard) = opt_fn_cache().lock() {
        for (func, key) in functions.iter().zip(pre_keys) {
            let hit = unchanged_set
                .contains(func.name.as_str())
                .then(|| guard.get(key).cloned())
                .flatten();
            cached_hits.push(hit);
        }
    } else {
        cached_hits.resize(functions.len(), None);
    }
    cached_hits
}

/// Optimize `module` incrementally, reusing cached optimized [`PirFn`]s for untouched
/// functions whose [`SymbolFacets`] hit early cutoff (`Task 5.6`).
pub(crate) fn optimize_pir_incremental(
    file: &str,
    mut module: PirModule,
    opt_level: u8,
    backend: &str,
    target_flags: &str,
    cache_path_override: Option<&Path>,
) -> Result<(PirModule, IncrementalReport), String> {
    let report = evaluate_incremental_facets(
        file,
        &module,
        opt_level,
        backend,
        target_flags,
        cache_path_override,
    );
    if opt_level == 0 {
        return Ok((module, report));
    }

    let compiler_sha = compiler_fingerprint();
    let unchanged_set: BTreeSet<&str> = report.unchanged_fns.iter().map(String::as_str).collect();
    let pre_keys: Vec<String> = module
        .functions
        .iter()
        .map(|f| {
            let (facets, _) = compute_pir_fn_facets(f);
            opt_cache_key(&compiler_sha, opt_level, &facets)
        })
        .collect();
    let cached_hits = lookup_cached_fns(&module.functions, &pre_keys, &unchanged_set);

    if !module.functions.is_empty()
        && cached_hits.iter().all(Option::is_some)
        && module.main_stmts.is_empty()
    {
        module.functions = cached_hits.into_iter().flatten().collect();
        return Ok((module, report));
    }

    let dirty_fns: Vec<PirFn> = module
        .functions
        .iter()
        .zip(&cached_hits)
        .filter(|(_, hit)| hit.is_none())
        .map(|(func, _)| func.clone())
        .collect();

    let mut sub_module = module.clone();
    sub_module.functions = dirty_fns;
    let (mut opt_sub, _) = prpl_opt::optimize_pir(&sub_module)?;
    let mut opt_by_name: BTreeMap<String, PirFn> = std::mem::take(&mut opt_sub.functions)
        .into_iter()
        .map(|f| (f.name.clone(), f))
        .collect();

    let mut final_fns = Vec::with_capacity(module.functions.len());
    if let Ok(mut guard) = opt_fn_cache().lock() {
        for ((orig, key), hit) in module.functions.into_iter().zip(pre_keys).zip(cached_hits) {
            if let Some(cached_fn) = hit {
                final_fns.push(cached_fn);
            } else if let Some(optimized_fn) = opt_by_name.remove(&orig.name) {
                guard.insert(key, optimized_fn.clone());
                final_fns.push(optimized_fn);
            } else {
                final_fns.push(orig);
            }
        }
    } else {
        final_fns.extend(opt_by_name.into_values());
    }

    opt_sub.functions = final_fns;
    Ok((opt_sub, report))
}

fn fn_decl_items(prog: &Program) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for item in &prog.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        if let Item::FnDecl(fd) = inner {
            let dec_sig = fd
                .decorators
                .iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let params = fd
                .params
                .iter()
                .map(|p| format!("{:?}:{:?}", p.pat, p.ty))
                .collect::<Vec<_>>()
                .join(",");
            let sig = format!("fn {}({params})->{:?}", fd.name, fd.ret);
            out.push((fd.name.clone(), dec_sig, sig));
        }
    }
    out
}

/// Execute `eval_expand` and `eval_type_sig` stages for `prpl check`.
pub(crate) fn record_check_pipeline(file: &str, prog: &Program) -> usize {
    let mut db = QueryDb::new(current_exe_sha256());
    let lock_digest = QueryDb::digest_bytes(file.as_bytes());
    let decls = fn_decl_items(prog);
    if decls.is_empty() {
        let d = QueryDb::digest_bytes(format!("module:{file}").as_bytes());
        let _ = eval_expand(&mut db, file, &d, "none", 1, || d.as_bytes().to_vec());
        let _ = eval_type_sig(&mut db, file, &lock_digest, &d, 1, || b"module:ok".to_vec());
        return db.graph().edge_count();
    }
    for (name, decs, sig) in &decls {
        let decl_id = format!("{file}::{name}");
        let sig_digest = QueryDb::digest_bytes(sig.as_bytes());
        let dec_digest = QueryDb::digest_bytes(decs.as_bytes());
        let (exp, _) = eval_expand(&mut db, &decl_id, &sig_digest, &dec_digest, 1, || {
            sig.as_bytes().to_vec()
        });
        let exp_digest = QueryDb::digest_bytes(&exp);
        let _ = eval_type_sig(&mut db, &decl_id, &lock_digest, &exp_digest, 1, || {
            sig.as_bytes().to_vec()
        });
    }
    db.graph().edge_count()
}

#[cfg(test)]
#[path = "query_dag_tests.rs"]
mod tests;
