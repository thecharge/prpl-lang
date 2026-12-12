//! Pure-Rust PIR → WebAssembly binary (`wasm-lite`) backend (`Task 9.5`, `Task 15.4`).
//!
//! Compiles typed integer/control-flow PIR modules directly into valid WebAssembly 1.0 `.wasm`
//! binaries with checked `F002` overflow traps, short-circuiting `and`/`or`, scoped locals,
//! loop/call fuel metering (`F006`), deduplicated string pools, and single-pass WAT emission.

pub mod encoder;

use encoder::{FuncBody, ValType, push_name, push_section, push_sleb128_i64, push_uleb128};
use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt, pir_verify};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const IMP_PRINT_I64: u32 = 0;
const IMP_PRINT_STR: u32 = 1;
const IMP_PRINT_NL: u32 = 2;
const NUM_IMPORTS: u32 = 3;
const GLOBAL_FUEL: u32 = 0;
const DEFAULT_FUEL: i64 = 1_000_000;

/// Pure-Rust WebAssembly-Lite backend adapter (`Task 9.5`).
#[derive(Debug, Default, Clone, Copy)]
pub struct WasmLiteBackend;

impl BackendAdapter for WasmLiteBackend {
    fn name(&self) -> &'static str {
        "wasm-lite"
    }

    fn capabilities(&self) -> TargetCapabilities {
        TargetCapabilities::empty().with(TargetCap::Heap)
    }

    fn emit(&self, module: &PirModule) -> Result<String, String> {
        emit_wat(module)
    }
}

/// Emit both the `.wasm` binary and real synchronized WAT in a single compilation pass (`Task 15.4`).
pub fn emit_wasm_and_wat(module: &PirModule) -> Result<(Vec<u8>, String), String> {
    pir_verify(module)?;

    let mut fn_indices: BTreeMap<String, u32> = BTreeMap::new();
    for (idx, f) in module.functions.iter().enumerate() {
        let wasm_idx = NUM_IMPORTS + u32::try_from(idx).unwrap_or(0);
        fn_indices.insert(f.name.clone(), wasm_idx);
    }
    let main_fn_idx = NUM_IMPORTS + u32::try_from(module.functions.len()).unwrap_or(0);

    let mut data_pool = StringPool::default();
    let mut compiled_bodies = Vec::with_capacity(module.functions.len() + 1);
    let mut fn_wats: Vec<(String, Vec<String>)> = Vec::with_capacity(module.functions.len() + 1);

    for f in &module.functions {
        let (bytes, wat_lines) = compile_fn(f, &fn_indices, &mut data_pool)?;
        compiled_bodies.push(bytes);
        fn_wats.push((f.name.clone(), wat_lines));
    }
    let (main_bytes, main_wat) = compile_main(&module.main_stmts, &fn_indices, &mut data_pool)?;
    compiled_bodies.push(main_bytes);
    fn_wats.push(("main".to_owned(), main_wat));

    let pages = u32::try_from(data_pool.bytes.len().max(1).div_ceil(65_536)).unwrap_or(1);
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    encode_type_section(&mut wasm, &module.functions);
    encode_import_section(&mut wasm);
    encode_func_section(&mut wasm, module.functions.len());
    encode_memory_section(&mut wasm, pages);
    encode_global_section(&mut wasm);
    encode_export_section(&mut wasm, &module.functions, main_fn_idx);
    encode_code_section(&mut wasm, &compiled_bodies);
    encode_data_section(&mut wasm, &data_pool.bytes);

    let wat = render_wat(module, wasm.len(), pages, &fn_wats);
    Ok((wasm, wat))
}

/// Emit a deterministic human-readable WAT disassembly alongside binary validation.
pub fn emit_wat(module: &PirModule) -> Result<String, String> {
    emit_wasm_and_wat(module).map(|(_, wat)| wat)
}

/// Compile a verified [`PirModule`] directly into a valid WebAssembly 1.0 `.wasm` binary.
pub fn emit_wasm_bytes(module: &PirModule) -> Result<Vec<u8>, String> {
    emit_wasm_and_wat(module).map(|(wasm, _)| wasm)
}

