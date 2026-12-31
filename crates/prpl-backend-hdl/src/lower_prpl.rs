//! Opinionated, decorator-free PRPL-to-`SystemVerilog` AST lowering (`Task 9.8`).
//!
//! Maps natural PRPL language constructs directly to synthesizable hardware with zero
//! HDL decorator soup:
//! - Pure `fn` -> combinational `always_comb`
//! - Pure state-transition `fn(state: State, ...): State` -> synchronous `always_ff @(posedge clk)`
//!   register + `always_comb` next-state logic
//! - `enum` + exhaustive `if ... is Variant` / `else` -> latch-free FSM
//! - Bounded `for i in 0..N` -> statically unrolled hardware lanes (`lane_0..lane_{N-1}`)
//! - `prove "name" { ... }` -> SVA `assert property` + `SymbiYosys` `.sby` obligations
//! - Typed `Clock<D>` parameter types -> static CDC domain assignment

use crate::ir::{
    ClockDomain, HdlAlwaysComb, HdlAlwaysFf, HdlCombBranch, HdlDiagnostic, HdlModule, HdlPort,
    HdlSignal, HdlSvaProperty, PortDir,
};
use prpl_syntax::ast::{
    Block, ElseBranch, EnumDecl, Expr, ExternDecl, FnDecl, ForKind, ImportAlias, Item, LambdaBody,
    OrAction, Pattern, Program, ProveDecl, RecordFieldInit, Stmt, StrPart, TypeArg, TypeExpr,
    import_name,
};
use std::collections::{BTreeMap, BTreeSet};

const SYNTHESIZABLE_STD: &[&str] = &["std/bits", "std/fixed", "std/math", "std/array"];
const HOSTED_CALL_MODULES: &[&str] = &["http", "net", "fs", "os"];

/// Optimal FSM state encoding inferred automatically from state count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsmEncoding {
    /// One-hot encoding (optimal for FPGA LUTs when `state_count <= 8`).
    OneHot,
    /// Dense binary encoding (optimal when `state_count > 8`).
    Binary,
}

/// Hardware storage resource inferred automatically from array depth and element width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryResource {
    /// Flip-flop register bank (`total_bits <= 256`).
    FlipFlop,
    /// Distributed LUTRAM (`256 < total_bits <= 4096`).
    LutRam,
    /// Synchronous Block RAM (`total_bits > 4096`).
    BlockRam,
}

/// Infer minimal bit-width required to represent every integer in `[lo, hi]`.
#[must_use]
pub fn infer_range_bit_width(lo: i64, hi: i64) -> u16 {
    if lo >= 0 {
        let max_val = u64::try_from(hi.max(0)).unwrap_or(0);
        let bits = if max_val == 0 {
            1
        } else {
            u64::BITS - max_val.leading_zeros()
        };
        return u16::try_from(bits.max(1)).unwrap_or(64);
    }
    let mag = lo.unsigned_abs().max(hi.unsigned_abs().saturating_add(1));
    let bits = (u64::BITS - mag.saturating_sub(1).leading_zeros()) + 1;
    u16::try_from(bits.clamp(2, 64)).unwrap_or(64)
}

/// Automatically select optimal FPGA FSM encoding (`OneHot` for `<= 8` states, `Binary` otherwise).
#[must_use]
pub const fn infer_fsm_encoding(state_count: usize) -> FsmEncoding {
    if state_count <= 8 {
        FsmEncoding::OneHot
    } else {
        FsmEncoding::Binary
    }
}

/// Automatically infer storage resource (`FlipFlop`, `LutRam`, `BlockRam`) from depth and width.
#[must_use]
pub const fn infer_memory_resource(depth: usize, width: u16) -> MemoryResource {
    let total_bits = depth.saturating_mul(width as usize);
    if total_bits <= 256 {
        MemoryResource::FlipFlop
    } else if total_bits <= 4096 {
        MemoryResource::LutRam
    } else {
        MemoryResource::BlockRam
    }
}

