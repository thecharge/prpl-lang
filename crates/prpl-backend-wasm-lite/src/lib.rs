//! Pure-Rust PIR → WebAssembly binary (`wasm-lite`) backend (`Task 9.5`).
//!
//! Compiles typed PIR modules directly into valid WebAssembly 1.0 `.wasm`
//! binaries runnable in browsers via `WebAssembly.compile` / `instantiate`
//! and in Node.js / Wasmtime.

pub mod encoder;

use encoder::{FuncBody, ValType, push_name, push_section, push_uleb128};
use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt, pir_verify};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Host import indices in emitted `wasm-lite` modules.
const IMP_PRINT_I64: u32 = 0;
const IMP_PRINT_STR: u32 = 1;
const IMP_PRINT_NL: u32 = 2;
const NUM_IMPORTS: u32 = 3;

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

/// Emit a deterministic human-readable WAT summary alongside binary validation.
pub fn emit_wat(module: &PirModule) -> Result<String, String> {
    let bytes = emit_wasm_bytes(module)?;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "(module ;; prpl-backend-wasm-lite ({} bytes)",
        bytes.len()
    );
    out.push_str("  (import \"env\" \"print_i64\" (func $print_i64 (param i64)))\n");
    out.push_str("  (import \"env\" \"print_str\" (func $print_str (param i32 i32)))\n");
    out.push_str("  (import \"env\" \"print_nl\" (func $print_nl))\n");
    out.push_str("  (memory (export \"memory\") 1)\n");
    for f in &module.functions {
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
            "  (func ${} (export \"{}\") {}{ret})",
            f.name,
            f.name,
            params.join(" ")
        );
    }
    out.push_str("  (func $main (export \"main\") (result i64))\n");
    out.push_str(")\n");
    Ok(out)
}

/// Compile a verified [`PirModule`] directly into a valid WebAssembly 1.0 `.wasm` binary.
pub fn emit_wasm_bytes(module: &PirModule) -> Result<Vec<u8>, String> {
    pir_verify(module)?;

    let mut fn_indices: BTreeMap<String, u32> = BTreeMap::new();
    for (idx, f) in module.functions.iter().enumerate() {
        let wasm_idx = NUM_IMPORTS + u32::try_from(idx).unwrap_or(0);
        fn_indices.insert(f.name.clone(), wasm_idx);
    }
    let main_fn_idx = NUM_IMPORTS + u32::try_from(module.functions.len()).unwrap_or(0);

    let mut data_pool = StringPool::default();
    let mut compiled_bodies = Vec::with_capacity(module.functions.len() + 1);
    for f in &module.functions {
        compiled_bodies.push(compile_fn(f, &fn_indices, &mut data_pool)?);
    }
    compiled_bodies.push(compile_main(
        &module.main_stmts,
        &fn_indices,
        &mut data_pool,
    )?);

    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    encode_type_section(&mut wasm, &module.functions);
    encode_import_section(&mut wasm);
    encode_func_section(&mut wasm, module.functions.len());
    encode_memory_section(&mut wasm);
    encode_export_section(&mut wasm, &module.functions, main_fn_idx);
    encode_code_section(&mut wasm, &compiled_bodies);
    encode_data_section(&mut wasm, &data_pool.bytes);
    Ok(wasm)
}

#[derive(Default)]
struct StringPool {
    bytes: Vec<u8>,
}

impl StringPool {
    fn intern(&mut self, s: &str) -> (i32, i32) {
        let offset = i32::try_from(self.bytes.len()).unwrap_or(0);
        self.bytes.extend_from_slice(s.as_bytes());
        let len = i32::try_from(s.len()).unwrap_or(0);
        (offset, len)
    }
}

struct CompileCtx<'a> {
    fn_indices: &'a BTreeMap<String, u32>,
    pool: &'a mut StringPool,
    locals: BTreeMap<String, u32>,
    param_count: u32,
    next_local: u32,
    returns_i64: bool,
    body: FuncBody,
}

