//! Proof-Carrying Optimization (PCO) certificate ledger (`Task 6.4`).
//!
//! Every speculative optimization decision (`RegionRewind`, `BoundsCheckElision`,
//! `PureStreamFusion`, `StorageReuse`) must pass through [`PcoLedger::select_if_proved`].
//! The gate is strictly fail-closed: only [`OptEvidence::Proved`] enables an
//! optimization; `Bounded`, `Tested`, `Unknown`, and `Failed` record `selected = false`
//! and force fallback to the original validated IR.

use crate::facts::{EffectClass, ModuleFacts, classify_builtin};
use crate::regions::{RewindKind, analyze_loop_region};
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirPrintPart, PirStmt};
use std::collections::BTreeMap;

/// Five-state proof evidence lattice for compiler optimization decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptEvidence {
    /// Formally or statically proved sound; eligible for optimization.
    Proved,
    /// Checked only up to a finite bound; must fail closed.
    Bounded,
    /// Observed on concrete test inputs only; must fail closed.
    Tested,
    /// Analysis could not establish soundness; must fail closed.
    Unknown,
    /// Analysis or verifier found a counterexample; must fail closed.
    Failed,
}

impl OptEvidence {
    /// Canonical string representation for JSON PCO receipts.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proved => "Proved",
            Self::Bounded => "Bounded",
            Self::Tested => "Tested",
            Self::Unknown => "Unknown",
            Self::Failed => "Failed",
        }
    }
}

/// Optimization class tracked by the proof-carrying ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptKind {
    /// Arena or child-scope loop rewind (`LoopRegionPlan`).
    RegionRewind,
    /// Array/list bounds-check elimination on proven `0..len(arr)` induction.
    BoundsCheckElision,
    /// Pure stream or comprehension stage fusion.
    PureStreamFusion,
    /// In-place storage reuse for uniquely owned buffers.
    StorageReuse,
}

impl OptKind {
    /// Canonical string representation for JSON PCO receipts.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RegionRewind => "RegionRewind",
            Self::BoundsCheckElision => "BoundsCheckElision",
            Self::PureStreamFusion => "PureStreamFusion",
            Self::StorageReuse => "StorageReuse",
        }
    }
}

/// Verifiable optimization certificate recorded for one IR site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptCertificate {
    /// Optimization category.
    pub kind: OptKind,
    /// Enclosing PIR function name (`"<main>"` for top-level statements).
    pub function: String,
    /// Deterministic site identifier within the function.
    pub site: String,
    /// Evidence level produced by the analysis pass.
    pub evidence: OptEvidence,
    /// True only when `evidence == OptEvidence::Proved`.
    pub selected: bool,
    /// Plain-English justification for selection or fallback.
    pub reason: String,
}

/// Proof-carrying optimization ledger with mandatory fail-closed gating.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PcoLedger {
    /// Certificates emitted in deterministic traversal order.
    pub certificates: Vec<OptCertificate>,
}