fn render_wat(
    module: &PirModule,
    wasm_len: usize,
    pages: u32,
    fn_wats: &[(String, Vec<String>)],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "(module ;; prpl-backend-wasm-lite ({wasm_len} bytes)");
    out.push_str("  (import \"env\" \"print_i64\" (func $print_i64 (param i64)))\n");
    out.push_str("  (import \"env\" \"print_str\" (func $print_str (param i32 i32)))\n");
    out.push_str("  (import \"env\" \"print_nl\" (func $print_nl))\n");
    let _ = writeln!(out, "  (memory (export \"memory\") {pages})");
    let _ = writeln!(
        out,
        "  (global $fuel (export \"fuel\") (mut i64) (i64.const {DEFAULT_FUEL}))"
    );
    for (idx, f) in module.functions.iter().enumerate() {
        let params: Vec<String> = f
            .params
            .iter()
            .map(|(n, _)| format!("(param ${n} i64)"))
            .collect();
        let ret = if f.ret == Ty::Void {
            ""
        } else {
            " (result i64)"
        };
        let _ = writeln!(
            out,
            "  (func ${} (export \"{}\") {}{ret}",
            f.name,
            f.name,
            params.join(" ")
        );
        if let Some((_, lines)) = fn_wats.get(idx) {
            for line in lines {
                let _ = writeln!(out, "    {line}");
            }
        }
        out.push_str("  )\n");
    }
    out.push_str("  (func $main (export \"main\") (result i64)\n");
    if let Some((_, lines)) = fn_wats.last() {
        for line in lines {
            let _ = writeln!(out, "    {line}");
        }
    }
    out.push_str("  )\n)\n");
    out
}

#[derive(Default)]
struct StringPool {
    bytes: Vec<u8>,
    interned: BTreeMap<String, (i32, i32)>,
}

impl StringPool {
    fn intern(&mut self, s: &str) -> (i32, i32) {
        if let Some(&existing) = self.interned.get(s) {
            return existing;
        }
        let offset = i32::try_from(self.bytes.len()).unwrap_or(0);
        self.bytes.extend_from_slice(s.as_bytes());
        let len = i32::try_from(s.len()).unwrap_or(0);
        self.interned.insert(s.to_owned(), (offset, len));
        (offset, len)
    }
}

struct CompileCtx<'a> {
    fn_indices: &'a BTreeMap<String, u32>,
    pool: &'a mut StringPool,
    scopes: Vec<BTreeMap<String, u32>>,
    param_count: u32,
    next_local: u32,
    returns_i64: bool,
    loop_depths: Vec<u32>,
    block_depth: u32,
    body: FuncBody,
}

impl<'a> CompileCtx<'a> {
    fn new(
        params: &[(String, Ty)],
        returns_i64: bool,
        fn_indices: &'a BTreeMap<String, u32>,
        pool: &'a mut StringPool,
    ) -> Self {
        let mut root = BTreeMap::new();
        for (idx, (name, _)) in params.iter().enumerate() {
            root.insert(name.clone(), u32::try_from(idx).unwrap_or(0));
        }
        let param_count = u32::try_from(params.len()).unwrap_or(0);
        Self {
            fn_indices,
            pool,
            scopes: vec![root],
            param_count,
            next_local: param_count,
            returns_i64,
            loop_depths: Vec::new(),
            block_depth: 0,
            body: FuncBody::default(),
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            let _ = self.scopes.pop();
        }
    }

    fn declare_local(&mut self, name: &str) -> u32 {
        let idx = self.next_local;
        self.next_local += 1;
        if let Some(top) = self.scopes.last_mut() {
            top.insert(name.to_owned(), idx);
        }
        idx
    }

    fn resolve_local(&self, name: &str) -> Option<u32> {
        for scope in self.scopes.iter().rev() {
            if let Some(&idx) = scope.get(name) {
                return Some(idx);
            }
        }
        None
    }

    fn alloc_temp(&mut self) -> u32 {
        let idx = self.next_local;
        self.next_local += 1;
        idx
    }

    fn extra_locals(&self) -> u32 {
        self.next_local - self.param_count
    }
}

fn emit_consume_fuel(ctx: &mut CompileCtx<'_>) {
    ctx.body.global_get(GLOBAL_FUEL);
    ctx.body.i64_const(1);
    ctx.body.op(0x7D); // i64.sub
    ctx.body.global_set(GLOBAL_FUEL);
    ctx.body.global_get(GLOBAL_FUEL);
    ctx.body.i64_const(0);
    ctx.body.op(0x57); // i64.le_s
    ctx.body.if_void();
    ctx.body.unreachable();
    ctx.body.end();
}