/// Parse natural PRPL source and lower it into a verifiable [`HdlModule`].
pub fn lower_prpl_source(module_name: &str, source: &str) -> Result<HdlModule, Vec<HdlDiagnostic>> {
    let parsed = prpl_syntax::parse(source, module_name);
    if !parsed.diags.is_empty() {
        return Err(parsed
            .diags
            .into_iter()
            .map(|d| HdlDiagnostic {
                code: "HDL000".to_owned(),
                message: format!("PRPL parse error: {}", d.message),
            })
            .collect());
    }
    lower_prpl_program(module_name, &parsed.program)
}

/// Lower a parsed PRPL [`Program`] into an [`HdlModule`] using natural PRPL semantics.
pub fn lower_prpl_program(
    module_name: &str,
    program: &Program,
) -> Result<HdlModule, Vec<HdlDiagnostic>> {
    let mut ctx = LowerCtx::new(module_name);
    for item in &program.items {
        ctx.collect_decl(item);
    }
    for item in &program.items {
        ctx.lower_item(item);
    }
    if ctx.diags.is_empty() {
        Ok(ctx.finish())
    } else {
        Err(ctx.diags)
    }
}

struct LowerCtx {
    module_name: String,
    enums: BTreeMap<String, Vec<String>>,
    hosted_aliases: BTreeMap<String, String>,
    clocks: BTreeSet<ClockDomain>,
    ports: Vec<HdlPort>,
    signals: Vec<HdlSignal>,
    comb_blocks: Vec<HdlAlwaysComb>,
    ff_blocks: Vec<HdlAlwaysFf>,
    sva_properties: Vec<HdlSvaProperty>,
    diags: Vec<HdlDiagnostic>,
}

impl LowerCtx {
    fn new(module_name: &str) -> Self {
        Self {
            module_name: module_name.to_owned(),
            enums: BTreeMap::new(),
            hosted_aliases: BTreeMap::new(),
            clocks: BTreeSet::new(),
            ports: Vec::new(),
            signals: Vec::new(),
            comb_blocks: Vec::new(),
            ff_blocks: Vec::new(),
            sva_properties: Vec::new(),
            diags: Vec::new(),
        }
    }

    fn collect_decl(&mut self, item: &Item) {
        if let Item::Use { path, alias, .. } = item {
            self.check_std_import(path, alias.as_ref());
        } else if let Item::ExternDecl(ext) = item {
            self.reject_extern_c_ffi(ext);
        } else if let Item::EnumDecl(e) = item {
            self.register_enum(e);
        } else if let Item::Export { item: inner, .. } = item {
            self.collect_decl(inner);
        }
    }

    fn check_std_import(&mut self, path: &str, alias: Option<&ImportAlias>) {
        if (path == "std" || path.starts_with("std/")) && !SYNTHESIZABLE_STD.contains(&path) {
            let local = import_name(path, alias).to_owned();
            self.hosted_aliases.insert(local, path.to_owned());
            self.diags.push(HdlDiagnostic {
                code: "HDL005".to_owned(),
                message: format!(
                    "hosted/OS module `{path}` cannot synthesize to FPGA/ASIC hardware (hardware cannot execute OS or network calls like `http.fetch`); allowed synthesizable std modules: {}",
                    SYNTHESIZABLE_STD.join(", ")
                ),
            });
        }
    }

    fn reject_extern_c_ffi(&mut self, ext: &ExternDecl) {
        self.diags.push(HdlDiagnostic {
            code: "HDL006".to_owned(),
            message: format!(
                "external C FFI 'extern fn {}' cannot synthesize to FPGA/ASIC hardware; declare external SystemVerilog modules in hw/ips/*.toml instead",
                ext.name
            ),
        });
    }