impl PcoLedger {
    /// Create an empty proof-carrying optimization ledger.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            certificates: Vec::new(),
        }
    }

    /// Record a certificate and select the optimization only when `evidence == OptEvidence::Proved`.
    ///
    /// Any non-proved state (`Bounded`, `Tested`, `Unknown`, `Failed`) records
    /// `selected = false` and returns `false`, forcing fallback to validated IR.
    pub fn select_if_proved(
        &mut self,
        kind: OptKind,
        function: impl Into<String>,
        site: impl Into<String>,
        evidence: OptEvidence,
        reason: impl Into<String>,
    ) -> bool {
        let selected = evidence == OptEvidence::Proved;
        self.certificates.push(OptCertificate {
            kind,
            function: function.into(),
            site: site.into(),
            evidence,
            selected,
            reason: reason.into(),
        });
        selected
    }

    /// Count certificates whose optimization was selected (`selected == true`).
    #[must_use]
    pub fn selected_count(&self) -> usize {
        self.certificates.iter().filter(|c| c.selected).count()
    }

    /// Count certificates that failed closed to the safe fallback (`selected == false`).
    #[must_use]
    pub fn fallback_count(&self) -> usize {
        self.certificates.iter().filter(|c| !c.selected).count()
    }

    /// Serialize this ledger to deterministic JSON for `--emit-pco <path>` verification (`Task 9.6`).
    #[must_use]
    pub fn to_json(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::from("{\n");
        let _ = writeln!(out, "  \"schema_version\": 1,");
        let _ = writeln!(out, "  \"selected_count\": {},", self.selected_count());
        let _ = writeln!(out, "  \"fallback_count\": {},", self.fallback_count());
        out.push_str("  \"certificates\": [");
        for (idx, cert) in self.certificates.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str("\n    {\n");
            let _ = writeln!(out, "      \"kind\": \"{}\",", cert.kind.as_str());
            let _ = writeln!(
                out,
                "      \"function\": \"{}\",",
                json_escape(&cert.function)
            );
            let _ = writeln!(out, "      \"site\": \"{}\",", json_escape(&cert.site));
            let _ = writeln!(out, "      \"evidence\": \"{}\",", cert.evidence.as_str());
            let _ = writeln!(out, "      \"selected\": {},", cert.selected);
            let _ = writeln!(out, "      \"reason\": \"{}\"", json_escape(&cert.reason));
            out.push_str("    }");
        }
        if !self.certificates.is_empty() {
            out.push('\n');
            out.push_str("  ");
        }
        out.push_str("]\n}\n");
        out
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// Certify whether a single loop body is proved rewindable by [`PcoLedger::select_if_proved`].
///
/// Used by C11/LLVM loop lowering (`Task 9.2`) so arena/scope rewind activates ONLY
/// when the PCO ledger issues [`OptEvidence::Proved`].
#[must_use]
pub fn certify_loop_rewind(module: &PirModule, function: &str, body: &[PirStmt]) -> OptCertificate {
    let plan = analyze_loop_region(module, body);
    let mut ledger = PcoLedger::new();
    let (evidence, reason) = match plan.rewind_kind {
        RewindKind::Arena if !plan.escapes => (
            OptEvidence::Proved,
            "loop region proved arena-rewindable with zero escaping aliases",
        ),
        RewindKind::Scope if !plan.escapes => (
            OptEvidence::Proved,
            "loop region proved scope-rewindable with zero escaping aliases",
        ),
        _ => (
            OptEvidence::Unknown,
            "loop region has escaping or unhandled alias; keep safe allocation",
        ),
    };
    let _ = ledger.select_if_proved(OptKind::RegionRewind, function, "loop", evidence, reason);
    ledger
        .certificates
        .pop()
        .expect("select_if_proved always records one certificate")
}

/// Certify whether `for var in start..end` proves `BoundsCheckElision` for `arr[var]` (`Task 9.3`).
///
/// Returns `Some(arr_name)` ONLY when [`PcoLedger::select_if_proved`] issues
/// [`OptEvidence::Proved`] (`start == 0`, `!inclusive`, `end == len(arr)`, and neither
/// `arr` nor `var` is mutated in `body`).
#[must_use]
pub fn certify_range_bounds_target(
    module: &PirModule,
    function: &str,
    var: &str,
    start: &PirExpr,
    end: &PirExpr,
    inclusive: bool,
    body: &[PirStmt],
) -> Option<String> {
    let mut ledger = PcoLedger::new();
    if matches!(start, PirExpr::Int(0))
        && !inclusive
        && let Some(arr) = extract_len_target(end)
        && !var_mutated_in_stmts(module, body, arr)
        && !var_mutated_in_stmts(module, body, var)
    {
        if ledger.select_if_proved(
            OptKind::BoundsCheckElision,
            function,
            format!("range:{var}:0..len({arr})"),
            OptEvidence::Proved,
            format!("induction `{var}` in `0..len({arr})` with immutable `{arr}`"),
        ) {
            return Some(arr.to_owned());
        }
    } else {
        let _ = ledger.select_if_proved(
            OptKind::BoundsCheckElision,
            function,
            format!("range:{var}"),
            OptEvidence::Unknown,
            "range bounds proof unavailable or array mutated; keep checked indexing",
        );
    }
    None
}

