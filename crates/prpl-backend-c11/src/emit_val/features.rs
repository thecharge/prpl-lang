//! Runtime feature detection for selective C11 stdlib emission.

use crate::c_runtime_std::StdRuntimeFeatures;
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirPrintPart, PirStmt};
use prpl_types::Ty;

pub(super) fn module_uses_unicode_case(module: &PirModule) -> bool {
    uses_method(module, &["upper", "lower", "to_upper", "to_lower"])
}

pub(super) fn module_uses_yaml(module: &PirModule) -> bool {
    struct YamlFinder<'a>(&'a [&'a str]);
    impl Visitor for YamlFinder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            } = expr
                && matches!(receiver.as_ref(), PirExpr::Var(r, _) if self.0.contains(&r.as_str()))
            {
                if method.starts_with("yaml") {
                    return Err(());
                }
                if matches!(method.as_str(), "parse" | "format") {
                    let known_non_yaml = matches!(
                        args.get(1),
                        Some(PirExpr::Text(fmt))
                            if matches!(fmt.as_str(), "json" | "jsonl" | "csv" | "psv" | "tsv")
                    );
                    if !known_non_yaml {
                        return Err(());
                    }
                }
            }
            walk_expr(self, expr)
        }
    }
    let bindings: Vec<&str> = module
        .imports
        .iter()
        .filter(|(p, _)| p == "std/data")
        .map(|(_, alias)| alias.as_str())
        .collect();
    if bindings.is_empty() {
        return false;
    }
    let mut finder = YamlFinder(&bindings);
    finder.block(&module.main_stmts).is_err()
        || module
            .functions
            .iter()
            .any(|f| finder.block(&f.body).is_err())
        || module.tests.iter().any(|t| finder.block(&t.body).is_err())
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
                    | PirStmt::While { .. }
                    | PirStmt::Forever { .. }
                    | PirStmt::CapFor { .. }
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
                    | PirExpr::Decimal(_)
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
                            | "read_lines"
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

struct AsyncIoFinder<'a> {
    found: bool,
    db_bindings: Vec<&'a str>,
    http_bindings: Vec<&'a str>,
}

impl AsyncIoFinder<'_> {
    fn is_suspending_method(&self, receiver: &PirExpr, method: &str) -> bool {
        let PirExpr::Var(name, _) = receiver else {
            return false;
        };
        let n = name.as_str();
        self.db_bindings.contains(&n)
            || (self.http_bindings.contains(&n)
                && matches!(
                    method,
                    "get" | "post" | "put" | "delete" | "patch" | "head" | "request"
                ))
    }
}

impl Visitor for AsyncIoFinder<'_> {
    type Break = ();
    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Call { callee, .. } => {
                if callee == "sleep" {
                    self.found = true;
                    return Err(());
                }
                walk_expr(self, expr)
            }
            PirExpr::MethodCall {
                receiver, method, ..
            } => {
                if self.is_suspending_method(receiver, method) {
                    self.found = true;
                    return Err(());
                }
                walk_expr(self, expr)
            }
            PirExpr::Word { .. }
            | PirExpr::Format(_)
            | PirExpr::List { .. }
            | PirExpr::RecordLit { .. }
            | PirExpr::CheckContract { .. }
            | PirExpr::CheckRecord { .. }
            | PirExpr::Ternary { .. }
            | PirExpr::Range { .. }
            | PirExpr::FieldExpr { .. }
            | PirExpr::Unary { .. }
            | PirExpr::Binary { .. }
            | PirExpr::IndirectCall { .. }
            | PirExpr::Index { .. }
            | PirExpr::Slice { .. }
            | PirExpr::As { .. }
            | PirExpr::CheckRange { .. }
            | PirExpr::Is { .. }
            | PirExpr::OrElse { .. }
            | PirExpr::Lambda { .. }
            | PirExpr::Spread(_)
            | PirExpr::ForExpr(..) => walk_expr(self, expr),
            PirExpr::Int(_)
            | PirExpr::Float(_)
            | PirExpr::Decimal(_)
            | PirExpr::Quantity { .. }
            | PirExpr::Bool(_)
            | PirExpr::Null
            | PirExpr::Text(_)
            | PirExpr::Var(..)
            | PirExpr::Field { .. }
            | PirExpr::ListLen(_) => Ok(()),
        }
    }
}