impl<'a> CompileCtx<'a> {
    fn new(
        params: &[(String, Ty)],
        returns_i64: bool,
        fn_indices: &'a BTreeMap<String, u32>,
        pool: &'a mut StringPool,
    ) -> Self {
        let mut locals = BTreeMap::new();
        for (idx, (name, _)) in params.iter().enumerate() {
            locals.insert(name.clone(), u32::try_from(idx).unwrap_or(0));
        }
        let param_count = u32::try_from(params.len()).unwrap_or(0);
        Self {
            fn_indices,
            pool,
            locals,
            param_count,
            next_local: param_count,
            returns_i64,
            body: FuncBody::default(),
        }
    }

    fn alloc_local(&mut self, name: &str) -> u32 {
        if let Some(&idx) = self.locals.get(name) {
            return idx;
        }
        let idx = self.next_local;
        self.next_local += 1;
        self.locals.insert(name.to_owned(), idx);
        idx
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

fn compile_fn(
    f: &PirFn,
    fn_indices: &BTreeMap<String, u32>,
    pool: &mut StringPool,
) -> Result<Vec<u8>, String> {
    let returns_i64 = f.ret != Ty::Void;
    let mut ctx = CompileCtx::new(&f.params, returns_i64, fn_indices, pool);
    emit_stmts(&mut ctx, &f.body)?;
    if returns_i64 {
        ctx.body.i64_const(0);
    }
    Ok(ctx.body.finish(ctx.extra_locals()))
}

fn compile_main(
    stmts: &[PirStmt],
    fn_indices: &BTreeMap<String, u32>,
    pool: &mut StringPool,
) -> Result<Vec<u8>, String> {
    let mut ctx = CompileCtx::new(&[], true, fn_indices, pool);
    emit_stmts(&mut ctx, stmts)?;
    ctx.body.i64_const(0);
    Ok(ctx.body.finish(ctx.extra_locals()))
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
            let idx = ctx.alloc_local(name);
            ctx.body.local_set(idx);
        }
        PirStmt::Assign { name, op, value } => emit_assign(ctx, name, *op, value)?,
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            emit_expr_i32_bool(ctx, cond)?;
            ctx.body.if_void();
            emit_stmts(ctx, then_body)?;
            if !else_body.is_empty() {
                ctx.body.else_op();
                emit_stmts(ctx, else_body)?;
            }
            ctx.body.end();
        }
        PirStmt::ForRange {
            var,
            start,
            end,
            body,
        } => emit_for_range(ctx, var, start, end, body)?,
        PirStmt::While { cond, body } => emit_while(ctx, cond, body)?,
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
        PirStmt::MemLimit { body, .. } => emit_stmts(ctx, body)?,
        PirStmt::Exit(_) => ctx.body.unreachable(),
        _ => {}
    }
    Ok(())
}

