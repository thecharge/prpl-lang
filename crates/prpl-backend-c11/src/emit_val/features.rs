//! Runtime feature detection for selective C11 stdlib emission.

use crate::c_runtime_std::StdRuntimeFeatures;
use prpl_check::Ty;
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirStmt};

pub(super) fn module_uses_unicode_case(module: &PirModule) -> bool {
    module.imports.iter().any(|(p, _)| {
        matches!(
            p.as_str(),
            "std/text" | "std/http" | "std/grep" | "std/regex"
        )
    }) || uses_method(module, &["upper", "lower", "to_upper", "to_lower"])
}

fn uses_method(module: &PirModule, names: &[&str]) -> bool {
    struct Finder<'a>(&'a [&'a str]);
    impl Visitor for Finder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if matches!(
                expr,
                PirExpr::MethodCall { method, .. } | PirExpr::Call { callee: method, .. }
                    if self.0.contains(&method.as_str())
            ) {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    let mut finder = Finder(names);
    finder.block(&module.main_stmts).is_err()
        || module
            .functions
            .iter()
            .any(|f| finder.block(&f.body).is_err())
        || module.tests.iter().any(|t| finder.block(&t.body).is_err())
}

fn uses_module_method(module: &PirModule, import_path: &str, names: &[&str]) -> bool {
    struct Finder<'a>(&'a [&'a str], &'a [&'a str]);
    impl Visitor for Finder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::MethodCall {
                receiver, method, ..
            } = expr
                && matches!(receiver.as_ref(), PirExpr::Var(r, _) if self.0.contains(&r.as_str()))
                && self.1.contains(&method.as_str())
            {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    let bindings: Vec<&str> = module
        .imports
        .iter()
        .filter(|(p, _)| p == import_path)
        .map(|(_, alias)| alias.as_str())
        .collect();
    if bindings.is_empty() {
        return false;
    }
    let mut finder = Finder(&bindings, names);
    finder.block(&module.main_stmts).is_err()
        || module
            .functions
            .iter()
            .any(|f| finder.block(&f.body).is_err())
        || module.tests.iter().any(|t| finder.block(&t.body).is_err())
}

pub(super) fn module_needs_data_runtime(module: &PirModule) -> bool {
    struct DataFinder;
    impl Visitor for DataFinder {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            if matches!(
                stmt,
                PirStmt::ForEach { .. }
                    | PirStmt::ForRange { .. }
                    | PirStmt::While { .. }
                    | PirStmt::Forever { .. }
                    | PirStmt::LoadCsv { .. }
                    | PirStmt::Defer(_)
                    | PirStmt::MemLimit { .. }
                    | PirStmt::AssignTarget { guard: Some(_), .. }
            ) {
                return Err(());
            }
            walk_stmt(self, stmt)
        }
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if matches!(
                expr,
                PirExpr::As { .. }
                    | PirExpr::Quantity { .. }
                    | PirExpr::CheckRange { .. }
                    | PirExpr::CheckContract { .. }
                    | PirExpr::CheckRecord { .. }
            ) || matches!(
                expr,
                PirExpr::Call { callee, .. }
                    if matches!(
                        callee.as_str(),
                        "open"
                            | "create"
                            | "close"
                            | "read_line"
                            | "write_csv"
                            | "write_psv"
                            | "write_tsv"
                            | "write_json"
                            | "write_jsonl"
                    )
            ) {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    let mut finder = DataFinder;
    finder.block(&module.main_stmts).is_err()
        || module
            .functions
            .iter()
            .any(|f| f.is_generator || finder.block(&f.body).is_err())
}

pub(super) fn module_has_suspending_io(module: &PirModule) -> bool {
    struct AsyncIoFinder(bool);
    impl Visitor for AsyncIoFinder {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Call { callee, .. } if callee == "sleep" => {
                    self.0 = true;
                    return Err(());
                }
                PirExpr::MethodCall {
                    receiver, method, ..
                } if matches!(receiver.as_ref(), PirExpr::Var(n, _) if n == "http")
                    && matches!(
                        method.as_str(),
                        "get" | "post" | "put" | "delete" | "patch" | "head" | "request"
                    ) =>
                {
                    self.0 = true;
                    return Err(());
                }
                PirExpr::MethodCall { receiver, .. } if matches!(receiver.as_ref(), PirExpr::Var(n, _) if n == "db") =>
                {
                    self.0 = true;
                    return Err(());
                }
                _ => {}
            }
            walk_expr(self, expr)
        }
    }
    let mut finder = AsyncIoFinder(false);
    let _ = finder.block(&module.main_stmts);
    for f in &module.functions {
        if finder.0 {
            break;
        }
        let _ = finder.block(&f.body);
    }
    finder.0
}

fn needs_zone_data(module: &PirModule) -> bool {
    uses_module_method(
        module,
        "std/time",
        &["zoned", "resolve", "add_calendar_days", "format", "parse"],
    ) || (module.imports.iter().any(|(p, _)| p == "std/frame")
        && uses_method(module, &["resample"]))
}

fn has_sci_import(imports: &[(String, String)]) -> bool {
    imports.iter().any(|(p, _)| {
        matches!(
            p.as_str(),
            "std/math"
                | "std/num"
                | "std/fft"
                | "std/signal"
                | "std/inference"
                | "std/stats"
                | "std/interpolate"
                | "std/linalg"
                | "std/spectral"
                | "std/sparse"
                | "std/grid"
                | "std/spatial"
                | "std/ndimage"
                | "std/array"
        )
    })
}

pub(super) fn std_runtime_features(module: &PirModule) -> StdRuntimeFeatures {
    let imports = &module.imports;
    let has_stage = module
        .functions
        .iter()
        .any(|f| f.stage_name.is_some() || f.is_checkpoint);
    let http = imports
        .iter()
        .any(|(p, _)| matches!(p.as_str(), "std/http" | "std/net" | "std/resp"));
    let grep = imports
        .iter()
        .any(|(p, _)| matches!(p.as_str(), "std/grep" | "std/regex"));
    let stage_rpc = http
        || has_stage
        || !module.tests.is_empty()
        || imports
            .iter()
            .any(|(p, _)| matches!(p.as_str(), "std/log" | "std/stage"));
    let regex_fs = http
        || grep
        || imports
            .iter()
            .any(|(p, _)| matches!(p.as_str(), "std/fs" | "std/crypto"));
    let data = http
        || stage_rpc
        || !module.main_stmts.is_empty()
        || !module.records.is_empty()
        || !module.type_checks.is_empty()
        || !module.imports.is_empty()
        || module_needs_data_runtime(module)
        || module.functions.iter().any(|f| {
            f.params.iter().any(|(_, ty)| {
                !matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Text | Ty::List(_))
            })
        });
    let imported = |name: &str| imports.iter().any(|(path, _)| path == name);
    let features = [
        (data, StdRuntimeFeatures::DATA),
        (http, StdRuntimeFeatures::HTTP),
        (stage_rpc, StdRuntimeFeatures::STAGE_RPC),
        (regex_fs, StdRuntimeFeatures::REGEX_FS),
        (grep, StdRuntimeFeatures::GREP),
        (needs_zone_data(module), StdRuntimeFeatures::ZONES),
        (imported("std/frame"), StdRuntimeFeatures::FRAME),
        (imported("std/plot"), StdRuntimeFeatures::PLOT),
        (imported("std/integrate"), StdRuntimeFeatures::INTEGRATE),
        (imported("std/optimize"), StdRuntimeFeatures::OPTIMIZE),
        (imported("std/bpe"), StdRuntimeFeatures::BPE),
        (imported("std/db"), StdRuntimeFeatures::DB),
        (imported("std/iso"), StdRuntimeFeatures::REGISTRY),
        (imported("std/sort"), StdRuntimeFeatures::SORT_SEARCH),
        (imported("std/search"), StdRuntimeFeatures::SORT_SEARCH),
        (imported("std/graph"), StdRuntimeFeatures::GRAPH),
        (has_sci_import(imports), StdRuntimeFeatures::SCI),
        (imported("std/gpu"), StdRuntimeFeatures::GPU),
    ];
    let bits = features
        .into_iter()
        .filter_map(|(enabled, flag)| enabled.then_some(flag))
        .fold(0, std::ops::BitOr::bitor);
    StdRuntimeFeatures::from_bits(bits)
}

#[cfg(test)]
#[path = "features_tests.rs"]
mod tests;