pub(super) fn module_has_suspending_io(module: &PirModule) -> bool {
    let mut db_bindings: Vec<&str> = module
        .imports
        .iter()
        .filter(|(p, _)| p == "std/db")
        .map(|(_, alias)| alias.as_str())
        .collect();
    if !db_bindings.contains(&"db") {
        db_bindings.push("db");
    }
    let mut http_bindings: Vec<&str> = module
        .imports
        .iter()
        .filter(|(p, _)| p == "std/http")
        .map(|(_, alias)| alias.as_str())
        .collect();
    if !http_bindings.contains(&"http") {
        http_bindings.push("http");
    }
    let mut finder = AsyncIoFinder {
        found: false,
        db_bindings,
        http_bindings,
    };
    let _ = finder.block(&module.main_stmts);
    for f in &module.functions {
        if finder.found {
            break;
        }
        let _ = finder.block(&f.body);
    }
    finder.found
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

fn has_crypto_import(imports: &[(String, String)]) -> bool {
    imports.iter().any(|(p, _)| {
        matches!(
            p.as_str(),
            "std/crypto" | "std/encoding" | "std/cert" | "std/jwt" | "std/paseto" | "std/iso"
        )
    })
}

fn has_time_import(imports: &[(String, String)]) -> bool {
    imports
        .iter()
        .any(|(p, _)| matches!(p.as_str(), "std/time" | "std/iso"))
}

fn has_protocols_import(imports: &[(String, String)]) -> bool {
    imports.iter().any(|(p, _)| {
        matches!(
            p.as_str(),
            "std/ble"
                | "std/wifi"
                | "std/mqtt"
                | "std/coap"
                | "std/quic"
                | "std/grpc"
                | "std/rpc"
                | "std/hid"
                | "std/usb"
                | "std/sdio"
                | "std/ram"
        )
    })
}

fn has_data_import(imports: &[(String, String)]) -> bool {
    imports.iter().any(|(p, _)| {
        matches!(
            p.as_str(),
            "std/json"
                | "std/data"
                | "std/csv"
                | "std/board"
                | "std/queue"
                | "std/html"
                | "std/stats"
                | "std/map"
                | "std/set"
                | "std/bytes"
                | "std/buf"
                | "std/once"
                | "std/pool"
                | "std/frame"
                | "std/plot"
                | "std/integrate"
                | "std/optimize"
                | "std/bpe"
                | "std/db"
                | "std/iso"
                | "std/gpu"
                | "std/pqc"
                | "std/compress"
                | "std/ui"
                | "std/mem"
        )
    })
}

fn uses_mem_system_method(module: &PirModule) -> bool {
    struct Finder<'a>(&'a [&'a str]);
    impl Visitor for Finder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::MethodCall {
                receiver, method, ..
            } = expr
                && matches!(receiver.as_ref(), PirExpr::Var(r, _) if self.0.contains(&r.as_str()))
                && method != "limit"
            {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    let bindings: Vec<&str> = module
        .imports
        .iter()
        .filter(|(p, _)| p == "std/mem")
        .map(|(_, alias)| alias.as_str())
        .collect();
    if bindings.is_empty() {
        return false;
    }
    let mut finder = Finder(&bindings);
    finder.block(&module.main_stmts).is_err()
        || module
            .functions
            .iter()
            .any(|f| finder.block(&f.body).is_err())
        || module.tests.iter().any(|t| finder.block(&t.body).is_err())
}

fn has_system_import(imports: &[(String, String)]) -> bool {
    imports.iter().any(|(p, _)| {
        matches!(
            p.as_str(),
            "std/os"
                | "std/net"
                | "std/probe"
                | "std/fixed"
                | "std/testing"
                | "std/meta"
                | "std/otel"
        )
    })
}

fn has_non_scalar_params(module: &PirModule) -> bool {
    module.functions.iter().any(|f| {
        f.params
            .iter()
            .any(|(_, ty)| !matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Text | Ty::List(_)))
    })
}

fn imported_feature_bits(imports: &[(String, String)]) -> u32 {
    let imported = |name: &str| imports.iter().any(|(path, _)| path == name);
    let pairs = [
        (has_time_import(imports), StdRuntimeFeatures::TIME),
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
        (has_crypto_import(imports), StdRuntimeFeatures::CRYPTO),
        (imported("std/pqc"), StdRuntimeFeatures::PQC),
        (imported("std/compress"), StdRuntimeFeatures::COMPRESS),
        (imported("std/ui"), StdRuntimeFeatures::UI),
        (has_protocols_import(imports), StdRuntimeFeatures::PROTOCOLS),
        (imported("std/bits"), StdRuntimeFeatures::BITS),
        (imported("std/bytes"), StdRuntimeFeatures::BYTES_BUF),
        (imported("std/buf"), StdRuntimeFeatures::BYTES_BUF),
        (imported("std/once"), StdRuntimeFeatures::BYTES_BUF),
        (imported("std/pool"), StdRuntimeFeatures::BYTES_BUF),
    ];
    pairs
        .into_iter()
        .filter_map(|(enabled, flag)| enabled.then_some(flag))
        .fold(0, std::ops::BitOr::bitor)
}

fn needs_data_flag(module: &PirModule, system: bool, reactor: bool) -> bool {
    let imports = &module.imports;
    system
        || reactor
        || has_data_import(imports)
        || has_sci_import(imports)
        || has_crypto_import(imports)
        || has_time_import(imports)
        || !module.records.is_empty()
        || !module.type_checks.is_empty()
        || module_needs_data_runtime(module)
        || has_non_scalar_params(module)
}

pub(super) fn extra_body_feature_bits<'a>(
    force_data: bool,
    bodies: impl IntoIterator<Item = &'a str>,
) -> u32 {
    if force_data || bodies.into_iter().any(body_needs_data_syms) {
        StdRuntimeFeatures::DATA
    } else {
        0
    }
}

pub(super) fn body_needs_data_syms(body: &str) -> bool {
    const SYMS: &[&str] = &[
        "prpl_scope_begin(",
        "prpl_scope_end(",
        "pv_keep_val(",
        "prpl_limit_enter(",
        "pv_std_text(",
        "pv_std_data(",
        "prpl_i64_in_range(",
        "pv_check_merged_ranges(",
        "prpl_cap_start(",
    ];
    SYMS.iter().any(|sym| body.contains(sym))
}

fn needs_system_flag(module: &PirModule, http: bool, stage_rpc: bool) -> bool {
    let imports = &module.imports;
    let has_span = module.functions.iter().any(|f| f.span_name.is_some());
    http || stage_rpc
        || imports.iter().any(|(path, _)| path == "std/db")
        || has_protocols_import(imports)
        || has_system_import(imports)
        || uses_mem_system_method(module)
        || has_span
        || module.build_meta.profile_otel
}

pub(super) fn std_runtime_features(module: &PirModule) -> StdRuntimeFeatures {
    let imports = &module.imports;
    let imported = |name: &str| imports.iter().any(|(path, _)| path == name);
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
    let system = needs_system_flag(module, http, stage_rpc);
    let reactor = system || module_has_suspending_io(module);
    let path = http || imported("std/path");
    let data = needs_data_flag(module, system, reactor);
    let base_bits = [
        (data, StdRuntimeFeatures::DATA),
        (http, StdRuntimeFeatures::HTTP),
        (stage_rpc, StdRuntimeFeatures::STAGE_RPC),
        (regex_fs, StdRuntimeFeatures::REGEX_FS),
        (grep, StdRuntimeFeatures::GREP),
        (needs_zone_data(module), StdRuntimeFeatures::ZONES),
        (module_uses_yaml(module), StdRuntimeFeatures::YAML),
        (path, StdRuntimeFeatures::PATH),
        (reactor, StdRuntimeFeatures::REACTOR),
        (system, StdRuntimeFeatures::SYSTEM),
        (
            uses_method(module, &["sha256"]),
            StdRuntimeFeatures::FILE_DIGEST,
        ),
    ]
    .into_iter()
    .filter_map(|(enabled, flag)| enabled.then_some(flag))
    .fold(0, std::ops::BitOr::bitor);
    StdRuntimeFeatures::from_bits(base_bits | imported_feature_bits(imports))
}

fn str_requires_tls(s: &str, has_http_or_net: bool, has_db: bool) -> bool {
    let lower = s.to_ascii_lowercase();
    if has_http_or_net && lower.contains("https://") {
        return true;
    }
    has_db
        && (lower.contains("sslmode=require")
            || lower.contains("sslmode=verify-ca")
            || lower.contains("sslmode=verify-full"))
}

struct TlsFinder<'a> {
    http_bindings: Vec<&'a str>,
    net_bindings: Vec<&'a str>,
    has_db: bool,
}