/// Analyze `module` and emit verifiable optimization certificates for region rewinds,
/// bounds-check elision, and pure stream fusion.
#[must_use]
pub fn certify_module(module: &PirModule) -> PcoLedger {
    let facts = ModuleFacts::analyze(module);
    let mut ledger = PcoLedger::new();
    let empty_bounds = BTreeMap::new();

    for func in &module.functions {
        let mut site_counter = 0;
        let mut ctx = CertifyCtx {
            module,
            facts: &facts,
            function: &func.name,
            site_counter: &mut site_counter,
            ledger: &mut ledger,
        };
        ctx.certify_stmts(&func.body, &empty_bounds);
        let _ = crate::storage_reuse::certify_storage_reuse_stmts(
            &func.body,
            &func.name,
            &mut site_counter,
            &mut ledger,
        );
    }

    if !module.main_stmts.is_empty() {
        let mut site_counter = 0;
        let mut ctx = CertifyCtx {
            module,
            facts: &facts,
            function: "<main>",
            site_counter: &mut site_counter,
            ledger: &mut ledger,
        };
        ctx.certify_stmts(&module.main_stmts, &empty_bounds);
        let _ = crate::storage_reuse::certify_storage_reuse_stmts(
            &module.main_stmts,
            "<main>",
            &mut site_counter,
            &mut ledger,
        );
    }

    ledger
}

struct CertifyCtx<'a> {
    module: &'a PirModule,
    facts: &'a ModuleFacts,
    function: &'a str,
    site_counter: &'a mut usize,
    ledger: &'a mut PcoLedger,
}