fn compile_fn(
    f: &PirFn,
    fn_indices: &BTreeMap<String, u32>,
    pool: &mut StringPool,
) -> Result<(Vec<u8>, Vec<String>), String> {
    if f.is_generator || f.is_isolated || f.has_rest_param || f.mut_params.iter().any(|m| *m) {
        return Err(format!(
            "wasm-lite: function '{}' uses unsupported feature (generator/isolate/rest/mut)",
            f.name
        ));
    }
    let returns_i64 = f.ret != Ty::Void;
    let mut ctx = CompileCtx::new(&f.params, returns_i64, fn_indices, pool);
    emit_consume_fuel(&mut ctx);
    emit_stmts(&mut ctx, &f.body)?;
    if returns_i64 {
        ctx.body.i64_const(0);
    }
    let bytes = ctx.body.finish(ctx.extra_locals());
    Ok((bytes, ctx.body.wat))
}

fn compile_main(
    stmts: &[PirStmt],
    fn_indices: &BTreeMap<String, u32>,
    pool: &mut StringPool,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut ctx = CompileCtx::new(&[], true, fn_indices, pool);
    emit_consume_fuel(&mut ctx);
    emit_stmts(&mut ctx, stmts)?;
    ctx.body.i64_const(0);
    let bytes = ctx.body.finish(ctx.extra_locals());
    Ok((bytes, ctx.body.wat))
}

fn emit_stmts(ctx: &mut CompileCtx<'_>, stmts: &[PirStmt]) -> Result<(), String> {
    for stmt in stmts {
        emit_stmt(ctx, stmt)?;
    }
    Ok(())
}

fn emit_stmt(ctx: &mut CompileCtx<'_>, stmt: &PirStmt) -> Result<(), String> {
    match stmt {
        PirStmt::Let { name, value, .. } => {
            emit_expr_i64(ctx, value)?;
            let idx = ctx.declare_local(name);
            ctx.body.local_set(idx);
        }
        PirStmt::Assign { name, op, value } => emit_assign(ctx, name, *op, value)?,
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => emit_if(ctx, cond, then_body, else_body)?,
        PirStmt::ForRange {
            var,
            start,
            end,
            body,
        } => emit_for_range(ctx, var, start, end, body)?,
        PirStmt::While { cond, body } => emit_while(ctx, cond, body)?,
        PirStmt::Forever { body } => emit_forever(ctx, body)?,
        PirStmt::Skip => {
            let Some(&loop_blk) = ctx.loop_depths.last() else {
                return Err("wasm-lite: skip outside loop".to_owned());
            };
            ctx.body.br(ctx.block_depth - loop_blk);
        }
        PirStmt::Stop => {
            let Some(&loop_blk) = ctx.loop_depths.last() else {
                return Err("wasm-lite: stop outside loop".to_owned());
            };
            ctx.body.br(ctx.block_depth - loop_blk + 1);
        }
        PirStmt::Return(opt) => {
            if let Some(expr) = opt {
                emit_expr_i64(ctx, expr)?;
            } else if ctx.returns_i64 {
                ctx.body.i64_const(0);
            }
            ctx.body.ret();
        }
        PirStmt::Print(parts) => emit_print(ctx, parts)?,
        PirStmt::Assert { cond, .. } => {
            emit_expr_i32_bool(ctx, cond)?;
            ctx.body.op(0x45); // i32.eqz
            ctx.body.if_void();
            ctx.body.unreachable();
            ctx.body.end();
        }
        PirStmt::Expr(expr) => {
            emit_expr_i64(ctx, expr)?;
            ctx.body.drop_val();
        }
        PirStmt::MemLimit { body, .. } => {
            ctx.push_scope();
            emit_stmts(ctx, body)?;
            ctx.pop_scope();
        }
        PirStmt::Exit(_) => ctx.body.unreachable(),
        other => {
            return Err(format!(
                "wasm-lite: unsupported statement {:?}",
                std::mem::discriminant(other)
            ));
        }
    }
    Ok(())
}