impl TlsFinder<'_> {
    fn is_tls_method(&self, receiver: &PirExpr, method: &str) -> bool {
        let PirExpr::Var(name, _) = receiver else {
            return false;
        };
        (self.http_bindings.contains(&name.as_str()) && method == "serve_tls")
            || (self.net_bindings.contains(&name.as_str()) && method.starts_with("tls_"))
    }
}

impl Visitor for TlsFinder<'_> {
    type Break = ();
    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::MethodCall {
                receiver, method, ..
            } => {
                if self.is_tls_method(receiver, method) {
                    return Err(());
                }
                walk_expr(self, expr)
            }
            PirExpr::Text(s) => {
                let has_http_or_net =
                    !self.http_bindings.is_empty() || !self.net_bindings.is_empty();
                if str_requires_tls(s, has_http_or_net, self.has_db) {
                    return Err(());
                }
                Ok(())
            }
            PirExpr::Format(parts) => {
                let has_http_or_net =
                    !self.http_bindings.is_empty() || !self.net_bindings.is_empty();
                if parts.iter().any(|p| {
                    matches!(p, PirPrintPart::Lit(s) if str_requires_tls(s, has_http_or_net, self.has_db))
                }) {
                    return Err(());
                }
                walk_expr(self, expr)
            }
            PirExpr::Word { .. }
            | PirExpr::List { .. }
            | PirExpr::RecordLit { .. }
            | PirExpr::CheckContract { .. }
            | PirExpr::CheckRecord { .. }
            | PirExpr::Ternary { .. }
            | PirExpr::Range { .. }
            | PirExpr::FieldExpr { .. }
            | PirExpr::Unary { .. }
            | PirExpr::Binary { .. }
            | PirExpr::Call { .. }
            | PirExpr::IndirectCall { .. }
            | PirExpr::Index { .. }
            | PirExpr::Slice { .. }
            | PirExpr::As { .. }
            | PirExpr::CheckRange { .. }
            | PirExpr::Is { .. }
            | PirExpr::OrElse { .. }
            | PirExpr::Lambda { .. }
            | PirExpr::Spread(_)
            | PirExpr::ForExpr(..) => walk_expr(self, expr),
            PirExpr::Int(_)
            | PirExpr::Float(_)
            | PirExpr::Decimal(_)
            | PirExpr::Quantity { .. }
            | PirExpr::Bool(_)
            | PirExpr::Null
            | PirExpr::Var(..)
            | PirExpr::Field { .. }
            | PirExpr::ListLen(_) => Ok(()),
        }
    }
}