impl CertifyCtx<'_> {
    fn next_site(&mut self, prefix: &str) -> String {
        let id = *self.site_counter;
        *self.site_counter += 1;
        format!("{prefix}#{id}")
    }

    fn certify_stmts(&mut self, stmts: &[PirStmt], proven_bounds: &BTreeMap<String, String>) {
        for stmt in stmts {
            self.certify_stmt(stmt, proven_bounds);
        }
    }

    fn certify_stmt(&mut self, stmt: &PirStmt, proven_bounds: &BTreeMap<String, String>) {
        match stmt {
            PirStmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => {
                self.certify_expr(start, proven_bounds);
                self.certify_expr(end, proven_bounds);
                self.emit_region_rewind(body);
                let inner = self.extend_bounds(proven_bounds, var, start, end, *inclusive, body);
                self.certify_stmts(body, &inner);
            }
            PirStmt::ForEach { iter, body, .. } | PirStmt::While { cond: iter, body } => {
                self.certify_expr(iter, proven_bounds);
                self.certify_loop_body(body, proven_bounds);
            }
            PirStmt::CapFor {
                start, end, body, ..
            } => {
                self.certify_expr(start, proven_bounds);
                self.certify_expr(end, proven_bounds);
                self.certify_loop_body(body, proven_bounds);
            }
            PirStmt::ForRecordList { body, .. } | PirStmt::Forever { body } => {
                self.certify_loop_body(body, proven_bounds);
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                self.certify_expr(cond, proven_bounds);
                self.certify_stmts(then_body, proven_bounds);
                self.certify_stmts(else_body, proven_bounds);
            }
            PirStmt::MemLimit { body, .. } => self.certify_stmts(body, proven_bounds),
            _ => self.certify_leaf_stmt(stmt, proven_bounds),
        }
    }

    fn certify_leaf_stmt(&mut self, stmt: &PirStmt, proven_bounds: &BTreeMap<String, String>) {
        match stmt {
            PirStmt::Let { value, .. }
            | PirStmt::LetPattern { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Defer(value)
            | PirStmt::Yield(value)
            | PirStmt::Return(Some(value))
            | PirStmt::Exit(Some(value))
            | PirStmt::Expr(value) => self.certify_expr(value, proven_bounds),
            PirStmt::AssignTarget { target, value, .. } => {
                self.certify_expr(target, proven_bounds);
                self.certify_expr(value, proven_bounds);
            }
            PirStmt::Assert { cond, message, .. } => {
                self.certify_expr(cond, proven_bounds);
                self.certify_expr(message, proven_bounds);
            }
            PirStmt::Print(parts) => {
                for part in parts {
                    if let PirPrintPart::Expr(expr, _) = part {
                        self.certify_expr(expr, proven_bounds);
                    }
                }
            }
            _ => {}
        }
    }

    fn certify_loop_body(&mut self, body: &[PirStmt], proven_bounds: &BTreeMap<String, String>) {
        self.emit_region_rewind(body);
        let filtered = self.filter_unmutated_bounds(proven_bounds, body);
        self.certify_stmts(body, &filtered);
    }

    fn emit_region_rewind(&mut self, body: &[PirStmt]) {
        let plan = analyze_loop_region(self.module, body);
        let site = self.next_site("loop");
        match plan.rewind_kind {
            RewindKind::Arena if !plan.escapes => {
                self.ledger.select_if_proved(
                    OptKind::RegionRewind,
                    self.function,
                    site,
                    OptEvidence::Proved,
                    "loop region proved arena-rewindable with zero escaping aliases",
                );
            }
            RewindKind::Scope if !plan.escapes => {
                self.ledger.select_if_proved(
                    OptKind::RegionRewind,
                    self.function,
                    site,
                    OptEvidence::Proved,
                    "loop region proved scope-rewindable with zero escaping aliases",
                );
            }
            _ => {
                self.ledger.select_if_proved(
                    OptKind::RegionRewind,
                    self.function,
                    site,
                    OptEvidence::Unknown,
                    "loop region has escaping or unhandled alias; keep safe allocation",
                );
            }
        }
    }

    fn filter_unmutated_bounds(
        &self,
        proven_bounds: &BTreeMap<String, String>,
        body: &[PirStmt],
    ) -> BTreeMap<String, String> {
        proven_bounds
            .iter()
            .filter(|(idx, arr)| {
                !var_mutated_in_stmts(self.module, body, idx)
                    && !var_mutated_in_stmts(self.module, body, arr)
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    fn extend_bounds(
        &self,
        proven_bounds: &BTreeMap<String, String>,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        body: &[PirStmt],
    ) -> BTreeMap<String, String> {
        let mut inner = self.filter_unmutated_bounds(proven_bounds, body);
        inner.remove(var);
        if matches!(start, PirExpr::Int(0))
            && !inclusive
            && let Some(arr) = extract_len_target(end)
            && !var_mutated_in_stmts(self.module, body, arr)
            && !var_mutated_in_stmts(self.module, body, var)
        {
            inner.insert(var.to_owned(), arr.to_owned());
        }
        inner
    }

    fn certify_expr(&mut self, expr: &PirExpr, proven_bounds: &BTreeMap<String, String>) {
        let mut visitor = ExprCertifier {
            ctx: self,
            proven_bounds,
        };
        let _ = visitor.expr(expr);
    }

    fn emit_bounds_cert(
        &mut self,
        base: &PirExpr,
        index: &PirExpr,
        proven_bounds: &BTreeMap<String, String>,
    ) {
        let site = self.next_site("index");
        if let (PirExpr::Var(arr, _), PirExpr::Var(idx, _)) = (base, index)
            && proven_bounds.get(idx).is_some_and(|bound| bound == arr)
        {
            self.ledger.select_if_proved(
                OptKind::BoundsCheckElision,
                self.function,
                site,
                OptEvidence::Proved,
                format!("induction `{idx}` in `0..len({arr})` with immutable `{arr}`"),
            );
            return;
        }
        self.ledger.select_if_proved(
            OptKind::BoundsCheckElision,
            self.function,
            site,
            OptEvidence::Unknown,
            "bounds proof unavailable; keep checked indexing",
        );
    }

    fn emit_stream_cert(&mut self, pure: bool, label: &str) {
        let site = self.next_site("stream");
        if pure {
            self.ledger.select_if_proved(
                OptKind::PureStreamFusion,
                self.function,
                site,
                OptEvidence::Proved,
                format!("pure stream stage `{label}` has no I/O or mutation effects"),
            );
        } else {
            self.ledger.select_if_proved(
                OptKind::PureStreamFusion,
                self.function,
                site,
                OptEvidence::Unknown,
                format!("stream stage `{label}` has potential side effects; keep unfused"),
            );
        }
    }
}

struct ExprCertifier<'a, 'b> {
    ctx: &'a mut CertifyCtx<'b>,
    proven_bounds: &'a BTreeMap<String, String>,
}

impl Visitor for ExprCertifier<'_, '_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        self.ctx.certify_stmt(stmt, self.proven_bounds);
        Ok(())
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Index { base, index, .. } => {
                self.expr(base)?;
                self.expr(index)?;
                self.ctx.emit_bounds_cert(base, index, self.proven_bounds);
                return Ok(());
            }
            PirExpr::ForExpr(inner, _) => {
                let pure = stmt_is_pure(inner, self.ctx.facts);
                self.ctx.emit_stream_cert(pure, "comprehension");
                self.ctx.certify_stmt(inner, self.proven_bounds);
                return Ok(());
            }
            PirExpr::Call { callee, args, .. } if is_stream_stage(callee) => {
                let pure = args.iter().all(|a| expr_is_pure(a, self.ctx.facts));
                self.ctx.emit_stream_cert(pure, callee);
            }
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            } if is_stream_stage(method) => {
                let pure = expr_is_pure(receiver, self.ctx.facts)
                    && args.iter().all(|a| expr_is_pure(a, self.ctx.facts));
                self.ctx.emit_stream_cert(pure, method);
            }
            _ => {}
        }
        walk_expr(self, expr)
    }
}