fn emit_if(
    ctx: &mut CompileCtx<'_>,
    cond: &PirExpr,
    then_body: &[PirStmt],
    else_body: &[PirStmt],
) -> Result<(), String> {
    emit_expr_i32_bool(ctx, cond)?;
    ctx.body.if_void();
    ctx.block_depth += 1;
    ctx.push_scope();
    emit_stmts(ctx, then_body)?;
    ctx.pop_scope();
    if !else_body.is_empty() {
        ctx.body.else_op();
        ctx.push_scope();
        emit_stmts(ctx, else_body)?;
        ctx.pop_scope();
    }
    ctx.block_depth -= 1;
    ctx.body.end();
    Ok(())
}

fn emit_assign(
    ctx: &mut CompileCtx<'_>,
    name: &str,
    op: AssignOp,
    value: &PirExpr,
) -> Result<(), String> {
    let idx = ctx
        .resolve_local(name)
        .ok_or_else(|| format!("wasm-lite: undefined variable '{name}'"))?;
    match op {
        AssignOp::Set => emit_expr_i64(ctx, value)?,
        AssignOp::Add => emit_checked_binop(
            ctx,
            BinOp::Add,
            &PirExpr::Var(name.to_owned(), Ty::Int),
            value,
        )?,
        AssignOp::Sub => emit_checked_binop(
            ctx,
            BinOp::Sub,
            &PirExpr::Var(name.to_owned(), Ty::Int),
            value,
        )?,
        AssignOp::Mul => emit_checked_binop(
            ctx,
            BinOp::Mul,
            &PirExpr::Var(name.to_owned(), Ty::Int),
            value,
        )?,
        AssignOp::Div => {
            ctx.body.local_get(idx);
            emit_expr_i64(ctx, value)?;
            ctx.body.op(0x7F); // i64.div_s traps on /0 and INT64_MIN/-1
        }
    }
    ctx.body.local_set(idx);
    Ok(())
}

fn emit_for_range(
    ctx: &mut CompileCtx<'_>,
    var: &str,
    start: &PirExpr,
    end: &PirExpr,
    body: &[PirStmt],
) -> Result<(), String> {
    ctx.push_scope();
    let var_idx = ctx.declare_local(var);
    let end_idx = ctx.alloc_temp();
    emit_expr_i64(ctx, start)?;
    ctx.body.local_set(var_idx);
    emit_expr_i64(ctx, end)?;
    ctx.body.local_set(end_idx);

    ctx.body.block_void();
    ctx.body.loop_void();
    ctx.block_depth += 2;
    let loop_depth = ctx.block_depth;
    ctx.loop_depths.push(loop_depth);

    emit_consume_fuel(ctx);
    ctx.body.local_get(var_idx);
    ctx.body.local_get(end_idx);
    ctx.body.op(0x59); // i64.ge_s
    ctx.body.br_if(1);
    emit_stmts(ctx, body)?;
    ctx.body.local_get(var_idx);
    ctx.body.i64_const(1);
    ctx.body.op(0x7C); // i64.add
    ctx.body.local_set(var_idx);
    ctx.body.br(0);

    let _ = ctx.loop_depths.pop();
    ctx.block_depth -= 2;
    ctx.body.end();
    ctx.body.end();
    ctx.pop_scope();
    Ok(())
}

fn emit_while(ctx: &mut CompileCtx<'_>, cond: &PirExpr, body: &[PirStmt]) -> Result<(), String> {
    ctx.body.block_void();
    ctx.body.loop_void();
    ctx.block_depth += 2;
    ctx.loop_depths.push(ctx.block_depth);

    emit_consume_fuel(ctx);
    emit_expr_i32_bool(ctx, cond)?;
    ctx.body.op(0x45); // i32.eqz
    ctx.body.br_if(1);
    ctx.push_scope();
    emit_stmts(ctx, body)?;
    ctx.pop_scope();
    ctx.body.br(0);

    let _ = ctx.loop_depths.pop();
    ctx.block_depth -= 2;
    ctx.body.end();
    ctx.body.end();
    Ok(())
}

fn emit_forever(ctx: &mut CompileCtx<'_>, body: &[PirStmt]) -> Result<(), String> {
    ctx.body.block_void();
    ctx.body.loop_void();
    ctx.block_depth += 2;
    ctx.loop_depths.push(ctx.block_depth);

    emit_consume_fuel(ctx);
    ctx.push_scope();
    emit_stmts(ctx, body)?;
    ctx.pop_scope();
    ctx.body.br(0);

    let _ = ctx.loop_depths.pop();
    ctx.block_depth -= 2;
    ctx.body.end();
    ctx.body.end();
    Ok(())
}