/// Return `true` when `module` uses TLS (`http.serve_tls`, `net.tls_*`, `https://` URLs,
/// or `std/db` connections with `sslmode=require|verify-ca|verify-full`).
pub fn module_uses_tls(module: &PirModule) -> bool {
    let bindings = |path: &str| -> Vec<&str> {
        module
            .imports
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, alias)| alias.as_str())
            .collect()
    };
    let mut finder = TlsFinder {
        http_bindings: bindings("std/http"),
        net_bindings: bindings("std/net"),
        has_db: module.imports.iter().any(|(p, _)| p == "std/db"),
    };
    finder.block(&module.main_stmts).is_err()
        || module
            .functions
            .iter()
            .any(|f| finder.block(&f.body).is_err())
        || module.tests.iter().any(|t| finder.block(&t.body).is_err())
}

struct CallCollector<'a> {
    module: &'a PirModule,
    reachable: std::collections::BTreeSet<usize>,
    queue: Vec<usize>,
}

impl CallCollector<'_> {
    fn mark_callee(&mut self, name: &str) {
        for (idx, func) in self.module.functions.iter().enumerate() {
            let base = func.name.split('$').next().unwrap_or(&func.name);
            if (func.name == name || base == name) && self.reachable.insert(idx) {
                self.queue.push(idx);
            }
        }
    }
}

