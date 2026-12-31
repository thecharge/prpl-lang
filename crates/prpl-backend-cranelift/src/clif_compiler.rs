//! Real Cranelift (`cranelift-codegen` + `cranelift-frontend` + `cranelift-object`)
//! SSA IR lowering and native host machine-code compiler (`Task 11.4`, `R-BLD-7`).
//!
//! Zero `unsafe` code (`#![forbid(unsafe_code)]`): compiles verified PIR functions into
//! verified Cranelift CLIF IR and native x86-64/ARM64 ELF object files (`ObjectModule`).

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{AbiParam, InstBuilder, TrapCode, Value, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::verify_function;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt, pir_verify};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use std::collections::BTreeMap;

/// Artifact produced by compiling one or more PIR functions via Cranelift.
#[derive(Debug, Clone)]
pub struct CompiledCraneliftArtifact {
    /// Verified Cranelift CLIF IR text for every compiled function.
    pub clif_ir: String,
    /// Names of functions compiled to native machine code.
    pub compiled_functions: Vec<String>,
    /// Native ELF/Mach-O/COFF relocatable object bytes emitted by Cranelift.
    pub object_bytes: Vec<u8>,
}

/// Deterministic zero-PGO cluster ordering key for Cranelift codegen (`Task 6.7`):
/// hot functions grouped contiguously by `cluster_id`, then warm/neutral, then cold.
/// Uses stable sort so functions within the same tier/cluster preserve source order.
pub(crate) const fn cluster_layout_key(f: &PirFn) -> (u8, u32) {
    if let Some(cid) = f.markers.cluster_id
        && !f.markers.is_cold
    {
        (0, cid)
    } else if f.markers.is_hot || f.markers.inferred_hot {
        (0, u32::MAX)
    } else if f.markers.is_cold || f.markers.inferred_cold {
        (2, u32::MAX)
    } else {
        (1, u32::MAX)
    }
}

/// Compile the functions of an integer PIR module in `module` to real native host
/// machine code via Cranelift (`ObjectModule`), verifying every CLIF function.
pub fn compile_module_with_cranelift(
    module: &PirModule,
) -> Result<CompiledCraneliftArtifact, String> {
    pir_verify(module)?;
    for function in &module.functions {
        require_eligible(function)?;
    }
    compile_fns_with_cranelift(&module.functions)
}

fn compile_fns_with_cranelift(functions: &[PirFn]) -> Result<CompiledCraneliftArtifact, String> {
    let mut flag_builder = settings::builder();
    flag_builder
        .set("opt_level", "speed")
        .map_err(|e| format!(prpl_diag::error_text!(cranelift_flags), e))?;
    let isa_builder =
        cranelift_native::builder().map_err(|e| format!(prpl_diag::error_text!(host_isa), e))?;
    let isa = isa_builder
        .finish(settings::Flags::new(flag_builder))
        .map_err(|e| format!(prpl_diag::error_text!(finish_isa), e))?;

    let obj_builder = ObjectBuilder::new(
        isa,
        "prpl_cranelift_jit",
        cranelift_module::default_libcall_names(),
    )
    .map_err(|e| format!(prpl_diag::error_text!(object_builder), e))?;
    let mut obj_mod = ObjectModule::new(obj_builder);

    let mut func_ids: BTreeMap<String, FuncId> = BTreeMap::new();
    let mut eligible: Vec<&PirFn> = functions
        .iter()
        .filter(|f| is_cranelift_eligible(f))
        .collect();
    eligible.sort_by_key(|f| cluster_layout_key(f));

    for f in &eligible {
        let mut sig = obj_mod.make_signature();
        for _ in &f.params {
            sig.params.push(AbiParam::new(types::I64));
        }
        sig.returns.push(AbiParam::new(types::I64));
        let id = obj_mod
            .declare_function(&format!("prpl_jit_{}", f.name), Linkage::Export, &sig)
            .map_err(|e| format!(prpl_diag::error_text!(declare_function), f.name, e))?;
        func_ids.insert(f.name.clone(), id);
    }

    let mut clif_ir = String::new();
    let mut compiled_functions = Vec::new();
    let mut fb_ctx = FunctionBuilderContext::new();
    let mut ctx = obj_mod.make_context();

    for f in &eligible {
        let id = func_ids[&f.name];
        ctx.func.signature = obj_mod
            .declarations()
            .get_function_decl(id)
            .signature
            .clone();
        lower_fn_to_clif(&mut obj_mod, &mut ctx, &mut fb_ctx, f, &func_ids)?;
        verify_function(&ctx.func, obj_mod.isa())
            .map_err(|e| format!(prpl_diag::error_text!(verify_cranelift_function), f.name, e))?;
        clif_ir.push_str(&ctx.func.display().to_string());
        clif_ir.push('\n');
        obj_mod
            .define_function(id, &mut ctx)
            .map_err(|e| format!(prpl_diag::error_text!(define_function), f.name, e))?;
        obj_mod.clear_context(&mut ctx);
        compiled_functions.push(f.name.clone());
    }

    let product = obj_mod.finish();
    let object_bytes = product
        .emit()
        .map_err(|e| format!(prpl_diag::error_text!(emit_cranelift_object), e))?;
    Ok(CompiledCraneliftArtifact {
        clif_ir,
        compiled_functions,
        object_bytes,
    })
}