fn emit_print(ctx: &mut CompileCtx<'_>, parts: &[PirPrintPart]) -> Result<(), String> {
    for part in parts {
        match part {
            PirPrintPart::Lit(s) => {
                let (off, len) = ctx.pool.intern(s);
                ctx.body.i32_const(off);
                ctx.body.i32_const(len);
                ctx.body.call(IMP_PRINT_STR);
            }
            PirPrintPart::Expr(expr, ty) => {
                if !matches!(ty, Ty::Int | Ty::Bool) {
                    return Err(format!("wasm-lite: cannot print non-integer type {ty:?}"));
                }
                emit_expr_i64(ctx, expr)?;
                ctx.body.call(IMP_PRINT_I64);
            }
        }
    }
    ctx.body.call(IMP_PRINT_NL);
    Ok(())
}

fn emit_expr_i32_bool(ctx: &mut CompileCtx<'_>, expr: &PirExpr) -> Result<(), String> {
    emit_expr_i64(ctx, expr)?;
    ctx.body.i64_const(0);
    ctx.body.op(0x52); // i64.ne -> i32
    Ok(())
}

fn emit_expr_i64(ctx: &mut CompileCtx<'_>, expr: &PirExpr) -> Result<(), String> {
    match expr {
        PirExpr::Int(n) => ctx.body.i64_const(*n),
        PirExpr::Bool(b) => ctx.body.i64_const(i64::from(*b)),
        PirExpr::Var(name, _) => {
            let idx = ctx
                .resolve_local(name)
                .ok_or_else(|| format!("wasm-lite: undefined variable '{name}'"))?;
            ctx.body.local_get(idx);
        }
        PirExpr::Unary { op, expr } => emit_unary(ctx, *op, expr)?,
        PirExpr::Binary {
            op, left, right, ..
        } => emit_binary(ctx, *op, left, right)?,
        PirExpr::Call {
            callee,
            args,
            ret_ty,
        } => emit_call(ctx, callee, args, ret_ty)?,
        PirExpr::OrElse {
            left,
            fallback,
            action: prpl_pir::PirOrAction::Default,
            ty: Ty::Bool,
        } => emit_binary(ctx, BinOp::Or, left, fallback)?,
        other => {
            return Err(format!("wasm-lite: unsupported expression {other:?}"));
        }
    }
    Ok(())
}

fn emit_unary(ctx: &mut CompileCtx<'_>, op: UnaryOp, expr: &PirExpr) -> Result<(), String> {
    match op {
        UnaryOp::Neg => {
            let tmp = ctx.alloc_temp();
            emit_expr_i64(ctx, expr)?;
            ctx.body.local_set(tmp);
            // Trap F002 on -INT64_MIN
            ctx.body.local_get(tmp);
            ctx.body.i64_const(i64::MIN);
            ctx.body.op(0x51); // i64.eq
            ctx.body.if_void();
            ctx.body.unreachable();
            ctx.body.end();
            ctx.body.i64_const(0);
            ctx.body.local_get(tmp);
            ctx.body.op(0x7D); // i64.sub
        }
        UnaryOp::Not => {
            emit_expr_i64(ctx, expr)?;
            ctx.body.op(0x50); // i64.eqz -> i32
            ctx.body.op(0xAC); // i64.extend_i32_s
        }
    }
    Ok(())
}