fn emit_assign(
    ctx: &mut CompileCtx<'_>,
    name: &str,
    op: AssignOp,
    value: &PirExpr,
) -> Result<(), String> {
    let idx = ctx.alloc_local(name);
    match op {
        AssignOp::Set => emit_expr_i64(ctx, value)?,
        AssignOp::Add | AssignOp::Sub | AssignOp::Mul | AssignOp::Div => {
            ctx.body.local_get(idx);
            emit_expr_i64(ctx, value)?;
            let opcode = match op {
                AssignOp::Add => 0x7C, // i64.add
                AssignOp::Sub => 0x7D, // i64.sub
                AssignOp::Mul => 0x7E, // i64.mul
                AssignOp::Div => 0x7F, // i64.div_s
                AssignOp::Set => unreachable!(),
            };
            ctx.body.op(opcode);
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
    let var_idx = ctx.alloc_local(var);
    let end_idx = ctx.alloc_temp();
    emit_expr_i64(ctx, start)?;
    ctx.body.local_set(var_idx);
    emit_expr_i64(ctx, end)?;
    ctx.body.local_set(end_idx);

    ctx.body.block_void();
    ctx.body.loop_void();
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
    ctx.body.end();
    ctx.body.end();
    Ok(())
}

fn emit_while(ctx: &mut CompileCtx<'_>, cond: &PirExpr, body: &[PirStmt]) -> Result<(), String> {
    ctx.body.block_void();
    ctx.body.loop_void();
    emit_expr_i32_bool(ctx, cond)?;
    ctx.body.op(0x45); // i32.eqz
    ctx.body.br_if(1);
    emit_stmts(ctx, body)?;
    ctx.body.br(0);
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
            PirPrintPart::Expr(expr, _) => {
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
            let idx = ctx.alloc_local(name);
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
        _ => ctx.body.i64_const(0),
    }
    Ok(())
}

fn emit_unary(ctx: &mut CompileCtx<'_>, op: UnaryOp, expr: &PirExpr) -> Result<(), String> {
    match op {
        UnaryOp::Neg => {
            ctx.body.i64_const(0);
            emit_expr_i64(ctx, expr)?;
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

fn emit_binary(
    ctx: &mut CompileCtx<'_>,
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
) -> Result<(), String> {
    emit_expr_i64(ctx, left)?;
    emit_expr_i64(ctx, right)?;
    match op {
        BinOp::Add => ctx.body.op(0x7C),
        BinOp::Sub => ctx.body.op(0x7D),
        BinOp::Mul => ctx.body.op(0x7E),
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
        BinOp::And => ctx.body.op(0x83),
        BinOp::Or => ctx.body.op(0x84),
        BinOp::Pow => return Err("pow not supported in wasm-lite integer mode".to_owned()),
    }
    Ok(())
}

fn emit_call(
    ctx: &mut CompileCtx<'_>,
    callee: &str,
    args: &[PirExpr],
    ret_ty: &Ty,
) -> Result<(), String> {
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
    // 3 import types + user fns + main (() -> i64)
    let count = NUM_IMPORTS + u32::try_from(fns.len()).unwrap_or(0) + 1;
    push_uleb128(&mut payload, count);
    // type 0: (i64) -> ()
    payload.extend_from_slice(&[0x60, 0x01, ValType::I64 as u8, 0x00]);
    // type 1: (i32, i32) -> ()
    payload.extend_from_slice(&[0x60, 0x02, ValType::I32 as u8, ValType::I32 as u8, 0x00]);
    // type 2: () -> ()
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
    // main: () -> i64
    payload.extend_from_slice(&[0x60, 0x00, 0x01, ValType::I64 as u8]);
    push_section(wasm, 1, &payload);
}

fn encode_import_section(wasm: &mut Vec<u8>) {
    let mut payload = Vec::new();
    push_uleb128(&mut payload, NUM_IMPORTS);
    for (name, ty_idx) in [("print_i64", 0u32), ("print_str", 1), ("print_nl", 2)] {
        push_name(&mut payload, "env");
        push_name(&mut payload, name);
        payload.push(0x00); // func import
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

fn encode_memory_section(wasm: &mut Vec<u8>) {
    // 1 memory, min 1 page (64 KiB), no max
    push_section(wasm, 5, &[0x01, 0x00, 0x01]);
}

fn encode_export_section(wasm: &mut Vec<u8>, fns: &[PirFn], main_idx: u32) {
    let mut payload = Vec::new();
    let count = u32::try_from(fns.len() + 2).unwrap_or(2);
    push_uleb128(&mut payload, count);
    push_name(&mut payload, "memory");
    payload.extend_from_slice(&[0x02, 0x00]);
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
    push_uleb128(&mut payload, 1); // 1 active segment
    payload.push(0x00); // memory 0
    payload.extend_from_slice(&[0x41, 0x00, 0x0B]); // i32.const 0; end
    push_uleb128(&mut payload, u32::try_from(data.len()).unwrap_or(0));
    payload.extend_from_slice(data);
    push_section(wasm, 11, &payload);
}