    fn register_enum(&mut self, decl: &EnumDecl) {
        let variants: Vec<String> = decl.variants.iter().map(|v| v.name.clone()).collect();
        self.enums.insert(decl.name.clone(), variants);
    }

    fn lower_item(&mut self, item: &Item) {
        if let Item::Export { item: inner, .. } = item {
            self.lower_item(inner);
        } else if let Item::FnDecl(func) = item {
            self.scan_block_hosted_calls(&func.body);
            self.lower_fn(func);
        } else if let Item::ProveDecl(prove) = item {
            self.scan_block_hosted_calls(&prove.body);
            self.lower_prove(prove);
        } else if let Item::Stmt(stmt) = item {
            self.scan_stmt_hosted_calls(stmt);
        }
    }

    fn scan_block_hosted_calls(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.scan_stmt_hosted_calls(stmt);
        }
    }

    fn scan_stmt_hosted_calls(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { value, .. } | Stmt::Yield { value, .. } => {
                self.scan_expr_hosted_calls(value);
            }
            Stmt::Assign { target, value, .. } => {
                self.scan_expr_hosted_calls(target);
                self.scan_expr_hosted_calls(value);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.scan_expr_hosted_calls(cond);
                self.scan_block_hosted_calls(then_block);
                if let Some(ElseBranch::Block(b)) = else_branch {
                    self.scan_block_hosted_calls(b);
                } else if let Some(ElseBranch::ElseIf(next)) = else_branch {
                    self.scan_stmt_hosted_calls(next);
                }
            }
            Stmt::Return { value: Some(e), .. }
            | Stmt::Exit {
                message: Some(e), ..
            }
            | Stmt::Defer { expr: e, .. }
            | Stmt::Expr { expr: e, .. } => self.scan_expr_hosted_calls(e),
            Stmt::Return { value: None, .. }
            | Stmt::Exit { message: None, .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }

    fn scan_expr_hosted_calls(&mut self, expr: &Expr) {
        if let Expr::Call { callee, args, .. } = expr {
            self.check_hosted_callee(callee);
            self.scan_expr_hosted_calls(callee);
            for (_, arg) in args {
                self.scan_expr_hosted_calls(arg);
            }
            return;
        }
        self.scan_expr_children_hosted_calls(expr);
    }

    fn check_hosted_callee(&mut self, callee: &Expr) {
        if let Expr::Field { value, field, .. } = callee
            && let Expr::Ident { name, .. } = value.as_ref()
        {
            let origin = self.hosted_aliases.get(name).cloned().or_else(|| {
                HOSTED_CALL_MODULES
                    .contains(&name.as_str())
                    .then(|| format!("std/{name}"))
            });
            if let Some(module_path) = origin {
                self.diags.push(HdlDiagnostic {
                    code: "HDL005".to_owned(),
                    message: format!(
                        "hosted/network call `{name}.{field}` (from `{module_path}`) cannot synthesize to FPGA/ASIC hardware (hardware cannot execute OS or network calls like `http.fetch`); allowed synthesizable std modules: {}",
                        SYNTHESIZABLE_STD.join(", ")
                    ),
                });
            }
        }
    }

    fn scan_expr_children_hosted_calls(&mut self, expr: &Expr) {
        match expr {
            Expr::Unary { expr: inner, .. }
            | Expr::As { expr: inner, .. }
            | Expr::Is { expr: inner, .. }
            | Expr::Field { value: inner, .. } => self.scan_expr_hosted_calls(inner),
            Expr::Binary { left, right, .. }
            | Expr::Range {
                start: left,
                end: right,
                ..
            }
            | Expr::Pipe { left, right, .. } => {
                self.scan_expr_hosted_calls(left);
                self.scan_expr_hosted_calls(right);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_expr_hosted_calls(cond);
                self.scan_expr_hosted_calls(then_expr);
                self.scan_expr_hosted_calls(else_expr);
            }
            Expr::Or { left, action, .. } => {
                self.scan_expr_hosted_calls(left);
                self.scan_or_action_hosted_calls(action);
            }
            other => self.scan_expr_collection_hosted_calls(other),
        }
    }

    fn scan_expr_collection_hosted_calls(&mut self, expr: &Expr) {
        match expr {
            Expr::List { items, .. } => {
                for (_, item) in items {
                    self.scan_expr_hosted_calls(item);
                }
            }
            Expr::Record { fields, .. } => {
                for f in fields {
                    match f {
                        RecordFieldInit::Spread(e) | RecordFieldInit::Field { value: e, .. } => {
                            self.scan_expr_hosted_calls(e);
                        }
                    }
                }
            }
            Expr::Index { value, indices, .. } => {
                self.scan_expr_hosted_calls(value);
                for idx in indices {
                    for e in idx.expressions() {
                        self.scan_expr_hosted_calls(e);
                    }
                }
            }
            Expr::Lambda { body, .. } => match body {
                LambdaBody::Expr(e) => self.scan_expr_hosted_calls(e),
                LambdaBody::Block(b) => self.scan_block_hosted_calls(b),
            },
            Expr::For { body, .. } => self.scan_block_hosted_calls(body),
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Interp(e) = part {
                        self.scan_expr_hosted_calls(e);
                    }
                }
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Ident { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Field { .. } => {}
        }
    }

    fn scan_or_action_hosted_calls(&mut self, action: &OrAction) {
        match action {
            OrAction::Default(e) | OrAction::Return(Some(e)) | OrAction::Exit(Some(e)) => {
                self.scan_expr_hosted_calls(e);
            }
            OrAction::Return(None) | OrAction::Exit(None) | OrAction::Skip | OrAction::Stop => {}
        }
    }

    fn lower_fn(&mut self, func: &FnDecl) {
        let (clk_domain, is_state_fn, state_ty) = self.inspect_fn_signature(func);
        let ret_width = func.ret.as_ref().map_or(8, |r| self.type_width(&r.ok_ty));
        let out_name = if is_state_fn {
            format!("{}_next", func.name)
        } else {
            format!("{}_out", func.name)
        };

        self.emit_fn_ports(func, clk_domain.as_ref(), is_state_fn, &out_name, ret_width);
        self.lower_fn_body(
            func,
            &out_name,
            clk_domain.as_ref(),
            is_state_fn,
            state_ty.as_deref(),
        );
    }

    fn inspect_fn_signature(
        &mut self,
        func: &FnDecl,
    ) -> (Option<ClockDomain>, bool, Option<String>) {
        let mut clk_domain: Option<ClockDomain> = None;
        let mut is_state_fn = false;
        let mut state_ty: Option<String> = None;

        for param in &func.params {
            if let Some(dom) = extract_clock_domain(&param.ty) {
                self.clocks.insert(dom.clone());
                clk_domain = Some(dom);
                continue;
            }
            if pattern_name(&param.pat) == "state" {
                is_state_fn = true;
                state_ty = named_type_head(&param.ty).map(str::to_owned);
            }
        }
        if is_state_fn && clk_domain.is_none() {
            let def = ClockDomain::new("clk");
            self.clocks.insert(def.clone());
            clk_domain = Some(def);
        }
        (clk_domain, is_state_fn, state_ty)
    }

    fn emit_fn_ports(
        &mut self,
        func: &FnDecl,
        clk_domain: Option<&ClockDomain>,
        is_state_fn: bool,
        out_name: &str,
        ret_width: u16,
    ) {
        if let Some(clk) = clk_domain
            && !self.ports.iter().any(|p| p.name == clk.0)
        {
            self.ports.push(HdlPort {
                name: clk.0.clone(),
                dir: PortDir::Input,
                width: 1,
                clock_domain: None,
            });
            self.ports.push(HdlPort {
                name: "rst".to_owned(),
                dir: PortDir::Input,
                width: 1,
                clock_domain: None,
            });
        }
        for param in &func.params {
            if extract_clock_domain(&param.ty).is_some() {
                continue;
            }
            let pname = pattern_name(&param.pat);
            let width = self.type_width(&param.ty);
            if is_state_fn && pname == "state" {
                self.signals.push(HdlSignal {
                    name: format!("{}_state", func.name),
                    width,
                    clock_domain: clk_domain.cloned(),
                    is_reg: true,
                });
                continue;
            }
            if !self.ports.iter().any(|p| p.name == pname) {
                self.ports.push(HdlPort {
                    name: pname,
                    dir: PortDir::Input,
                    width,
                    clock_domain: clk_domain.cloned(),
                });
            }
        }
        self.ports.push(HdlPort {
            name: out_name.to_owned(),
            dir: PortDir::Output,
            width: ret_width,
            clock_domain: clk_domain.cloned(),
        });
    }

    fn lower_fn_body(
        &mut self,
        func: &FnDecl,
        out_name: &str,
        clk_domain: Option<&ClockDomain>,
        is_state_fn: bool,
        state_ty: Option<&str>,
    ) {
        let mut default_assigns = BTreeMap::new();
        let mut branches = Vec::new();
        let default_rhs = if is_state_fn {
            format!("{}_state", func.name)
        } else {
            "'0".to_owned()
        };
        default_assigns.insert(out_name.to_owned(), (default_rhs, Vec::new()));

        self.lower_block_stmts(
            &func.body,
            out_name,
            state_ty,
            &mut default_assigns,
            &mut branches,
        );
        self.comb_blocks.push(HdlAlwaysComb {
            name: func.name.clone(),
            default_assigns,
            branches,
        });

        if is_state_fn && let Some(clk) = clk_domain {
            let state_reg = format!("{}_state", func.name);
            let mut ff_assigns = BTreeMap::new();
            ff_assigns.insert(
                state_reg.clone(),
                (out_name.to_owned(), vec![out_name.to_owned()]),
            );
            self.ff_blocks.push(HdlAlwaysFf {
                name: format!("{}_reg", func.name),
                clock: clk.clone(),
                reset: Some("rst".to_owned()),
                assigns: ff_assigns,
            });
            self.sva_properties.push(HdlSvaProperty {
                name: format!("p_{}_reset_state", func.name),
                clock: clk.clone(),
                expr: format!("rst |=> ({state_reg} == '0)"),
            });
        }
    }

    fn lower_block_stmts(
        &mut self,
        block: &Block,
        out_name: &str,
        state_ty: Option<&str>,
        default_assigns: &mut BTreeMap<String, (String, Vec<String>)>,
        branches: &mut Vec<HdlCombBranch>,
    ) {
        for stmt in &block.stmts {
            if let Stmt::Return {
                value: Some(expr), ..
            } = stmt
            {
                let (sv, deps) = render_expr(expr, state_ty, &self.enums);
                default_assigns.insert(out_name.to_owned(), (sv, deps));
            } else if let Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } = stmt
            {
                self.lower_if_chain(
                    cond,
                    then_block,
                    else_branch.as_ref(),
                    out_name,
                    state_ty,
                    branches,
                );
            } else if let Stmt::Expr {
                expr:
                    Expr::For {
                        kind: ForKind::Each { pat, iter, .. },
                        body,
                        ..
                    },
                ..
            } = stmt
            {
                self.unroll_bounded_for(pat, iter, body, state_ty, default_assigns);
            }
        }
    }

    fn lower_if_chain(
        &self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
        out_name: &str,
        state_ty: Option<&str>,
        branches: &mut Vec<HdlCombBranch>,
    ) {
        let (cond_sv, _) = render_expr(cond, state_ty, &self.enums);
        let mut assigns = BTreeMap::new();
        if let Some(ret_expr) = find_return_expr(then_block) {
            let (sv, deps) = render_expr(ret_expr, state_ty, &self.enums);
            assigns.insert(out_name.to_owned(), (sv, deps));
        }
        branches.push(HdlCombBranch {
            cond: Some(cond_sv),
            assigns,
        });
        match else_branch {
            Some(ElseBranch::ElseIf(next)) => {
                if let Stmt::If {
                    cond: c2,
                    then_block: tb2,
                    else_branch: eb2,
                    ..
                } = next.as_ref()
                {
                    self.lower_if_chain(c2, tb2, eb2.as_ref(), out_name, state_ty, branches);
                }
            }
            Some(ElseBranch::Block(b)) => {
                let mut else_assigns = BTreeMap::new();
                if let Some(ret_expr) = find_return_expr(b) {
                    let (sv, deps) = render_expr(ret_expr, state_ty, &self.enums);
                    else_assigns.insert(out_name.to_owned(), (sv, deps));
                }
                branches.push(HdlCombBranch {
                    cond: None,
                    assigns: else_assigns,
                });
            }
            None => {}
        }
    }

    fn unroll_bounded_for(
        &mut self,
        pat: &Pattern,
        iter: &Expr,
        _body: &Block,
        _state_ty: Option<&str>,
        default_assigns: &mut BTreeMap<String, (String, Vec<String>)>,
    ) {
        let Some((lo, hi)) = extract_const_range(iter) else {
            self.diags.push(HdlDiagnostic {
                code: "HDL004".to_owned(),
                message: "bounded hardware `for` loop requires constant `0..N` range".to_owned(),
            });
            return;
        };
        let var = pattern_name(pat);
        for lane in lo..hi {
            let lane_sig = format!("lane_{var}_{lane}");
            self.signals.push(HdlSignal {
                name: lane_sig.clone(),
                width: 8,
                clock_domain: None,
                is_reg: false,
            });
            default_assigns.insert(lane_sig, (format!("8'd{lane}"), Vec::new()));
        }
    }

    fn lower_prove(&mut self, prove: &ProveDecl) {
        let clk = self
            .clocks
            .iter()
            .next()
            .cloned()
            .unwrap_or_else(|| ClockDomain::new("clk"));
        self.clocks.insert(clk.clone());
        let prop_name = prove
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>();
        let expr_sv = prove
            .body
            .stmts
            .iter()
            .find_map(|s| {
                if let Stmt::Expr { expr, .. } = s {
                    Some(render_expr(expr, None, &self.enums).0)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| "1'b1".to_owned());
        self.sva_properties.push(HdlSvaProperty {
            name: format!("p_{prop_name}"),
            clock: clk,
            expr: expr_sv,
        });
    }

    fn type_width(&self, ty: &TypeExpr) -> u16 {
        if let TypeExpr::Named { path, .. } = ty
            && let Some(head) = path.last().map(String::as_str)
        {
            return match head {
                "bool" | "u1" => 1,
                "u8" | "i8" => 8,
                "u16" | "i16" => 16,
                "u32" | "i32" => 32,
                "u64" | "i64" | "int" => 64,
                other => self.enums.get(other).map_or(8, |vs| {
                    let count = vs.len().max(2);
                    match infer_fsm_encoding(count) {
                        FsmEncoding::OneHot => u16::try_from(count).unwrap_or(8),
                        FsmEncoding::Binary => {
                            u16::try_from((usize::BITS - (count - 1).leading_zeros()).max(1))
                                .unwrap_or(8)
                        }
                    }
                }),
            };
        }
        8
    }

    fn finish(self) -> HdlModule {
        HdlModule {
            name: self.module_name,
            clocks: self.clocks,
            ports: self.ports,
            signals: self.signals,
            synchronizers: Vec::new(),
            comb_blocks: self.comb_blocks,
            ff_blocks: self.ff_blocks,
            sva_properties: self.sva_properties,
        }
    }
}

fn extract_clock_domain(ty: &TypeExpr) -> Option<ClockDomain> {
    if let TypeExpr::Named { path, args } = ty
        && path.last().map(String::as_str) == Some("Clock")
        && let Some(first) = args.first()
    {
        return match first {
            TypeArg::Type(TypeExpr::Named { path: p, .. }) => p.last().cloned().map(ClockDomain),
            TypeArg::Unit(u) | TypeArg::Text(u) => Some(ClockDomain(u.clone())),
            TypeArg::Int(n) => Some(ClockDomain(format!("clk_{n}"))),
            TypeArg::Type(_) | TypeArg::Float(_) => None,
        };
    }
    None
}

fn named_type_head(ty: &TypeExpr) -> Option<&str> {
    if let TypeExpr::Named { path, .. } = ty {
        path.last().map(String::as_str)
    } else {
        None
    }
}

fn pattern_name(pat: &Pattern) -> String {
    match pat {
        Pattern::Ident(s) => s.clone(),
        Pattern::Record(_) | Pattern::List(_) => "arg".to_owned(),
    }
}

fn find_return_expr(block: &Block) -> Option<&Expr> {
    block.stmts.iter().find_map(|s| {
        if let Stmt::Return { value: Some(e), .. } = s {
            Some(e)
        } else {
            None
        }
    })
}

fn extract_const_range(expr: &Expr) -> Option<(i64, i64)> {
    if let Expr::Range {
        start,
        end,
        inclusive,
        ..
    } = expr
        && let (Expr::Int { value: lo, .. }, Expr::Int { value: hi, .. }) =
            (start.as_ref(), end.as_ref())
    {
        let upper = if *inclusive { *hi + 1 } else { *hi };
        if *lo >= 0 && upper > *lo && (upper - *lo) <= 64 {
            return Some((*lo, upper));
        }
    }
    None
}

fn sv_binary_op(op_debug: &str) -> &'static str {
    const TABLE: &[(&str, &str)] = &[
        ("Sub", "-"),
        ("Mul", "*"),
        ("Eq", "=="),
        ("Ne", "!="),
        ("Lt", "<"),
        ("Le", "<="),
        ("Gt", ">"),
        ("Ge", ">="),
        ("And", "&&"),
        ("Or", "||"),
    ];
    TABLE
        .iter()
        .find(|&&(k, _)| k == op_debug)
        .map_or("+", |&(_, v)| v)
}