fn is_stream_stage(name: &str) -> bool {
    matches!(name, "map" | "filter" | "take" | "reduce" | "flat_map")
}

fn extract_len_target(expr: &PirExpr) -> Option<&str> {
    match expr {
        PirExpr::ListLen(name) => Some(name.as_str()),
        PirExpr::Call { callee, args, .. } if callee == "len" => match args.as_slice() {
            [PirExpr::Var(name, _)] => Some(name.as_str()),
            _ => None,
        },
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } if method == "len" && args.is_empty() => match receiver.as_ref() {
            PirExpr::Var(name, _) => Some(name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

fn root_var_name(expr: &PirExpr) -> Option<&str> {
    match expr {
        PirExpr::Var(name, _) => Some(name.as_str()),
        PirExpr::Index { base, .. } | PirExpr::FieldExpr { base, .. } => root_var_name(base),
        PirExpr::Field { base, .. } => Some(base.as_str()),
        _ => None,
    }
}

fn var_mutated_in_stmts(module: &PirModule, stmts: &[PirStmt], target: &str) -> bool {
    struct MutationChecker<'a> {
        module: &'a PirModule,
        target: &'a str,
    }

    impl Visitor for MutationChecker<'_> {
        type Break = ();

        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            match stmt {
                PirStmt::Assign { name, .. } if name == self.target => Err(()),
                PirStmt::AssignTarget { target, .. }
                    if root_var_name(target) == Some(self.target) =>
                {
                    Err(())
                }
                _ => walk_stmt(self, stmt),
            }
        }

        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Call { callee, args, .. }
                    if passes_mut_ref(self.module, callee, args, self.target) =>
                {
                    Err(())
                }
                PirExpr::MethodCall {
                    receiver, method, ..
                } if root_var_name(receiver) == Some(self.target)
                    && matches!(
                        method.as_str(),
                        "push" | "pop" | "clear" | "insert" | "remove" | "sort" | "reverse"
                    ) =>
                {
                    Err(())
                }
                _ => walk_expr(self, expr),
            }
        }
    }

    let mut checker = MutationChecker { module, target };
    checker.block(stmts).is_err()
}

fn passes_mut_ref(module: &PirModule, callee: &str, args: &[PirExpr], target: &str) -> bool {
    module.functions.iter().any(|func| {
        func.name == callee
            && args.iter().enumerate().any(|(idx, arg)| {
                func.mut_params.get(idx).copied().unwrap_or(false)
                    && root_var_name(arg) == Some(target)
            })
    })
}

struct PurityChecker<'a> {
    facts: &'a ModuleFacts,
}

impl Visitor for PurityChecker<'_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Print(_)
            | PirStmt::LoadCsv { .. }
            | PirStmt::Exit(_)
            | PirStmt::Defer(_)
            | PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::Assert { .. } => Err(()),
            _ => walk_stmt(self, stmt),
        }
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Call { callee, .. }
                if !is_stream_stage(callee) && !self.facts.is_callee_pure(callee) =>
            {
                return Err(());
            }
            PirExpr::MethodCall { method, .. }
                if !is_stream_stage(method) && classify_builtin(method) != EffectClass::Pure =>
            {
                return Err(());
            }
            PirExpr::IndirectCall { .. } => return Err(()),
            _ => {}
        }
        walk_expr(self, expr)
    }
}

pub(crate) fn expr_is_pure(expr: &PirExpr, facts: &ModuleFacts) -> bool {
    let mut checker = PurityChecker { facts };
    checker.expr(expr).is_ok()
}

