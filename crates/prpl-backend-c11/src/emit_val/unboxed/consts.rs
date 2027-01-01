//! Compile-time module-level constants for unboxed native C11 specialization.
//!
//! Top-level immutable `let` bindings whose initializers evaluate to scalar values
//! or constant numeric tables (`i8[]`, `int[]`, `float[]`) are exposed directly to
//! `prpl_ufn_*` functions — inlining scalar literals and referencing `static const`
//! `.rodata` arrays directly without boxed `prpl_val_t` fallback.

use super::{UTy, UnboxedSig};
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::bitwise::BitOp;
use prpl_types::Ty;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Compile-time module-level constant usable directly inside unboxed C11 functions.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::emit_val) enum ModuleConst {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
    I8Table(Vec<i8>),
    I64Table(Vec<i64>),
    F64Table(Vec<f64>),
}

impl ModuleConst {
    pub(super) const fn uty(&self) -> UTy {
        match self {
            Self::Int(_) => UTy::Int,
            Self::Float(_) => UTy::Float,
            Self::Bool(_) => UTy::Bool,
            Self::Text(_) => UTy::Text,
            Self::I8Table(_) | Self::I64Table(_) => UTy::IntList,
            Self::F64Table(_) => UTy::FloatList,
        }
    }

    pub(super) const fn is_scalar(&self) -> bool {
        matches!(
            self,
            Self::Int(_) | Self::Float(_) | Self::Bool(_) | Self::Text(_)
        )
    }

    pub(super) fn table_len(&self) -> Option<i64> {
        let len = match self {
            Self::I8Table(v) => v.len(),
            Self::I64Table(v) => v.len(),
            Self::F64Table(v) => v.len(),
            _ => return None,
        };
        i64::try_from(len).ok()
    }

    pub(super) fn emit_value(&self, name: &str) -> (String, UTy) {
        match self {
            Self::Int(n) => (crate::emit_val_ext::integer_literal(*n), UTy::Int),
            Self::Float(f) => (format!("{f:?}"), UTy::Float),
            Self::Bool(b) => (b.to_string(), UTy::Bool),
            Self::Text(s) => (
                format!(
                    "((prpl_utext_t){{\"{}\", {}}})",
                    crate::escape_c_str(s),
                    s.len()
                ),
                UTy::Text,
            ),
            Self::I8Table(v) => (
                format!(
                    "((prpl_uvec_i64_t){{ NULL, INT64_C({}), _prpl_uc_i8_{name}, PRPL_PACK_I8 }})",
                    v.len()
                ),
                UTy::IntList,
            ),
            Self::I64Table(v) => (
                format!(
                    "((prpl_uvec_i64_t){{ (int64_t *)_prpl_uc_i64_{name}, INT64_C({}), NULL, PRPL_WIDE }})",
                    v.len()
                ),
                UTy::IntList,
            ),
            Self::F64Table(v) => (
                format!(
                    "((prpl_uvec_f64_t){{ (double *)_prpl_uc_f64_{name}, INT64_C({}) }})",
                    v.len()
                ),
                UTy::FloatList,
            ),
        }
    }

    pub(super) fn emit_unchecked_index(&self, name: &str, idx_c: &str) -> Option<(String, UTy)> {
        match self {
            Self::I8Table(_) => Some((format!("((int64_t)_prpl_uc_i8_{name}[{idx_c}])"), UTy::Int)),
            Self::I64Table(_) => Some((format!("_prpl_uc_i64_{name}[{idx_c}]"), UTy::Int)),
            Self::F64Table(_) => Some((format!("_prpl_uc_f64_{name}[{idx_c}]"), UTy::Float)),
            _ => None,
        }
    }
}

struct MutatedGlobals<'a> {
    mut_fn_params: &'a BTreeMap<&'a str, &'a [bool]>,
    local: BTreeSet<String>,
    mutated: BTreeSet<String>,
}

impl MutatedGlobals<'_> {
    fn mark_if_global(&mut self, name: &str) {
        if !self.local.contains(name) {
            self.mutated.insert(name.to_owned());
        }
    }
}