/// Compile a single hot PIR function to verified CLIF IR + native ELF object bytes.
pub fn compile_single_fn_with_cranelift(
    func: &PirFn,
    peers: &[PirFn],
) -> Result<CompiledCraneliftArtifact, String> {
    require_eligible(func)?;
    let mut batch = vec![func.clone()];
    for peer in peers {
        if peer.name != func.name && is_cranelift_eligible(peer) {
            batch.push(peer.clone());
        }
    }
    compile_fns_with_cranelift(&batch)
}

/// Returns whether a PIR function uses pure integer/control-flow forms lowerable to Cranelift SSA.
pub fn is_cranelift_eligible(f: &PirFn) -> bool {
    let types_ok = f
        .params
        .iter()
        .all(|(_, ty)| matches!(ty, prpl_check::Ty::Int | prpl_check::Ty::Bool))
        && matches!(
            f.ret,
            prpl_check::Ty::Int | prpl_check::Ty::Bool | prpl_check::Ty::Void
        );
    !f.is_generator
        && !f.has_rest_param
        && !f.mut_params.iter().any(|m| *m)
        && f.param_defaults.iter().all(Option::is_none)
        && types_ok
        && f.body.iter().all(stmt_eligible)
}

fn require_eligible(function: &PirFn) -> Result<(), String> {
    if is_cranelift_eligible(function) {
        Ok(())
    } else {
        Err(format!(
            prpl_diag::error_text!(unsupported_cranelift_function),
            function.name
        ))
    }
}

fn stmt_eligible(s: &PirStmt) -> bool {
    match s {
        PirStmt::Let { value, .. }
        | PirStmt::Assign { value, .. }
        | PirStmt::Expr(value)
        | PirStmt::Return(Some(value)) => expr_eligible(value),
        PirStmt::Return(None) => true,
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            expr_eligible(cond)
                && then_body.iter().all(stmt_eligible)
                && else_body.iter().all(stmt_eligible)
        }
        PirStmt::ForRange {
            start, end, body, ..
        } => expr_eligible(start) && expr_eligible(end) && body.iter().all(stmt_eligible),
        PirStmt::While { cond, body } => expr_eligible(cond) && body.iter().all(stmt_eligible),
        PirStmt::Forever { body } => body.iter().all(stmt_eligible),
        PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::ForRecordList { .. }
        | PirStmt::ForEach { .. }
        | PirStmt::CapFor { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer { .. }
        | PirStmt::Yield { .. }
        | PirStmt::MemLimit { .. }
        | PirStmt::Print { .. }
        | PirStmt::Assert { .. }
        | PirStmt::Exit { .. } => false,
    }
}