fn emit_checked_binop(
    ctx: &mut CompileCtx<'_>,
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
) -> Result<(), String> {
    let a = ctx.alloc_temp();
    let b = ctx.alloc_temp();
    let res = ctx.alloc_temp();
    emit_expr_i64(ctx, left)?;
    ctx.body.local_set(a);
    emit_expr_i64(ctx, right)?;
    ctx.body.local_set(b);

    match op {
        BinOp::Add => {
            ctx.body.local_get(a);
            ctx.body.local_get(b);
            ctx.body.op(0x7C); // i64.add
            ctx.body.local_set(res);
            // Overflow iff ((a ^ res) & (b ^ res)) < 0
            ctx.body.local_get(a);
            ctx.body.local_get(res);
            ctx.body.op(0x85); // i64.xor
            ctx.body.local_get(b);
            ctx.body.local_get(res);
            ctx.body.op(0x85); // i64.xor
            ctx.body.op(0x83); // i64.and
            ctx.body.i64_const(0);
            ctx.body.op(0x53); // i64.lt_s
            ctx.body.if_void();
            ctx.body.unreachable();
            ctx.body.end();
        }
        BinOp::Sub => {
            ctx.body.local_get(a);
            ctx.body.local_get(b);
            ctx.body.op(0x7D); // i64.sub
            ctx.body.local_set(res);
            // Overflow iff ((a ^ b) & (a ^ res)) < 0
            ctx.body.local_get(a);
            ctx.body.local_get(b);
            ctx.body.op(0x85); // i64.xor
            ctx.body.local_get(a);
            ctx.body.local_get(res);
            ctx.body.op(0x85); // i64.xor
            ctx.body.op(0x83); // i64.and
            ctx.body.i64_const(0);
            ctx.body.op(0x53); // i64.lt_s
            ctx.body.if_void();
            ctx.body.unreachable();
            ctx.body.end();
        }
        BinOp::Mul => {
            ctx.body.local_get(a);
            ctx.body.local_get(b);
            ctx.body.op(0x7E); // i64.mul
            ctx.body.local_set(res);
            // If b != 0: trap if (a == MIN && b == -1) or (res / b != a)
            ctx.body.local_get(b);
            ctx.body.i64_const(0);
            ctx.body.op(0x52); // i64.ne
            ctx.body.if_void();
            ctx.body.local_get(res);
            ctx.body.local_get(b);
            ctx.body.op(0x7F); // i64.div_s (also traps MIN/-1!)
            ctx.body.local_get(a);
            ctx.body.op(0x52); // i64.ne
            ctx.body.if_void();
            ctx.body.unreachable();
            ctx.body.end();
            ctx.body.end();
        }
        _ => unreachable!(),
    }
    ctx.body.local_get(res);
    Ok(())
}

fn emit_binary(
    ctx: &mut CompileCtx<'_>,
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
) -> Result<(), String> {
    if op == BinOp::And {
        emit_expr_i32_bool(ctx, left)?;
        ctx.body.if_i64();
        emit_expr_i32_bool(ctx, right)?;
        ctx.body.op(0xAC); // i64.extend_i32_s
        ctx.body.else_op();
        ctx.body.i64_const(0);
        ctx.body.end();
        return Ok(());
    }
    if op == BinOp::Or {
        emit_expr_i32_bool(ctx, left)?;
        ctx.body.if_i64();
        ctx.body.i64_const(1);
        ctx.body.else_op();
        emit_expr_i32_bool(ctx, right)?;
        ctx.body.op(0xAC);
        ctx.body.end();
        return Ok(());
    }
    if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
        return emit_checked_binop(ctx, op, left, right);
    }
    emit_expr_i64(ctx, left)?;
    emit_expr_i64(ctx, right)?;
    match op {
        BinOp::Div => ctx.body.op(0x7F),
        BinOp::Rem => ctx.body.op(0x81),
        BinOp::Eq => {
            ctx.body.op(0x51);
            ctx.body.op(0xAC);
        }
        BinOp::Ne => {
            ctx.body.op(0x52);
            ctx.body.op(0xAC);
        }
        BinOp::Lt => {
            ctx.body.op(0x53);
            ctx.body.op(0xAC);
        }
        BinOp::Gt => {
            ctx.body.op(0x55);
            ctx.body.op(0xAC);
        }
        BinOp::Le => {
            ctx.body.op(0x57);
            ctx.body.op(0xAC);
        }
        BinOp::Ge => {
            ctx.body.op(0x59);
            ctx.body.op(0xAC);
        }
        BinOp::Pow => return Err("pow not supported in wasm-lite integer mode".to_owned()),
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::And | BinOp::Or => unreachable!(),
    }
    Ok(())
}

fn emit_call(
    ctx: &mut CompileCtx<'_>,
    callee: &str,
    args: &[PirExpr],
    ret_ty: &Ty,
) -> Result<(), String> {
    if callee == "div" && args.len() == 2 {
        emit_expr_i64(ctx, &args[0])?;
        emit_expr_i64(ctx, &args[1])?;
        ctx.body.op(0x7F);
        return Ok(());
    }
    for arg in args {
        emit_expr_i64(ctx, arg)?;
    }
    let Some(&idx) = ctx.fn_indices.get(callee) else {
        return Err(format!("wasm-lite: unknown function '{callee}'"));
    };
    ctx.body.call(idx);
    if *ret_ty == Ty::Void {
        ctx.body.i64_const(0);
    }
    Ok(())
}