pub(crate) fn stmt_is_pure(stmt: &PirStmt, facts: &ModuleFacts) -> bool {
    let mut checker = PurityChecker { facts };
    checker.stmt(stmt).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_check::{Ty, WaitKind};
    use prpl_pir::{CompilerMarkers, PirBuildMeta, PirFn};
    use prpl_syntax::ast::{AssignOp, BinOp};
    use std::collections::BTreeSet;

    fn empty_module(functions: Vec<PirFn>, main_stmts: Vec<PirStmt>) -> PirModule {
        PirModule {
            records: BTreeMap::new(),
            record_field_c_types: BTreeMap::new(),
            record_field_arrays: BTreeMap::new(),
            type_checks: BTreeMap::new(),
            enums: BTreeMap::new(),
            packed_records: BTreeSet::new(),
            record_aligns: BTreeMap::new(),
            imports: Vec::new(),
            externs: Vec::new(),
            functions,
            main_stmts,
            tests: Vec::new(),
            proves: Vec::new(),
            build_meta: PirBuildMeta::default(),
        }
    }

    fn make_fn(name: &str, params: Vec<(String, Ty)>, body: Vec<PirStmt>) -> PirFn {
        let len = params.len();
        PirFn {
            name: name.to_owned(),
            params,
            param_defaults: vec![None; len],
            param_setup_ends: Vec::new(),
            has_rest_param: false,
            has_quantity_signature: false,
            arrays: prpl_pir::array::ArraySignature::default(),
            mut_params: vec![false; len],
            ret: Ty::Int,
            wait_kind: WaitKind::Sync,
            is_generator: false,
            is_isolated: false,
            is_gpu: false,
            is_checkpoint: false,
            stage_name: None,
            span_name: None,
            decorators: Vec::new(),
            is_decorator: false,
            markers: CompilerMarkers::default(),
            body,
        }
    }

    #[test]
    fn select_if_proved_enforces_fail_closed_lattice() {
        let mut ledger = PcoLedger::new();
        assert!(ledger.select_if_proved(
            OptKind::RegionRewind,
            "f",
            "loop#0",
            OptEvidence::Proved,
            "proved arena rewind",
        ));
        for evidence in [
            OptEvidence::Bounded,
            OptEvidence::Tested,
            OptEvidence::Unknown,
            OptEvidence::Failed,
        ] {
            assert!(!ledger.select_if_proved(
                OptKind::BoundsCheckElision,
                "f",
                "index#1",
                evidence,
                "not proved",
            ));
        }
        assert_eq!(ledger.certificates.len(), 5);
        assert_eq!(ledger.selected_count(), 1);
        assert_eq!(ledger.fallback_count(), 4);
        assert!(ledger.certificates[0].selected);
        assert!(ledger.certificates[1..].iter().all(|c| !c.selected));
    }

    #[test]
    fn certify_module_proves_safe_rewind_and_rejects_escaping_loop() {
        let safe_loop = PirStmt::ForRange {
            var: "i".to_owned(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(10),
            inclusive: false,
            body: vec![PirStmt::Let {
                input: None,
                array: None,
                name: "tmp".to_owned(),
                ty: Ty::Int,
                value: PirExpr::Var("i".to_owned(), Ty::Int),
            }],
        };
        let escaping_loop = PirStmt::ForRange {
            var: "j".to_owned(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(10),
            inclusive: false,
            body: vec![PirStmt::Expr(PirExpr::Lambda {
                params: Vec::new(),
                body: vec![PirStmt::Return(Some(PirExpr::Var("j".to_owned(), Ty::Int)))],
                ret_ty: Ty::Int,
            })],
        };
        let module = empty_module(
            vec![make_fn(
                "rewind_demo",
                Vec::new(),
                vec![safe_loop, escaping_loop],
            )],
            Vec::new(),
        );

        let ledger = certify_module(&module);
        let rewinds: Vec<_> = ledger
            .certificates
            .iter()
            .filter(|c| c.kind == OptKind::RegionRewind)
            .collect();
        assert_eq!(rewinds.len(), 2);
        assert_eq!(rewinds[0].evidence, OptEvidence::Proved);
        assert!(rewinds[0].selected);
        assert_eq!(rewinds[1].evidence, OptEvidence::Unknown);
        assert!(!rewinds[1].selected);
    }

    #[test]
    fn certify_module_bounds_check_elision_proves_immutable_range_and_rejects_mutated() {
        let idx_expr = PirExpr::Index {
            line: 1,
            base: Box::new(PirExpr::Var("arr".to_owned(), Ty::List(Box::new(Ty::Int)))),
            index: Box::new(PirExpr::Var("i".to_owned(), Ty::Int)),
            ty: Ty::Int,
        };
        let safe_bounds = PirStmt::ForRange {
            var: "i".to_owned(),
            start: PirExpr::Int(0),
            end: PirExpr::ListLen("arr".to_owned()),
            inclusive: false,
            body: vec![PirStmt::Expr(idx_expr.clone())],
        };
        let mutated_bounds = PirStmt::ForRange {
            var: "i".to_owned(),
            start: PirExpr::Int(0),
            end: PirExpr::ListLen("arr".to_owned()),
            inclusive: false,
            body: vec![
                PirStmt::Assign {
                    ty: Ty::List(Box::new(Ty::Int)),
                    line: 2,
                    name: "arr".to_owned(),
                    op: AssignOp::Set,
                    value: PirExpr::List {
                        items: Vec::new(),
                        elem_ty: Ty::Int,
                    },
                },
                PirStmt::Expr(idx_expr),
            ],
        };
        let module = empty_module(
            vec![make_fn(
                "bounds_demo",
                vec![("arr".to_owned(), Ty::List(Box::new(Ty::Int)))],
                vec![safe_bounds, mutated_bounds],
            )],
            Vec::new(),
        );

        let ledger = certify_module(&module);
        let bounds: Vec<_> = ledger
            .certificates
            .iter()
            .filter(|c| c.kind == OptKind::BoundsCheckElision)
            .collect();
        assert_eq!(bounds.len(), 2);
        assert_eq!(bounds[0].evidence, OptEvidence::Proved);
        assert!(bounds[0].selected);
        assert_eq!(bounds[1].evidence, OptEvidence::Unknown);
        assert!(!bounds[1].selected);
    }

    #[test]
    fn certify_module_stream_fusion_proves_pure_and_rejects_impure() {
        let pure_stage = PirExpr::Call {
            line: 1,
            callee: "map".to_owned(),
            args: vec![
                PirExpr::Var("xs".to_owned(), Ty::List(Box::new(Ty::Int))),
                PirExpr::Lambda {
                    params: vec![("x".to_owned(), Ty::Int)],
                    body: vec![PirStmt::Return(Some(PirExpr::Binary {
                        line: 1,
                        op: BinOp::Add,
                        left: Box::new(PirExpr::Var("x".to_owned(), Ty::Int)),
                        right: Box::new(PirExpr::Int(1)),
                        ty: Ty::Int,
                    }))],
                    ret_ty: Ty::Int,
                },
            ],
            ret_ty: Ty::List(Box::new(Ty::Int)),
        };
        let impure_stage = PirExpr::Call {
            line: 2,
            callee: "map".to_owned(),
            args: vec![
                PirExpr::Var("xs".to_owned(), Ty::List(Box::new(Ty::Int))),
                PirExpr::Lambda {
                    params: vec![("x".to_owned(), Ty::Int)],
                    body: vec![
                        PirStmt::Print(vec![PirPrintPart::Lit("side-effect".to_owned())]),
                        PirStmt::Return(Some(PirExpr::Var("x".to_owned(), Ty::Int))),
                    ],
                    ret_ty: Ty::Int,
                },
            ],
            ret_ty: Ty::List(Box::new(Ty::Int)),
        };
        let module = empty_module(
            Vec::new(),
            vec![PirStmt::Expr(pure_stage), PirStmt::Expr(impure_stage)],
        );

        let ledger = certify_module(&module);
        let streams: Vec<_> = ledger
            .certificates
            .iter()
            .filter(|c| c.kind == OptKind::PureStreamFusion)
            .collect();
        assert_eq!(streams.len(), 2);
        assert_eq!(streams[0].evidence, OptEvidence::Proved);
        assert!(streams[0].selected);
        assert_eq!(streams[0].function, "<main>");
        assert_eq!(streams[1].evidence, OptEvidence::Unknown);
        assert!(!streams[1].selected);
    }
}