impl Visitor for CallCollector<'_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if let PirExpr::Call { callee, .. } | PirExpr::Var(callee, _) = expr {
            self.mark_callee(callee);
        }
        walk_expr(self, expr)
    }
}

/// Return the indices of `module.functions` transitively reachable from `test_index`.
pub(crate) fn reachable_fn_indices(
    module: &PirModule,
    test_index: usize,
) -> std::collections::BTreeSet<usize> {
    let mut collector = CallCollector {
        module,
        reachable: std::collections::BTreeSet::new(),
        queue: Vec::new(),
    };
    if let Some(test) = module.tests.get(test_index) {
        let _ = collector.block(&test.body);
    }
    let mut cursor = 0;
    while let Some(&idx) = collector.queue.get(cursor) {
        cursor += 1;
        let _ = collector.block(&module.functions[idx].body);
    }
    collector.reachable
}

/// Emit `#define` feature macros (`PRPL_MODULE_HAS_*`, `PRPL_OMIT_*`) prior to the C11 runtime.
pub(super) fn emit_runtime_feature_macros(
    head: &mut String,
    module: &PirModule,
    resolved_features: StdRuntimeFeatures,
) {
    if module_has_suspending_io(module) {
        head.push_str("#define PRPL_MODULE_HAS_ASYNC 1\n");
    }
    if module.imports.iter().any(|(path, _)| path == "std/board") {
        head.push_str("#define PRPL_MODULE_HAS_BOARDS 1\n");
    }
    if omit_json_validation(module, resolved_features) {
        head.push_str("#define PRPL_OMIT_JSON_VALIDATION 1\n");
    }
    if omit_decimal_runtime(module) {
        head.push_str("#define PRPL_OMIT_DECIMAL 1\n");
    }
}