fn encode_type_section(wasm: &mut Vec<u8>, fns: &[PirFn]) {
    let mut payload = Vec::new();
    let count = NUM_IMPORTS + u32::try_from(fns.len()).unwrap_or(0) + 1;
    push_uleb128(&mut payload, count);
    payload.extend_from_slice(&[0x60, 0x01, ValType::I64 as u8, 0x00]);
    payload.extend_from_slice(&[0x60, 0x02, ValType::I32 as u8, ValType::I32 as u8, 0x00]);
    payload.extend_from_slice(&[0x60, 0x00, 0x00]);
    for f in fns {
        payload.push(0x60);
        push_uleb128(&mut payload, u32::try_from(f.params.len()).unwrap_or(0));
        for _ in &f.params {
            payload.push(ValType::I64 as u8);
        }
        if f.ret == Ty::Void {
            payload.push(0x00);
        } else {
            payload.extend_from_slice(&[0x01, ValType::I64 as u8]);
        }
    }
    payload.extend_from_slice(&[0x60, 0x00, 0x01, ValType::I64 as u8]);
    push_section(wasm, 1, &payload);
}

fn encode_import_section(wasm: &mut Vec<u8>) {
    let mut payload = Vec::new();
    push_uleb128(&mut payload, NUM_IMPORTS);
    for (name, ty_idx) in [("print_i64", 0u32), ("print_str", 1), ("print_nl", 2)] {
        push_name(&mut payload, "env");
        push_name(&mut payload, name);
        payload.push(0x00);
        push_uleb128(&mut payload, ty_idx);
    }
    push_section(wasm, 2, &payload);
}

fn encode_func_section(wasm: &mut Vec<u8>, user_fn_count: usize) {
    let mut payload = Vec::new();
    let total = u32::try_from(user_fn_count + 1).unwrap_or(1);
    push_uleb128(&mut payload, total);
    for i in 0..total {
        push_uleb128(&mut payload, NUM_IMPORTS + i);
    }
    push_section(wasm, 3, &payload);
}

fn encode_memory_section(wasm: &mut Vec<u8>, min_pages: u32) {
    let mut payload = vec![0x01, 0x00];
    push_uleb128(&mut payload, min_pages.max(1));
    push_section(wasm, 5, &payload);
}

fn encode_global_section(wasm: &mut Vec<u8>) {
    let mut payload = vec![0x01, ValType::I64 as u8, 0x01, 0x42];
    push_sleb128_i64(&mut payload, DEFAULT_FUEL);
    payload.push(0x0B);
    push_section(wasm, 6, &payload);
}

fn encode_export_section(wasm: &mut Vec<u8>, fns: &[PirFn], main_idx: u32) {
    let mut payload = Vec::new();
    let count = u32::try_from(fns.len() + 3).unwrap_or(3);
    push_uleb128(&mut payload, count);
    push_name(&mut payload, "memory");
    payload.extend_from_slice(&[0x02, 0x00]);
    push_name(&mut payload, "fuel");
    payload.extend_from_slice(&[0x03, 0x00]);
    for (i, f) in fns.iter().enumerate() {
        push_name(&mut payload, &f.name);
        payload.push(0x00);
        push_uleb128(&mut payload, NUM_IMPORTS + u32::try_from(i).unwrap_or(0));
    }
    push_name(&mut payload, "main");
    payload.push(0x00);
    push_uleb128(&mut payload, main_idx);
    push_section(wasm, 7, &payload);
}

fn encode_code_section(wasm: &mut Vec<u8>, bodies: &[Vec<u8>]) {
    let mut payload = Vec::new();
    push_uleb128(&mut payload, u32::try_from(bodies.len()).unwrap_or(0));
    for b in bodies {
        payload.extend_from_slice(b);
    }
    push_section(wasm, 10, &payload);
}

fn encode_data_section(wasm: &mut Vec<u8>, data: &[u8]) {
    if data.is_empty() {
        return;
    }
    let mut payload = Vec::new();
    push_uleb128(&mut payload, 1);
    payload.push(0x00);
    payload.extend_from_slice(&[0x41, 0x00, 0x0B]);
    push_uleb128(&mut payload, u32::try_from(data.len()).unwrap_or(0));
    payload.extend_from_slice(data);
    push_section(wasm, 11, &payload);
}