fn expr_eligible(e: &PirExpr) -> bool {
    match e {
        PirExpr::Int(_)
        | PirExpr::Bool(_)
        | PirExpr::Var(_, prpl_check::Ty::Int | prpl_check::Ty::Bool) => true,
        PirExpr::Unary { expr, .. } => expr_eligible(expr),
        PirExpr::Binary {
            op, left, right, ..
        } => !matches!(op, BinOp::Pow) && expr_eligible(left) && expr_eligible(right),
        PirExpr::Call { args, .. } => args.iter().all(expr_eligible),
        PirExpr::Word { .. }
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Format { .. }
        | PirExpr::Var(_, _)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen { .. }
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Index { .. }
        | PirExpr::Slice { .. }
        | PirExpr::As { .. }
        | PirExpr::Quantity { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Is { .. }
        | PirExpr::OrElse { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread { .. }
        | PirExpr::ForExpr { .. } => false,
    }
}

struct ClifLowerer<'a, 'b> {
    obj_mod: &'a mut ObjectModule,
    builder: FunctionBuilder<'b>,
    vars: BTreeMap<String, Variable>,
    func_ids: &'a BTreeMap<String, FuncId>,
    next_var: u32,
}

impl ClifLowerer<'_, '_> {
    fn var_for(&mut self, name: &str) -> Variable {
        if let Some(&v) = self.vars.get(name) {
            return v;
        }
        let v = Variable::from_u32(self.next_var);
        self.next_var += 1;
        self.builder.declare_var(v, types::I64);
        let zero = self.builder.ins().iconst(types::I64, 0);
        self.builder.def_var(v, zero);
        self.vars.insert(name.to_owned(), v);
        v
    }

    fn lower_stmts(&mut self, stmts: &[PirStmt]) -> Result<bool, String> {
        for s in stmts {
            if self.lower_stmt(s)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn lower_stmt(&mut self, s: &PirStmt) -> Result<bool, String> {
        match s {
            PirStmt::Let { name, value, .. } => {
                let v = self.lower_expr(value)?;
                let var = self.var_for(name);
                self.builder.def_var(var, v);
                Ok(false)
            }
            PirStmt::Assign {
                name, op, value, ..
            } => {
                self.lower_assignment(name, *op, value)?;
                Ok(false)
            }
            PirStmt::Return(opt) => {
                let v = match opt {
                    Some(e) => self.lower_expr(e)?,
                    None => self.builder.ins().iconst(types::I64, 0),
                };
                self.builder.ins().return_(&[v]);
                Ok(true)
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => self.lower_if(cond, then_body, else_body),
            PirStmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => self.lower_for_range(var, start, end, *inclusive, body),
            PirStmt::While { cond, body } => self.lower_while(cond, body),
            PirStmt::Forever { body } => self.lower_while(&PirExpr::Bool(true), body),
            PirStmt::Expr(e) => {
                let _ = self.lower_expr(e)?;
                Ok(false)
            }
            _ => Err(prpl_diag::error_text!(unsupported_cranelift_statement).to_owned()),
        }
    }

    fn lower_assignment(
        &mut self,
        name: &str,
        op: AssignOp,
        value: &PirExpr,
    ) -> Result<(), String> {
        let rhs = self.lower_expr(value)?;
        let var = self.var_for(name);
        let cur = self.builder.use_var(var);
        let next = match op {
            AssignOp::Set => rhs,
            AssignOp::Add => self.emit_checked_add(cur, rhs),
            AssignOp::Sub => self.emit_checked_sub(cur, rhs),
            AssignOp::Mul => self.emit_checked_mul(cur, rhs),
            AssignOp::Div => self.emit_checked_div(cur, rhs),
        };
        self.builder.def_var(var, next);
        Ok(())
    }

    fn lower_if(
        &mut self,
        cond: &PirExpr,
        then_body: &[PirStmt],
        else_body: &[PirStmt],
    ) -> Result<bool, String> {
        let cv = self.lower_expr(cond)?;
        let then_blk = self.builder.create_block();
        let else_blk = self.builder.create_block();
        let merge_blk = self.builder.create_block();
        self.builder.ins().brif(cv, then_blk, &[], else_blk, &[]);

        self.builder.switch_to_block(then_blk);
        self.builder.seal_block(then_blk);
        let then_ret = self.lower_stmts(then_body)?;
        if !then_ret {
            self.builder.ins().jump(merge_blk, &[]);
        }

        self.builder.switch_to_block(else_blk);
        self.builder.seal_block(else_blk);
        let else_ret = self.lower_stmts(else_body)?;
        if !else_ret {
            self.builder.ins().jump(merge_blk, &[]);
        }

        if then_ret && else_ret {
            self.builder.seal_block(merge_blk);
            return Ok(true);
        }
        self.builder.switch_to_block(merge_blk);
        self.builder.seal_block(merge_blk);
        Ok(false)
    }

    fn lower_for_range(
        &mut self,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        body: &[PirStmt],
    ) -> Result<bool, String> {
        let s_val = self.lower_expr(start)?;
        let e_val = self.lower_expr(end)?;
        let iv = self.var_for(var);
        self.builder.def_var(iv, s_val);

        let hdr = self.builder.create_block();
        let bblk = self.builder.create_block();
        let exit = self.builder.create_block();
        self.builder.ins().jump(hdr, &[]);

        self.builder.switch_to_block(hdr);
        let cur = self.builder.use_var(iv);
        let cmp = if inclusive {
            IntCC::SignedLessThanOrEqual
        } else {
            IntCC::SignedLessThan
        };
        let cond = self.builder.ins().icmp(cmp, cur, e_val);
        self.builder.ins().brif(cond, bblk, &[], exit, &[]);

        self.builder.switch_to_block(bblk);
        self.builder.seal_block(bblk);
        let body_ret = self.lower_stmts(body)?;
        if !body_ret {
            let cur2 = self.builder.use_var(iv);
            if inclusive {
                let advance = self.builder.create_block();
                let more = self.builder.ins().icmp(IntCC::SignedLessThan, cur2, e_val);
                self.builder.ins().brif(more, advance, &[], exit, &[]);
                self.builder.switch_to_block(advance);
                self.builder.seal_block(advance);
            }
            let one = self.builder.ins().iconst(types::I64, 1);
            let next = self.builder.ins().iadd(cur2, one);
            self.builder.def_var(iv, next);
            self.builder.ins().jump(hdr, &[]);
        }
        self.builder.seal_block(hdr);
        self.builder.switch_to_block(exit);
        self.builder.seal_block(exit);
        Ok(false)
    }

    fn lower_while(&mut self, cond: &PirExpr, body: &[PirStmt]) -> Result<bool, String> {
        let hdr = self.builder.create_block();
        let bblk = self.builder.create_block();
        let exit = self.builder.create_block();
        self.builder.ins().jump(hdr, &[]);

        self.builder.switch_to_block(hdr);
        let cv = self.lower_expr(cond)?;
        self.builder.ins().brif(cv, bblk, &[], exit, &[]);

        self.builder.switch_to_block(bblk);
        self.builder.seal_block(bblk);
        let body_ret = self.lower_stmts(body)?;
        if !body_ret {
            self.builder.ins().jump(hdr, &[]);
        }
        self.builder.seal_block(hdr);
        self.builder.switch_to_block(exit);
        self.builder.seal_block(exit);
        Ok(false)
    }

    fn lower_expr(&mut self, e: &PirExpr) -> Result<Value, String> {
        match e {
            PirExpr::Int(n) => Ok(self.builder.ins().iconst(types::I64, *n)),
            PirExpr::Bool(b) => Ok(self.builder.ins().iconst(types::I64, i64::from(*b))),
            PirExpr::Var(name, _) => {
                let v = self.var_for(name);
                Ok(self.builder.use_var(v))
            }
            PirExpr::Unary { op, expr, .. } => {
                let inner = self.lower_expr(expr)?;
                match op {
                    UnaryOp::Neg => {
                        let zero = self.builder.ins().iconst(types::I64, 0);
                        Ok(self.emit_checked_sub(zero, inner))
                    }
                    UnaryOp::Complement => Ok(self.builder.ins().bnot(inner)),
                    UnaryOp::Not => {
                        let zero = self.builder.ins().iconst(types::I64, 0);
                        let is_z = self.builder.ins().icmp(IntCC::Equal, inner, zero);
                        Ok(self.builder.ins().uextend(types::I64, is_z))
                    }
                }
            }
            PirExpr::Binary {
                op, left, right, ..
            } => {
                let l = self.lower_expr(left)?;
                let r = self.lower_expr(right)?;
                Ok(self.emit_binary(*op, l, r))
            }
            PirExpr::Call { callee, args, .. } => {
                let Some(&fid) = self.func_ids.get(callee) else {
                    return Err(format!(
                        prpl_diag::error_text!(undeclared_cranelift_callee),
                        callee
                    ));
                };
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.lower_expr(a)?);
                }
                let fref = self.obj_mod.declare_func_in_func(fid, self.builder.func);
                let call = self.builder.ins().call(fref, &vals);
                Ok(self.builder.inst_results(call)[0])
            }
            other => Err(format!(
                prpl_diag::error_text!(unsupported_cranelift_expr),
                other
            )),
        }
    }

    fn emit_bit(&mut self, bit: prpl_syntax::bitwise::BitOp, l: Value, r: Value) -> Value {
        use prpl_syntax::bitwise::BitOp;
        if bit.is_shift() {
            let bad = self
                .builder
                .ins()
                .icmp_imm(IntCC::UnsignedGreaterThan, r, bit.limit());
            self.builder.ins().trapnz(bad, TrapCode::INTEGER_OVERFLOW);
        }
        match bit {
            BitOp::And => self.builder.ins().band(l, r),
            BitOp::Or => self.builder.ins().bor(l, r),
            BitOp::Xor => self.builder.ins().bxor(l, r),
            BitOp::Shl | BitOp::LimitedLeft(_) => self.builder.ins().ishl(l, r),
            BitOp::Shr | BitOp::LimitedRight(_) => self.builder.ins().sshr(l, r),
            BitOp::Ushr | BitOp::LimitedLogical(_) => self.builder.ins().ushr(l, r),
        }
    }

    fn emit_binary(&mut self, op: BinOp, l: Value, r: Value) -> Value {
        match op {
            BinOp::Bit(bit) => self.emit_bit(bit, l, r),
            BinOp::Add => self.emit_checked_add(l, r),
            BinOp::Sub => self.emit_checked_sub(l, r),
            BinOp::Mul => self.emit_checked_mul(l, r),
            BinOp::Div => self.emit_checked_div(l, r),
            BinOp::Rem => self.emit_checked_rem(l, r),
            BinOp::Eq => self.emit_cmp(IntCC::Equal, l, r),
            BinOp::Ne => self.emit_cmp(IntCC::NotEqual, l, r),
            BinOp::Lt => self.emit_cmp(IntCC::SignedLessThan, l, r),
            BinOp::Le => self.emit_cmp(IntCC::SignedLessThanOrEqual, l, r),
            BinOp::Gt => self.emit_cmp(IntCC::SignedGreaterThan, l, r),
            BinOp::Ge => self.emit_cmp(IntCC::SignedGreaterThanOrEqual, l, r),
            BinOp::And => {
                let z = self.builder.ins().iconst(types::I64, 0);
                let lb = self.builder.ins().icmp(IntCC::NotEqual, l, z);
                let rb = self.builder.ins().icmp(IntCC::NotEqual, r, z);
                let both = self.builder.ins().band(lb, rb);
                self.builder.ins().uextend(types::I64, both)
            }
            BinOp::Or => {
                let z = self.builder.ins().iconst(types::I64, 0);
                let lb = self.builder.ins().icmp(IntCC::NotEqual, l, z);
                let rb = self.builder.ins().icmp(IntCC::NotEqual, r, z);
                let any = self.builder.ins().bor(lb, rb);
                self.builder.ins().uextend(types::I64, any)
            }
            BinOp::Pow => self.builder.ins().iconst(types::I64, 0),
        }
    }

    fn emit_cmp(&mut self, cc: IntCC, l: Value, r: Value) -> Value {
        let c = self.builder.ins().icmp(cc, l, r);
        self.builder.ins().uextend(types::I64, c)
    }

    fn emit_checked_add(&mut self, l: Value, r: Value) -> Value {
        let (sum, ov) = self.builder.ins().sadd_overflow(l, r);
        self.builder.ins().trapnz(ov, TrapCode::INTEGER_OVERFLOW);
        sum
    }

    fn emit_checked_sub(&mut self, l: Value, r: Value) -> Value {
        let (diff, ov) = self.builder.ins().ssub_overflow(l, r);
        self.builder.ins().trapnz(ov, TrapCode::INTEGER_OVERFLOW);
        diff
    }

    fn emit_checked_mul(&mut self, l: Value, r: Value) -> Value {
        let (prod, ov) = self.builder.ins().smul_overflow(l, r);
        self.builder.ins().trapnz(ov, TrapCode::INTEGER_OVERFLOW);
        prod
    }

    fn emit_div_guards(&mut self, l: Value, r: Value) {
        let z = self.builder.ins().iconst(types::I64, 0);
        let dz = self.builder.ins().icmp(IntCC::Equal, r, z);
        self.builder
            .ins()
            .trapnz(dz, TrapCode::INTEGER_DIVISION_BY_ZERO);
        let min_i = self.builder.ins().iconst(types::I64, i64::MIN);
        let neg1 = self.builder.ins().iconst(types::I64, -1);
        let is_min = self.builder.ins().icmp(IntCC::Equal, l, min_i);
        let is_neg1 = self.builder.ins().icmp(IntCC::Equal, r, neg1);
        let ov = self.builder.ins().band(is_min, is_neg1);
        self.builder.ins().trapnz(ov, TrapCode::INTEGER_OVERFLOW);
    }

    fn emit_checked_div(&mut self, l: Value, r: Value) -> Value {
        self.emit_div_guards(l, r);
        self.builder.ins().sdiv(l, r)
    }

    fn emit_checked_rem(&mut self, l: Value, r: Value) -> Value {
        let z = self.builder.ins().iconst(types::I64, 0);
        let dz = self.builder.ins().icmp(IntCC::Equal, r, z);
        self.builder
            .ins()
            .trapnz(dz, TrapCode::INTEGER_DIVISION_BY_ZERO);
        let min_i = self.builder.ins().iconst(types::I64, i64::MIN);
        let neg1 = self.builder.ins().iconst(types::I64, -1);
        let is_min = self.builder.ins().icmp(IntCC::Equal, l, min_i);
        let is_neg1 = self.builder.ins().icmp(IntCC::Equal, r, neg1);
        let is_min_neg1 = self.builder.ins().band(is_min, is_neg1);

        let zero_blk = self.builder.create_block();
        let rem_blk = self.builder.create_block();
        let merge_blk = self.builder.create_block();
        self.builder.append_block_param(merge_blk, types::I64);
        self.builder
            .ins()
            .brif(is_min_neg1, zero_blk, &[], rem_blk, &[]);

        self.builder.switch_to_block(zero_blk);
        self.builder.seal_block(zero_blk);
        let zero_res = self.builder.ins().iconst(types::I64, 0);
        self.builder.ins().jump(merge_blk, &[zero_res]);

        self.builder.switch_to_block(rem_blk);
        self.builder.seal_block(rem_blk);
        let rem_res = self.builder.ins().srem(l, r);
        self.builder.ins().jump(merge_blk, &[rem_res]);

        self.builder.switch_to_block(merge_blk);
        self.builder.seal_block(merge_blk);
        self.builder.block_params(merge_blk)[0]
    }
}

fn lower_fn_to_clif(
    obj_mod: &mut ObjectModule,
    ctx: &mut cranelift_codegen::Context,
    fb_ctx: &mut FunctionBuilderContext,
    f: &PirFn,
    func_ids: &BTreeMap<String, FuncId>,
) -> Result<(), String> {
    let mut builder = FunctionBuilder::new(&mut ctx.func, fb_ctx);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);

    let mut lowerer = ClifLowerer {
        obj_mod,
        builder,
        vars: BTreeMap::new(),
        func_ids,
        next_var: 0,
    };
    let entry_params: Vec<Value> = lowerer.builder.block_params(entry).to_vec();
    for ((pname, _), val) in f.params.iter().zip(entry_params) {
        let v = lowerer.var_for(pname);
        lowerer.builder.def_var(v, val);
    }
    let returned = lowerer.lower_stmts(&f.body)?;
    if !returned {
        let zero = lowerer.builder.ins().iconst(types::I64, 0);
        lowerer.builder.ins().return_(&[zero]);
    }
    lowerer.builder.finalize();
    Ok(())
}