/// Return `true` when `module` cannot produce `PRPL_JSON_SOURCE` or `PV_CSV` values,
/// allowing `pv_validation_input`/`pv_union_input` to skip `pv_parse_json` so the linker
/// can dead-strip JSON/Eisel-Lemire tables (`prpl_pow10_table`) from scalar workloads.
pub(super) fn omit_json_validation(module: &PirModule, features: StdRuntimeFeatures) -> bool {
    const JSON_FEATURE_MASK: u32 = StdRuntimeFeatures::HTTP
        | StdRuntimeFeatures::STAGE_RPC
        | StdRuntimeFeatures::REGEX_FS
        | StdRuntimeFeatures::CRYPTO
        | StdRuntimeFeatures::FRAME
        | StdRuntimeFeatures::DB
        | StdRuntimeFeatures::YAML;
    let imports_json_producer = module.imports.iter().any(|(p, _)| {
        matches!(
            p.as_str(),
            "std/json"
                | "std/data"
                | "std/csv"
                | "std/http"
                | "std/net"
                | "std/resp"
                | "std/crypto"
                | "std/jwt"
                | "std/paseto"
                | "std/stage"
                | "std/system"
                | "std/fs"
                | "std/db"
                | "std/frame"
        )
    });
    if !module.records.is_empty()
        || !module.tests.is_empty()
        || imports_json_producer
        || features.has(JSON_FEATURE_MASK)
    {
        return false;
    }
    !uses_call(module, &["json", "parse_json", "from_json", "load_csv"])
}

/// Return `true` when `module` cannot construct `PV_DECIMAL` values, allowing
/// `pv_dec_val_*` stubs to let `--gc-sections` dead-strip `pv_std_decimal` and bignum formatting.
pub(super) fn omit_decimal_runtime(module: &PirModule) -> bool {
    struct DecFinder;
    impl Visitor for DecFinder {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Decimal(_) => Err(()),
                PirExpr::Call { callee, .. } if callee == "decimal" => Err(()),
                PirExpr::As { target_name, .. } if target_name == "decimal" => Err(()),
                _ => walk_expr(self, expr),
            }
        }
    }
    if !module.records.is_empty()
        || !module.tests.is_empty()
        || module
            .imports
            .iter()
            .any(|(p, _)| matches!(p.as_str(), "std/decimal" | "std/money" | "std/finance"))
    {
        return false;
    }
    let mut finder = DecFinder;
    !(finder.block(&module.main_stmts).is_err()
        || module
            .functions
            .iter()
            .any(|f| finder.block(&f.body).is_err()))
}

fn uses_call(module: &PirModule, names: &[&str]) -> bool {
    struct CallFinder<'a>(&'a [&'a str]);
    impl Visitor for CallFinder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Call { callee, .. } = expr
                && self.0.contains(&callee.as_str())
            {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    let mut finder = CallFinder(names);
    finder.block(&module.main_stmts).is_err()
        || module
            .functions
            .iter()
            .any(|f| finder.block(&f.body).is_err())
        || module.tests.iter().any(|t| finder.block(&t.body).is_err())
}

/// Emit ELF `.text.hot.c<id>` / `.text.cold` section attribute for zero-PGO hot/cold layout (`Task 6.7`).
///
/// Only emits `.text.hot.c<id>` on functions containing a loop (`IDIOM_LOOP`) so tiny
/// `static inline` unboxed leaf helpers stay in the default section and inline cleanly
/// into their hot-loop callers without cross-section penalties.
pub(super) fn emit_cluster_section_attr(out: &mut String, f: &prpl_pir::PirFn) {
    if let Some(cid) = f.markers.cluster_id
        && !f.markers.is_cold
        && (f.markers.idiom_mask & prpl_pir::CompilerMarkers::IDIOM_LOOP) != 0
    {
        use std::fmt::Write as _;
        let _ = writeln!(
            out,
            "#if defined(__linux__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && (defined(__GNUC__) || defined(__clang__))\n__attribute__((section(\".text.hot.c{cid}\")))\n#endif"
        );
    } else if f.markers.is_cold || f.markers.inferred_cold {
        out.push_str(
            "#if defined(__linux__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && (defined(__GNUC__) || defined(__clang__))\n__attribute__((section(\".text.cold\")))\n#endif\n",
        );
    }
}

#[cfg(test)]
#[path = "features_tests.rs"]
mod tests;