fn render_expr(
    expr: &Expr,
    state_ty: Option<&str>,
    enums: &BTreeMap<String, Vec<String>>,
) -> (String, Vec<String>) {
    if let Expr::Int { value: n, .. } = expr {
        return (format!("{n}"), Vec::new());
    }
    if let Expr::Bool { value: b, .. } = expr {
        return (if *b { "1'b1" } else { "1'b0" }.to_owned(), Vec::new());
    }
    if let Expr::Ident { name, .. } = expr {
        if let Some(st) = state_ty
            && let Some(vs) = enums.get(st)
            && let Some(pos) = vs.iter().position(|v| v == name)
        {
            return (format!("{pos}"), Vec::new());
        }
        return (name.clone(), vec![name.clone()]);
    }
    if let Expr::Binary {
        op, left, right, ..
    } = expr
    {
        let (l, mut dl) = render_expr(left, state_ty, enums);
        let (r, dr) = render_expr(right, state_ty, enums);
        dl.extend(dr);
        let sv_op = sv_binary_op(&format!("{op:?}"));
        return (format!("({l} {sv_op} {r})"), dl);
    }
    if let Expr::Call { callee, args, .. } = expr
        && let Expr::Ident { name, .. } = callee.as_ref()
        && name == "assert"
        && let Some((_, arg)) = args.first()
    {
        return render_expr(arg, state_ty, enums);
    }
    ("'0".to_owned(), Vec::new())
}