impl Visitor for MutatedGlobals<'_> {
    type Break = std::convert::Infallible;

    fn block(&mut self, stmts: &[PirStmt]) -> Result<(), Self::Break> {
        let saved = self.local.clone();
        for stmt in stmts {
            self.stmt(stmt)?;
            match stmt {
                PirStmt::Let { name, .. } | PirStmt::LoadCsv { var_name: name, .. } => {
                    self.local.insert(name.clone());
                }
                PirStmt::LetPattern { names, .. } => self.local.extend(names.iter().cloned()),
                PirStmt::Assign { .. }
                | PirStmt::AssignTarget { .. }
                | PirStmt::If { .. }
                | PirStmt::ForRange { .. }
                | PirStmt::ForRecordList { .. }
                | PirStmt::ForEach { .. }
                | PirStmt::While { .. }
                | PirStmt::Forever { .. }
                | PirStmt::CapFor { .. }
                | PirStmt::Skip
                | PirStmt::Stop
                | PirStmt::Defer(_)
                | PirStmt::Yield(_)
                | PirStmt::MemLimit { .. }
                | PirStmt::Return(_)
                | PirStmt::Print(_)
                | PirStmt::Assert { .. }
                | PirStmt::Exit(_)
                | PirStmt::Expr(_) => {}
            }
        }
        self.local = saved;
        Ok(())
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
        match stmt {
            PirStmt::Assign { name, .. } => self.mark_if_global(name),
            PirStmt::AssignTarget {
                target: PirExpr::Index { base, .. },
                ..
            } => {
                if let PirExpr::Var(name, _) = base.as_ref() {
                    self.mark_if_global(name);
                }
            }
            PirStmt::ForRange { var, body, .. } => {
                let saved = self.local.clone();
                self.local.insert(var.clone());
                walk_stmt(self, stmt)?;
                self.local = saved;
                let _ = body;
                return Ok(());
            }
            PirStmt::ForEach { pat_names, .. } => {
                let saved = self.local.clone();
                self.local.extend(pat_names.iter().cloned());
                walk_stmt(self, stmt)?;
                self.local = saved;
                return Ok(());
            }
            PirStmt::Let { .. }
            | PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::If { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        if let PirExpr::Call { callee, args, .. } = expr
            && let Some(flags) = self.mut_fn_params.get(callee.as_str())
        {
            for (arg, &is_mut) in args.iter().zip(flags.iter()) {
                if is_mut && let PirExpr::Var(name, _) = arg {
                    self.mark_if_global(name);
                }
            }
        }
        walk_expr(self, expr)
    }
}

fn collect_mutated_globals(module: &PirModule) -> BTreeSet<String> {
    let mut_fn_params: BTreeMap<&str, &[bool]> = module
        .functions
        .iter()
        .filter(|f| f.mut_params.iter().any(|&m| m))
        .map(|f| (f.name.as_str(), f.mut_params.as_slice()))
        .collect();
    let mut visitor = MutatedGlobals {
        mut_fn_params: &mut_fn_params,
        local: BTreeSet::new(),
        mutated: BTreeSet::new(),
    };
    // Walk top-level statements without shadowing so top-level assigns are recorded.
    for stmt in &module.main_stmts {
        let Ok(()) = visitor.stmt(stmt);
    }
    for f in &module.functions {
        visitor.local = f.params.iter().map(|(n, _)| n.clone()).collect();
        let Ok(()) = visitor.block(&f.body);
    }
    visitor.mutated
}

fn count_top_level_bindings(stmts: &[PirStmt]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for stmt in stmts {
        match stmt {
            PirStmt::Let { name, .. } | PirStmt::LoadCsv { var_name: name, .. } => {
                *counts.entry(name.clone()).or_insert(0) += 1;
            }
            PirStmt::LetPattern { names, .. } => {
                for name in names {
                    *counts.entry(name.clone()).or_insert(0) += 1;
                }
            }
            PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::If { .. }
            | PirStmt::ForRange { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
    }
    counts
}

fn eval_unary_const(op: UnaryOp, inner: ModuleConst) -> Option<ModuleConst> {
    match (op, inner) {
        (UnaryOp::Neg, ModuleConst::Int(n)) => n.checked_neg().map(ModuleConst::Int),
        (UnaryOp::Complement, ModuleConst::Int(n)) => Some(ModuleConst::Int(!n)),
        (UnaryOp::Neg, ModuleConst::Float(f)) if f.is_finite() => Some(ModuleConst::Float(-f)),
        (UnaryOp::Not, ModuleConst::Bool(b)) => Some(ModuleConst::Bool(!b)),
        _ => None,
    }
}

fn shift_amount(r: i64) -> Option<u32> {
    u32::try_from(r).ok().filter(|&s| s < 64)
}

fn eval_int_bit(op: BitOp, l: i64, r: i64) -> Option<i64> {
    match op {
        BitOp::And => Some(l & r),
        BitOp::Or => Some(l | r),
        BitOp::Xor => Some(l ^ r),
        BitOp::Shl => Some(
            l.cast_unsigned()
                .wrapping_shl(shift_amount(r)?)
                .cast_signed(),
        ),
        BitOp::Shr => Some(l >> shift_amount(r)?),
        BitOp::Ushr => Some(
            l.cast_unsigned()
                .wrapping_shr(shift_amount(r)?)
                .cast_signed(),
        ),
        _ => None,
    }
}

fn eval_int_cmp(op: BinOp, l: i64, r: i64) -> Option<bool> {
    match op {
        BinOp::Eq => Some(l == r),
        BinOp::Ne => Some(l != r),
        BinOp::Lt => Some(l < r),
        BinOp::Le => Some(l <= r),
        BinOp::Gt => Some(l > r),
        BinOp::Ge => Some(l >= r),
        _ => None,
    }
}

fn eval_int_arith(op: BinOp, l: i64, r: i64) -> Option<i64> {
    match op {
        BinOp::Add => l.checked_add(r),
        BinOp::Sub => l.checked_sub(r),
        BinOp::Mul => l.checked_mul(r),
        BinOp::Rem => l.checked_rem(r),
        BinOp::Pow => l.checked_pow(u32::try_from(r).ok()?),
        BinOp::Bit(bit) => eval_int_bit(bit, l, r),
        _ => None,
    }
}

fn eval_int_bin(op: BinOp, l: i64, r: i64) -> Option<ModuleConst> {
    eval_int_cmp(op, l, r)
        .map(ModuleConst::Bool)
        .or_else(|| eval_int_arith(op, l, r).map(ModuleConst::Int))
}

fn eval_float_bin(op: BinOp, l: f64, r: f64) -> Option<ModuleConst> {
    let val = match op {
        BinOp::Add => l + r,
        BinOp::Sub => l - r,
        BinOp::Mul => l * r,
        BinOp::Div => l / r,
        BinOp::Eq => {
            return Some(ModuleConst::Bool(
                l.partial_cmp(&r) == Some(std::cmp::Ordering::Equal),
            ));
        }
        BinOp::Ne => {
            return Some(ModuleConst::Bool(
                l.partial_cmp(&r) != Some(std::cmp::Ordering::Equal),
            ));
        }
        BinOp::Lt => return Some(ModuleConst::Bool(l < r)),
        BinOp::Le => return Some(ModuleConst::Bool(l <= r)),
        BinOp::Gt => return Some(ModuleConst::Bool(l > r)),
        BinOp::Ge => return Some(ModuleConst::Bool(l >= r)),
        _ => return None,
    };
    val.is_finite().then_some(ModuleConst::Float(val))
}

fn eval_binary_const(op: BinOp, left: ModuleConst, right: ModuleConst) -> Option<ModuleConst> {
    match (left, right) {
        (ModuleConst::Int(l), ModuleConst::Int(r)) => eval_int_bin(op, l, r),
        (ModuleConst::Float(l), ModuleConst::Float(r)) => eval_float_bin(op, l, r),
        (ModuleConst::Bool(l), ModuleConst::Bool(r)) => match op {
            BinOp::And => Some(ModuleConst::Bool(l && r)),
            BinOp::Or => Some(ModuleConst::Bool(l || r)),
            BinOp::Eq => Some(ModuleConst::Bool(l == r)),
            BinOp::Ne => Some(ModuleConst::Bool(l != r)),
            _ => None,
        },
        _ => None,
    }
}

fn eval_const_list(
    items: &[(bool, PirExpr)],
    consts: &BTreeMap<String, ModuleConst>,
) -> Option<ModuleConst> {
    if items.is_empty() || items.iter().any(|(spread, _)| *spread) {
        return None;
    }
    if let Some(ints) = items
        .iter()
        .map(|(_, e)| match eval_const_expr(e, consts)? {
            ModuleConst::Int(n) => Some(n),
            _ => None,
        })
        .collect::<Option<Vec<i64>>>()
    {
        if let Some(bytes) = ints
            .iter()
            .map(|&n| i8::try_from(n).ok())
            .collect::<Option<Vec<i8>>>()
        {
            return Some(ModuleConst::I8Table(bytes));
        }
        return Some(ModuleConst::I64Table(ints));
    }
    let floats = items
        .iter()
        .map(|(_, e)| match eval_const_expr(e, consts)? {
            ModuleConst::Float(f) => Some(f),
            _ => None,
        })
        .collect::<Option<Vec<f64>>>()?;
    Some(ModuleConst::F64Table(floats))
}

fn eval_const_expr(expr: &PirExpr, consts: &BTreeMap<String, ModuleConst>) -> Option<ModuleConst> {
    match expr {
        PirExpr::CheckContract {
            expr,
            fallible: false,
            ..
        } => eval_const_expr(expr, consts),
        PirExpr::Int(n) => Some(ModuleConst::Int(*n)),
        PirExpr::Float(f) if f.is_finite() => Some(ModuleConst::Float(*f)),
        PirExpr::Bool(b) => Some(ModuleConst::Bool(*b)),
        PirExpr::Text(s) => Some(ModuleConst::Text(s.clone())),
        PirExpr::Var(name, _) => consts.get(name).filter(|c| c.is_scalar()).cloned(),
        PirExpr::Unary { op, expr, .. } => eval_unary_const(*op, eval_const_expr(expr, consts)?),
        PirExpr::Binary {
            op, left, right, ..
        } => eval_binary_const(
            *op,
            eval_const_expr(left, consts)?,
            eval_const_expr(right, consts)?,
        ),
        PirExpr::List { items, .. } => eval_const_list(items, consts),
        _ => None,
    }
}

/// Extract all immutable compile-time module constants from `module.main_stmts`.
pub(in crate::emit_val) fn collect_module_consts(
    module: &PirModule,
) -> BTreeMap<String, ModuleConst> {
    let mutated = collect_mutated_globals(module);
    let counts = count_top_level_bindings(&module.main_stmts);
    let mut consts = BTreeMap::new();
    for stmt in &module.main_stmts {
        let PirStmt::Let {
            name, value, array, ..
        } = stmt
        else {
            continue;
        };
        if name == "_"
            || mutated.contains(name)
            || counts.get(name).copied().unwrap_or(0) != 1
            || array.as_ref().is_some_and(|a| a.mutable)
        {
            continue;
        }
        if let Some(mc) = eval_const_expr(value, &consts) {
            consts.insert(name.clone(), mc);
        }
    }
    consts
}

struct TableUses<'a> {
    consts: &'a BTreeMap<String, ModuleConst>,
    local: BTreeSet<String>,
    used: &'a mut BTreeSet<String>,
}

impl Visitor for TableUses<'_> {
    type Break = std::convert::Infallible;

    fn block(&mut self, stmts: &[PirStmt]) -> Result<(), Self::Break> {
        let saved = self.local.clone();
        for stmt in stmts {
            self.stmt(stmt)?;
            if let PirStmt::Let { name, .. } = stmt {
                self.local.insert(name.clone());
            }
        }
        self.local = saved;
        Ok(())
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
        match stmt {
            PirStmt::ForRange { var, .. } => {
                let saved = self.local.clone();
                self.local.insert(var.clone());
                walk_stmt(self, stmt)?;
                self.local = saved;
                Ok(())
            }
            PirStmt::ForEach { pat_names, .. } => {
                let saved = self.local.clone();
                self.local.extend(pat_names.iter().cloned());
                walk_stmt(self, stmt)?;
                self.local = saved;
                Ok(())
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        if let PirExpr::Var(name, _) = expr
            && !self.local.contains(name)
            && self
                .consts
                .get(name)
                .is_some_and(|c| c.table_len().is_some())
        {
            self.used.insert(name.clone());
        }
        walk_expr(self, expr)
    }
}

/// Collect module const tables referenced by a single function body.
pub(in crate::emit_val) fn used_tables_in_fn(
    f: &PirFn,
    consts: &BTreeMap<String, ModuleConst>,
    out: &mut BTreeSet<String>,
) {
    let mut visitor = TableUses {
        consts,
        local: f.params.iter().map(|(n, _)| n.clone()).collect(),
        used: out,
    };
    let Ok(()) = visitor.block(&f.body);
}

/// Collect module const tables referenced by any unboxed function in `module`.
pub(in crate::emit_val) fn used_const_tables(
    module: &PirModule,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    for f in &module.functions {
        if sigs.contains_key(&f.name) {
            used_tables_in_fn(f, consts, &mut used);
        }
    }
    used
}

fn write_chunked<T>(out: &mut String, items: &[T], mut fmt_item: impl FnMut(&mut String, &T)) {
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push_str(if idx % 16 == 0 { ",\n    " } else { ", " });
        }
        fmt_item(out, item);
    }
}

/// Emit `static const` (or external `const`) `.rodata` definitions for referenced const tables.
pub(in crate::emit_val) fn emit_rodata_decls(
    out: &mut String,
    consts: &BTreeMap<String, ModuleConst>,
    used: &BTreeSet<String>,
    external: bool,
) {
    let storage = if external { "" } else { "static " };
    for name in used {
        let Some(mc) = consts.get(name) else {
            continue;
        };
        match mc {
            ModuleConst::I8Table(vals) => {
                let _ = write!(
                    out,
                    "{storage}const int8_t _prpl_uc_i8_{name}[{}] = {{\n    ",
                    vals.len()
                );
                write_chunked(out, vals, |s, v| {
                    let _ = write!(s, "{v}");
                });
                out.push_str("\n};\n");
            }
            ModuleConst::I64Table(vals) => {
                let _ = write!(
                    out,
                    "{storage}const int64_t _prpl_uc_i64_{name}[{}] = {{\n    ",
                    vals.len()
                );
                write_chunked(out, vals, |s, &v| {
                    s.push_str(&crate::emit_val_ext::integer_literal(v));
                });
                out.push_str("\n};\n");
            }
            ModuleConst::F64Table(vals) => {
                let _ = write!(
                    out,
                    "{storage}const double _prpl_uc_f64_{name}[{}] = {{\n    ",
                    vals.len()
                );
                write_chunked(out, vals, |s, &v| {
                    let _ = write!(s, "{v:?}");
                });
                out.push_str("\n};\n");
            }
            _ => {}
        }
    }
}

/// Emit `extern const` declarations for referenced const tables in separate/sharded C units.
pub(in crate::emit_val) fn emit_extern_decls(
    out: &mut String,
    consts: &BTreeMap<String, ModuleConst>,
    used: &BTreeSet<String>,
) {
    for name in used {
        let Some(mc) = consts.get(name) else {
            continue;
        };
        match mc {
            ModuleConst::I8Table(vals) => {
                let _ = writeln!(
                    out,
                    "extern const int8_t _prpl_uc_i8_{name}[{}];",
                    vals.len()
                );
            }
            ModuleConst::I64Table(vals) => {
                let _ = writeln!(
                    out,
                    "extern const int64_t _prpl_uc_i64_{name}[{}];",
                    vals.len()
                );
            }
            ModuleConst::F64Table(vals) => {
                let _ = writeln!(
                    out,
                    "extern const double _prpl_uc_f64_{name}[{}];",
                    vals.len()
                );
            }
            _ => {}
        }
    }
}

fn collect_local_bindings(stmts: &[PirStmt], out: &mut BTreeSet<String>) {
    for stmt in stmts {
        match stmt {
            PirStmt::Let { name, .. } => {
                out.insert(name.clone());
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                collect_local_bindings(then_body, out);
                collect_local_bindings(else_body, out);
            }
            PirStmt::ForRange { var, body, .. } => {
                out.insert(var.clone());
                collect_local_bindings(body, out);
            }
            PirStmt::ForEach {
                pat_names, body, ..
            } => {
                out.extend(pat_names.iter().cloned());
                collect_local_bindings(body, out);
            }
            PirStmt::While { body, .. } | PirStmt::Forever { body } => {
                collect_local_bindings(body, out);
            }
            PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
    }
}

/// Seed static bounds and constant table lengths for unshadowed module constants.
pub(super) fn seed_const_facts(
    consts: &BTreeMap<String, ModuleConst>,
    params: &[(String, Ty)],
    body: &[PirStmt],
    const_lens: &mut BTreeMap<String, i64>,
    var_bounds: &mut BTreeMap<String, (i64, i64)>,
) {
    let mut locals: BTreeSet<String> = params.iter().map(|(n, _)| n.clone()).collect();
    collect_local_bindings(body, &mut locals);
    for (name, mc) in consts {
        if locals.contains(name) {
            continue;
        }
        match mc {
            ModuleConst::Int(n) => {
                var_bounds.insert(name.clone(), (*n, *n));
            }
            _ => {
                if let Some(len) = mc.table_len() {
                    const_lens.insert(name.clone(), len);
                }
            }
        }
    }
}

/// Resolve a constant integer expression (literal, unshadowed int constant, or const table length).
pub(super) fn const_int_expr(
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    consts: &BTreeMap<String, ModuleConst>,
) -> Option<i64> {
    match expr {
        PirExpr::Int(n) => Some(*n),
        PirExpr::Var(name, _) if !env.contains_key(name) => match consts.get(name)? {
            ModuleConst::Int(n) => Some(*n),
            _ => None,
        },
        PirExpr::ListLen(name) if !env.contains_key(name) => consts.get(name)?.table_len(),
        PirExpr::Field { base, field, .. } if field == "len" && !env.contains_key(base) => {
            consts.get(base)?.table_len()
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "consts_tests.rs"]
mod consts_tests;
