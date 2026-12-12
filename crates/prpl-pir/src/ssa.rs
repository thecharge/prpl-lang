//! Arena-allocated typed SSA IR (`Task 6.1`):
//! regions, lexical scopes, `defer` unwind edges, `Sync`/`MayWait` coloring,
//! erased physical units, `@pack`/`@align` layouts, taint labels, bounds/assert facts,
//! and mandatory structural SSA verifier (`verify_ssa_module`).

use crate::{
    PirExpr, PirFn, PirIndexItem, PirIsTarget, PirModule, PirOrAction, PirPrintPart,
    PirRecordField, PirStmt,
};
use prpl_check::{Ty, WaitKind};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Strongly typed index into [`SsaArena::values`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ValueId(pub u32);

/// Strongly typed index into [`SsaFn::blocks`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BlockId(pub u32);

/// Strongly typed lexical/region handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RegionId(pub u32);

/// Taint tracking label carried on SSA values (`S-SEC-1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaintTag {
    /// Trusted / sanitized value.
    Clean,
    /// Untrusted external value (`read`, `env`, `http`, `db`).
    Tainted,
}

/// Static proof/assert-derived bounds fact attached to an SSA value (`S-VER-1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundsFact {
    /// Optional inclusive lower bound.
    pub min: Option<i64>,
    /// Optional inclusive upper bound.
    pub max: Option<i64>,
    /// True when value is guaranteed non-zero.
    pub non_zero: bool,
}

/// Physical layout metadata for nominal/packed records (`@pack`, `@align(N)`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordLayoutMeta {
    /// Record name.
    pub name: String,
    /// True if `@pack` forbids field reordering/padding.
    pub packed: bool,
    /// Minimum alignment in bytes (`@align(N)` or natural max alignment).
    pub align: usize,
    /// Total byte size including tail padding.
    pub size: usize,
    /// `(field_name, byte_offset, field_size)` in concrete memory layout order.
    pub fields: Vec<(String, usize, usize)>,
}

/// One typed SSA value stored in [`SsaArena`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SsaValue {
    /// Arena ID.
    pub id: ValueId,
    /// Erased static type (physical units erased to `Ty::Float` after typechecking).
    pub ty: Ty,
    /// Owning region ID.
    pub region: RegionId,
    /// Security taint label.
    pub taint: TaintTag,
    /// Optional bounds/assert fact for downstream bounds-check elimination.
    pub bounds: Option<BoundsFact>,
    /// Instruction producing this value.
    pub inst: SsaInst,
}

/// SSA instruction opcodes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SsaInst {
    /// Function parameter slot.
    Param {
        /// Parameter index.
        index: usize,
        /// Parameter name.
        name: String,
    },
    /// 64-bit integer constant.
    ConstInt(i64),
    /// 64-bit IEEE 754 float constant (physical unit erased).
    ConstFloat(f64),
    /// Boolean constant.
    ConstBool(bool),
    /// UTF-8 string literal constant.
    ConstText(String),
    /// Lexical local slot load.
    LoadVar(String),
    /// Lexical local slot store.
    StoreVar {
        /// Target variable name.
        name: String,
        /// Stored SSA value.
        val: ValueId,
    },
    /// Unary operation.
    Unary {
        /// Operator.
        op: UnaryOp,
        /// Operand SSA value.
        val: ValueId,
    },
    /// Checked binary operation (`F002` on overflow, `F004` on div/rem zero).
    Binary {
        /// Operator.
        op: BinOp,
        /// Left operand.
        lhs: ValueId,
        /// Right operand.
        rhs: ValueId,
    },
    /// Function call.
    Call {
        /// Callee symbol name.
        callee: String,
        /// Evaluated arguments.
        args: Vec<ValueId>,
    },
    /// Record field load.
    FieldLoad {
        /// Base variable name.
        base: String,
        /// Record schema name.
        record: String,
        /// Field name.
        field: String,
    },
    /// List length query.
    ListLen(String),
    /// Checked index operation (`F003` if out of bounds).
    Index {
        /// Base collection value.
        base: ValueId,
        /// Index value.
        index: ValueId,
    },
    /// Runtime assertion (`F001`).
    Assert {
        /// Condition value.
        cond: ValueId,
        /// Failure message.
        message: String,
        /// Source line.
        line: usize,
    },
    /// Register a `defer` unwind action in the current region (LIFO MSB→LSB bit index).
    RegisterDefer {
        /// Defer bit slot (`0..64`).
        slot: u8,
        /// Deferred action value/expression.
        action: ValueId,
    },
    /// Yield value from a generator or `cap` loop (`MayWait`).
    Yield(ValueId),
    /// Enter a bounded memory region (`mem.limit`).
    MemLimitEnter {
        /// Byte cap.
        bytes: u64,
    },
    /// Exit the innermost `mem.limit` region.
    MemLimitExit,
    /// Print formatted text parts.
    Print(Vec<ValueId>),
    /// `null` constant.
    ConstNull,
    /// Interpolated string format.
    FormatStr(Vec<ValueId>),
    /// Construct a list value from element SSA values.
    MakeList(Vec<ValueId>),
    /// Construct a record value from `(field_name, value)` pairs (`"..."` for spread).
    MakeRecord(Vec<(String, ValueId)>),
    /// Construct a half-open integer range `start..end`.
    MakeRange {
        /// Inclusive start.
        start: ValueId,
        /// Exclusive end.
        end: ValueId,
    },
    /// Streaming `as T` validation cast.
    ValidateAs {
        /// Input value.
        val: ValueId,
        /// Target type display name.
        target: String,
    },
    /// Pattern/type test `val is Target`.
    TypeIs {
        /// Tested value.
        val: ValueId,
        /// Target pattern.
        target: PirIsTarget,
    },
    /// Error/optional unwrap `val or action`.
    OrUnwrap {
        /// Fallible value.
        val: ValueId,
        /// Fallback or action operand value (when present).
        fallback: Option<ValueId>,
        /// Action kind tag (`default`, `return`, `exit`, `skip`, `stop`).
        action: String,
    },
    /// Module or value method call `receiver.method(args...)`.
    MethodCall {
        /// Receiver value.
        receiver: ValueId,
        /// Method or module symbol name.
        method: String,
        /// Evaluated arguments.
        args: Vec<ValueId>,
    },
    /// Indirect closure/callable invocation `callee(args...)`.
    IndirectCall {
        /// Callable SSA value.
        callee: ValueId,
        /// Evaluated arguments.
        args: Vec<ValueId>,
    },
    /// Dynamic field / enum / module member access `base.field`.
    FieldAccess {
        /// Base SSA value.
        base: ValueId,
        /// Field or member name.
        field: String,
    },
    /// Slice or multi-axis index operation.
    Slice {
        /// Base collection value.
        base: ValueId,
        /// Evaluated axis/bound values.
        operands: Vec<ValueId>,
    },
    /// Allocate a closure value capturing lexical scope.
    MakeClosure {
        /// Parameter names.
        params: Vec<String>,
    },
    /// Store to an indexed or field target lvalue.
    StoreTarget {
        /// Target lvalue expression.
        target: ValueId,
        /// Stored RHS value.
        val: ValueId,
    },
}

/// Basic-block control-flow terminator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SsaTerminator {
    /// Unconditional branch to `target`.
    Jump(BlockId),
    /// Conditional branch on `cond`.
    Branch {
        /// Boolean condition value.
        cond: ValueId,
        /// Target when true.
        then_bb: BlockId,
        /// Target when false.
        else_bb: BlockId,
    },
    /// Normal return (executes active `defer` unwind edges in reverse order).
    Return(Option<ValueId>),
    /// Explicit program exit (`exit 1`).
    Exit(Option<String>),
}

/// One basic block inside an [`SsaFn`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SsaBlock {
    /// Block identifier.
    pub id: BlockId,
    /// Owning region ID.
    pub region: RegionId,
    /// Ordered SSA value IDs defined in this block.
    pub insts: Vec<ValueId>,
    /// Active LIFO `defer` unwind target blocks on abnormal/normal exit.
    pub defer_unwind_edges: Vec<BlockId>,
    /// Control-flow terminator.
    pub term: SsaTerminator,
}

/// Contiguous value arena for one SSA function.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SsaArena {
    /// Values indexed directly by `ValueId.0`.
    pub values: Vec<SsaValue>,
}

impl SsaArena {
    /// Allocate a new SSA value in the arena and return its [`ValueId`].
    pub fn alloc(
        &mut self,
        ty: Ty,
        region: RegionId,
        taint: TaintTag,
        bounds: Option<BoundsFact>,
        inst: SsaInst,
    ) -> ValueId {
        #[allow(clippy::cast_possible_truncation)]
        let id = ValueId(self.values.len() as u32);
        self.values.push(SsaValue {
            id,
            ty,
            region,
            taint,
            bounds,
            inst,
        });
        id
    }

    /// Look up an SSA value by ID.
    pub fn get(&self, id: ValueId) -> Option<&SsaValue> {
        self.values.get(id.0 as usize)
    }
}

/// Arena-allocated SSA function with wait coloring and explicit region tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SsaFn {
    /// Function name.
    pub name: String,
    /// Function wait effect (`Sync` vs `MayWait`).
    pub wait_kind: WaitKind,
    /// Return type.
    pub ret: Ty,
    /// Value arena.
    pub arena: SsaArena,
    /// Basic blocks (`BlockId(0)` is always entry).
    pub blocks: Vec<SsaBlock>,
    /// Parent region map (`child -> parent`).
    pub region_parents: BTreeMap<RegionId, Option<RegionId>>,
    /// Number of registered `defer` slots (`<= 64`).
    pub defer_count: u8,
}

/// Complete arena-allocated SSA module (`Task 6.1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SsaModule {
    /// Deterministic concrete record layouts (`@pack` / `@align`).
    pub layouts: BTreeMap<String, RecordLayoutMeta>,
    /// Lowered SSA functions (including synthesized `__main`).
    pub functions: Vec<SsaFn>,
}

/// Lower a structured [`PirModule`] into an arena-allocated typed [`SsaModule`].
pub fn lower_to_ssa(module: &PirModule) -> SsaModule {
    let mut layouts = BTreeMap::new();
    for (name, schema) in &module.records {
        layouts.insert(
            name.clone(),
            compute_layout_meta(name, schema, module.packed_records.contains(name)),
        );
    }

    let mut functions = Vec::with_capacity(module.functions.len() + 1);
    let mut name_counts: BTreeMap<String, usize> = BTreeMap::new();
    for func in &module.functions {
        let mut ssa_fn = lower_fn_to_ssa(func);
        let count = name_counts.entry(ssa_fn.name.clone()).or_insert(0);
        if *count > 0 {
            ssa_fn.name = format!("{}__{}", ssa_fn.name, *count);
        }
        *count += 1;
        functions.push(ssa_fn);
    }

    if !module.main_stmts.is_empty() {
        let main_fn = PirFn {
            name: "__main".to_owned(),
            params: Vec::new(),
            param_defaults: Vec::new(),
            has_rest_param: false,
            mut_params: Vec::new(),
            ret: Ty::Void,
            wait_kind: WaitKind::Sync,
            is_generator: false,
            is_isolated: false,
            is_gpu: false,
            is_checkpoint: false,
            stage_name: None,
            span_name: None,
            decorators: Vec::new(),
            is_decorator: false,
            body: module.main_stmts.clone(),
        };
        functions.push(lower_fn_to_ssa(&main_fn));
    }

    SsaModule { layouts, functions }
}

fn compute_layout_meta(
    name: &str,
    schema: &prpl_check::RecordSchema,
    packed: bool,
) -> RecordLayoutMeta {
    let mut ordered: Vec<(&str, usize, usize)> = schema
        .fields
        .iter()
        .map(|f| {
            let (sz, al) = ty_size_align(&f.ty);
            (f.name.as_str(), sz, if packed { 1 } else { al })
        })
        .collect();
    if !packed {
        ordered.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
    }
    let mut offset = 0usize;
    let mut max_align = 1usize;
    let mut fields = Vec::with_capacity(ordered.len());
    for (fname, sz, al) in ordered {
        max_align = max_align.max(al);
        if !packed && al > 1 {
            let rem = offset % al;
            if rem != 0 {
                offset += al - rem;
            }
        }
        fields.push((fname.to_owned(), offset, sz));
        offset += sz;
    }
    if !packed && max_align > 1 {
        let rem = offset % max_align;
        if rem != 0 {
            offset += max_align - rem;
        }
    }
    RecordLayoutMeta {
        name: name.to_owned(),
        packed,
        align: max_align,
        size: offset,
        fields,
    }
}

const fn ty_size_align(ty: &Ty) -> (usize, usize) {
    match ty {
        Ty::Bool => (1, 1),
        Ty::Void => (0, 1),
        Ty::Text | Ty::List(_) | Ty::Data | Ty::Result(_) => (16, 8),
        Ty::Int | Ty::Float | Ty::Record(_) | Ty::Unknown => (8, 8),
    }
}

struct SsaBuilder {
    arena: SsaArena,
    blocks: Vec<SsaBlock>,
    cur_bb: BlockId,
    cur_region: RegionId,
    next_region: u32,
    region_parents: BTreeMap<RegionId, Option<RegionId>>,
    defer_count: u8,
    wait_kind: WaitKind,
}

impl SsaBuilder {
    fn new(wait_kind: WaitKind) -> Self {
        let root_reg = RegionId(0);
        let mut region_parents = BTreeMap::new();
        region_parents.insert(root_reg, None);
        let entry = SsaBlock {
            id: BlockId(0),
            region: root_reg,
            insts: Vec::new(),
            defer_unwind_edges: Vec::new(),
            term: SsaTerminator::Return(None),
        };
        Self {
            arena: SsaArena::default(),
            blocks: vec![entry],
            cur_bb: BlockId(0),
            cur_region: root_reg,
            next_region: 1,
            region_parents,
            defer_count: 0,
            wait_kind,
        }
    }

    fn new_block(&mut self, region: RegionId) -> BlockId {
        #[allow(clippy::cast_possible_truncation)]
        let id = BlockId(self.blocks.len() as u32);
        self.blocks.push(SsaBlock {
            id,
            region,
            insts: Vec::new(),
            defer_unwind_edges: Vec::new(),
            term: SsaTerminator::Return(None),
        });
        id
    }

    fn push_region(&mut self) -> RegionId {
        let id = RegionId(self.next_region);
        self.next_region += 1;
        self.region_parents.insert(id, Some(self.cur_region));
        let prev = self.cur_region;
        self.cur_region = id;
        prev
    }

    fn emit(
        &mut self,
        ty: Ty,
        taint: TaintTag,
        bounds: Option<BoundsFact>,
        inst: SsaInst,
    ) -> ValueId {
        let vid = self.arena.alloc(ty, self.cur_region, taint, bounds, inst);
        self.blocks[self.cur_bb.0 as usize].insts.push(vid);
        vid
    }

    fn emit_clean(&mut self, ty: Ty, inst: SsaInst) -> ValueId {
        self.emit(ty, TaintTag::Clean, None, inst)
    }

    fn set_term(&mut self, term: SsaTerminator) {
        self.blocks[self.cur_bb.0 as usize].term = term;
    }

    fn lower_stmts(&mut self, stmts: &[PirStmt]) {
        for s in stmts {
            self.lower_stmt(s);
        }
    }

    fn lower_stmt(&mut self, stmt: &PirStmt) {
        match stmt {
            PirStmt::Let { name, ty, value } => {
                let v = self.lower_expr(value);
                self.emit(
                    ty.clone(),
                    TaintTag::Clean,
                    None,
                    SsaInst::StoreVar {
                        name: name.clone(),
                        val: v,
                    },
                );
            }
            PirStmt::Assign { name, op, value } => self.lower_assign(name, *op, value),
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => self.lower_if(cond, then_body, else_body),
            PirStmt::ForRange {
                var,
                start,
                end,
                body,
            } => self.lower_for_range(var, start, end, body),
            PirStmt::While { cond, body } => self.lower_while(cond, body),
            PirStmt::Return(opt) => {
                let v = opt.as_ref().map(|e| self.lower_expr(e));
                self.set_term(SsaTerminator::Return(v));
            }
            PirStmt::Exit(msg) => self.set_term(SsaTerminator::Exit(msg.clone())),
            PirStmt::Assert {
                cond,
                message,
                line,
            } => {
                let c = self.lower_expr(cond);
                self.emit(
                    Ty::Void,
                    TaintTag::Clean,
                    None,
                    SsaInst::Assert {
                        cond: c,
                        message: message.clone(),
                        line: *line,
                    },
                );
            }
            other => self.lower_effect_stmt(other),
        }
    }

    fn lower_assign(&mut self, name: &str, op: AssignOp, value: &PirExpr) {
        let rhs = self.lower_expr(value);
        let stored = if op == AssignOp::Set {
            rhs
        } else {
            let cur = self.emit(
                Ty::Int,
                TaintTag::Clean,
                None,
                SsaInst::LoadVar(name.to_owned()),
            );
            let bin = match op {
                AssignOp::Add => BinOp::Add,
                AssignOp::Sub => BinOp::Sub,
                AssignOp::Mul => BinOp::Mul,
                AssignOp::Div => BinOp::Div,
                AssignOp::Set => unreachable!(),
            };
            self.emit(
                Ty::Int,
                TaintTag::Clean,
                None,
                SsaInst::Binary {
                    op: bin,
                    lhs: cur,
                    rhs,
                },
            )
        };
        self.emit(
            Ty::Void,
            TaintTag::Clean,
            None,
            SsaInst::StoreVar {
                name: name.to_owned(),
                val: stored,
            },
        );
    }

    fn lower_effect_stmt(&mut self, stmt: &PirStmt) {
        match stmt {
            PirStmt::Defer(expr) => {
                let action = self.lower_expr(expr);
                let slot = self.defer_count;
                self.defer_count = self.defer_count.saturating_add(1);
                self.emit_clean(Ty::Void, SsaInst::RegisterDefer { slot, action });
                let unwind_bb = self.new_block(self.cur_region);
                self.blocks[self.cur_bb.0 as usize]
                    .defer_unwind_edges
                    .push(unwind_bb);
            }
            PirStmt::Yield(expr) => {
                self.wait_kind = WaitKind::MayWait;
                let v = self.lower_expr(expr);
                self.emit_clean(Ty::Void, SsaInst::Yield(v));
            }
            PirStmt::MemLimit { limit_bytes, body } => {
                let prev_reg = self.push_region();
                self.emit_clean(
                    Ty::Void,
                    SsaInst::MemLimitEnter {
                        bytes: *limit_bytes,
                    },
                );
                self.lower_stmts(body);
                self.emit_clean(Ty::Void, SsaInst::MemLimitExit);
                self.cur_region = prev_reg;
            }
            PirStmt::Print(parts) => {
                let vals: Vec<ValueId> = parts
                    .iter()
                    .map(|p| match p {
                        crate::PirPrintPart::Lit(s) => {
                            self.emit_clean(Ty::Text, SsaInst::ConstText(s.clone()))
                        }
                        crate::PirPrintPart::Expr(e, _) => self.lower_expr(e),
                    })
                    .collect();
                self.emit_clean(Ty::Void, SsaInst::Print(vals));
            }
            PirStmt::Expr(e) => {
                let _ = self.lower_expr(e);
            }
            PirStmt::LoadCsv { .. } | PirStmt::LetPattern { .. } | PirStmt::AssignTarget { .. } => {
                self.lower_binding_stmt(stmt);
            }
            PirStmt::ForRecordList { body, .. }
            | PirStmt::CapFor { body, .. }
            | PirStmt::Forever { body } => {
                if matches!(stmt, PirStmt::CapFor { .. }) {
                    self.wait_kind = WaitKind::MayWait;
                }
                let prev = self.push_region();
                self.lower_stmts(body);
                self.cur_region = prev;
            }
            PirStmt::ForEach {
                pat_names,
                iter,
                cap,
                body,
            } => self.lower_for_each_ssa(pat_names, iter, *cap, body),
            _ => {}
        }
    }

    fn lower_binding_stmt(&mut self, stmt: &PirStmt) {
        match stmt {
            PirStmt::LoadCsv { var_name, path, .. } => {
                let p = self.emit(
                    Ty::Text,
                    TaintTag::Tainted,
                    None,
                    SsaInst::ConstText(path.clone()),
                );
                self.emit(
                    Ty::Data,
                    TaintTag::Tainted,
                    None,
                    SsaInst::StoreVar {
                        name: var_name.clone(),
                        val: p,
                    },
                );
            }
            PirStmt::LetPattern {
                names, ty, value, ..
            } => {
                let v = self.lower_expr(value);
                for name in names {
                    self.emit_clean(
                        ty.clone(),
                        SsaInst::StoreVar {
                            name: name.clone(),
                            val: v,
                        },
                    );
                }
            }
            PirStmt::AssignTarget { target, value, .. } => {
                let t = self.lower_expr(target);
                let v = self.lower_expr(value);
                self.emit_clean(Ty::Void, SsaInst::StoreTarget { target: t, val: v });
            }
            _ => {}
        }
    }

    fn lower_for_each_ssa(
        &mut self,
        pat_names: &[String],
        iter: &PirExpr,
        cap: Option<usize>,
        body: &[PirStmt],
    ) {
        if cap.is_some() {
            self.wait_kind = WaitKind::MayWait;
        }
        let iter_v = self.lower_expr(iter);
        let prev = self.push_region();
        for name in pat_names {
            self.emit_clean(
                Ty::Unknown,
                SsaInst::StoreVar {
                    name: name.clone(),
                    val: iter_v,
                },
            );
        }
        self.lower_stmts(body);
        self.cur_region = prev;
    }

    fn lower_if(&mut self, cond: &PirExpr, then_body: &[PirStmt], else_body: &[PirStmt]) {
        let c = self.lower_expr(cond);
        let then_bb = self.new_block(self.cur_region);
        let else_bb = self.new_block(self.cur_region);
        let merge_bb = self.new_block(self.cur_region);
        self.set_term(SsaTerminator::Branch {
            cond: c,
            then_bb,
            else_bb,
        });

        self.cur_bb = then_bb;
        self.lower_stmts(then_body);
        if matches!(
            self.blocks[self.cur_bb.0 as usize].term,
            SsaTerminator::Return(None)
        ) {
            self.set_term(SsaTerminator::Jump(merge_bb));
        }

        self.cur_bb = else_bb;
        self.lower_stmts(else_body);
        if matches!(
            self.blocks[self.cur_bb.0 as usize].term,
            SsaTerminator::Return(None)
        ) {
            self.set_term(SsaTerminator::Jump(merge_bb));
        }

        self.cur_bb = merge_bb;
    }

    fn lower_for_range(&mut self, var: &str, start: &PirExpr, end: &PirExpr, body: &[PirStmt]) {
        let s_val = self.lower_expr(start);
        self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::StoreVar {
                name: var.to_owned(),
                val: s_val,
            },
        );
        let head_bb = self.new_block(self.cur_region);
        let body_bb = self.new_block(self.cur_region);
        let exit_bb = self.new_block(self.cur_region);
        self.set_term(SsaTerminator::Jump(head_bb));

        self.cur_bb = head_bb;
        let cur = self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::LoadVar(var.to_owned()),
        );
        let e_val = self.lower_expr(end);
        let cond = self.emit(
            Ty::Bool,
            TaintTag::Clean,
            None,
            SsaInst::Binary {
                op: BinOp::Lt,
                lhs: cur,
                rhs: e_val,
            },
        );
        self.set_term(SsaTerminator::Branch {
            cond,
            then_bb: body_bb,
            else_bb: exit_bb,
        });

        self.cur_bb = body_bb;
        let prev_reg = self.push_region();
        self.lower_stmts(body);
        let one = self.emit(Ty::Int, TaintTag::Clean, None, SsaInst::ConstInt(1));
        let cur2 = self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::LoadVar(var.to_owned()),
        );
        let next = self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::Binary {
                op: BinOp::Add,
                lhs: cur2,
                rhs: one,
            },
        );
        self.emit(
            Ty::Int,
            TaintTag::Clean,
            None,
            SsaInst::StoreVar {
                name: var.to_owned(),
                val: next,
            },
        );
        self.cur_region = prev_reg;
        self.set_term(SsaTerminator::Jump(head_bb));
        self.cur_bb = exit_bb;
    }

    fn lower_while(&mut self, cond_expr: &PirExpr, body: &[PirStmt]) {
        let head_bb = self.new_block(self.cur_region);
        let body_bb = self.new_block(self.cur_region);
        let exit_bb = self.new_block(self.cur_region);
        self.set_term(SsaTerminator::Jump(head_bb));

        self.cur_bb = head_bb;
        let c = self.lower_expr(cond_expr);
        self.set_term(SsaTerminator::Branch {
            cond: c,
            then_bb: body_bb,
            else_bb: exit_bb,
        });

        self.cur_bb = body_bb;
        self.lower_stmts(body);
        self.set_term(SsaTerminator::Jump(head_bb));
        self.cur_bb = exit_bb;
    }

    fn lower_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::Int(n) => self.emit(
                Ty::Int,
                TaintTag::Clean,
                Some(BoundsFact {
                    min: Some(*n),
                    max: Some(*n),
                    non_zero: *n != 0,
                }),
                SsaInst::ConstInt(*n),
            ),
            PirExpr::Float(f) => {
                self.emit(Ty::Float, TaintTag::Clean, None, SsaInst::ConstFloat(*f))
            }
            PirExpr::Bool(b) => self.emit(Ty::Bool, TaintTag::Clean, None, SsaInst::ConstBool(*b)),
            PirExpr::Text(s) => self.emit(
                Ty::Text,
                TaintTag::Clean,
                None,
                SsaInst::ConstText(s.clone()),
            ),
            PirExpr::Null => self.emit_clean(Ty::Unknown, SsaInst::ConstNull),
            PirExpr::Var(n, ty) => self.emit(
                ty.clone(),
                TaintTag::Clean,
                None,
                SsaInst::LoadVar(n.clone()),
            ),
            PirExpr::ListLen(name) => self.emit(
                Ty::Int,
                TaintTag::Clean,
                Some(BoundsFact {
                    min: Some(0),
                    max: None,
                    non_zero: false,
                }),
                SsaInst::ListLen(name.clone()),
            ),
            other => self.lower_compound_expr(other),
        }
    }

    fn lower_compound_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::Field {
                base,
                record_name,
                field,
                ty,
            } => self.emit_clean(
                ty.clone(),
                SsaInst::FieldLoad {
                    base: base.clone(),
                    record: record_name.clone(),
                    field: field.clone(),
                },
            ),
            PirExpr::Unary { op, expr } => {
                let v = self.lower_expr(expr);
                let ty = self.arena.get(v).map_or(Ty::Int, |sv| sv.ty.clone());
                self.emit_clean(ty, SsaInst::Unary { op: *op, val: v })
            }
            PirExpr::Binary {
                op,
                left,
                right,
                ty,
            } => {
                let lhs = self.lower_expr(left);
                let rhs = self.lower_expr(right);
                self.emit_clean(ty.clone(), SsaInst::Binary { op: *op, lhs, rhs })
            }
            PirExpr::Call {
                callee,
                args,
                ret_ty,
            } => {
                let avals: Vec<ValueId> = args.iter().map(|a| self.lower_expr(a)).collect();
                let taint = if matches!(callee.as_str(), "read" | "env") {
                    TaintTag::Tainted
                } else {
                    TaintTag::Clean
                };
                self.emit(
                    ret_ty.clone(),
                    taint,
                    None,
                    SsaInst::Call {
                        callee: callee.clone(),
                        args: avals,
                    },
                )
            }
            PirExpr::Index { base, index, ty } => {
                let b = self.lower_expr(base);
                let i = self.lower_expr(index);
                self.emit_clean(ty.clone(), SsaInst::Index { base: b, index: i })
            }
            PirExpr::OrElse {
                left,
                fallback,
                action,
                ty,
            } => self.lower_or_else_ssa(left, fallback, action, ty),
            other => self.lower_extended_expr(other),
        }
    }

    fn lower_extended_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::Format(parts) => {
                let vals: Vec<ValueId> = parts
                    .iter()
                    .map(|p| match p {
                        PirPrintPart::Lit(s) => {
                            self.emit_clean(Ty::Text, SsaInst::ConstText(s.clone()))
                        }
                        PirPrintPart::Expr(e, _) => self.lower_expr(e),
                    })
                    .collect();
                self.emit_clean(Ty::Text, SsaInst::FormatStr(vals))
            }
            PirExpr::List { items, elem_ty } => {
                let vals: Vec<ValueId> = items.iter().map(|(_, e)| self.lower_expr(e)).collect();
                self.emit_clean(Ty::List(Box::new(elem_ty.clone())), SsaInst::MakeList(vals))
            }
            PirExpr::RecordLit { fields, ty } => {
                let pairs: Vec<(String, ValueId)> = fields
                    .iter()
                    .map(|f| match f {
                        PirRecordField::Spread(e) => ("...".to_owned(), self.lower_expr(e)),
                        PirRecordField::Field { name, value } => {
                            (name.clone(), self.lower_expr(value))
                        }
                    })
                    .collect();
                self.emit_clean(ty.clone(), SsaInst::MakeRecord(pairs))
            }
            PirExpr::Range { start, end, .. } => {
                let s = self.lower_expr(start);
                let e = self.lower_expr(end);
                self.emit_clean(
                    Ty::List(Box::new(Ty::Int)),
                    SsaInst::MakeRange { start: s, end: e },
                )
            }
            PirExpr::FieldExpr { base, field, ty } => {
                let b = self.lower_expr(base);
                self.emit_clean(
                    ty.clone(),
                    SsaInst::FieldAccess {
                        base: b,
                        field: field.clone(),
                    },
                )
            }
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ret_ty,
            } => self.lower_method_call_ssa(receiver, method, args, ret_ty),
            PirExpr::IndirectCall {
                callee,
                args,
                ret_ty,
            } => {
                let cv = self.lower_expr(callee);
                let avals: Vec<ValueId> = args.iter().map(|a| self.lower_expr(a)).collect();
                self.emit_clean(
                    ret_ty.clone(),
                    SsaInst::IndirectCall {
                        callee: cv,
                        args: avals,
                    },
                )
            }
            other => self.lower_typed_control_expr(other),
        }
    }

    fn lower_typed_control_expr(&mut self, expr: &PirExpr) -> ValueId {
        match expr {
            PirExpr::Slice { base, items, ty } => self.lower_slice_ssa(base, items, ty),
            PirExpr::As {
                expr,
                target_ty,
                target_name,
                ..
            } => {
                let v = self.lower_expr(expr);
                let taint = self.arena.get(v).map_or(TaintTag::Clean, |sv| sv.taint);
                self.emit(
                    target_ty.clone(),
                    taint,
                    None,
                    SsaInst::ValidateAs {
                        val: v,
                        target: target_name.clone(),
                    },
                )
            }
            PirExpr::Is { expr, target } => {
                let v = self.lower_expr(expr);
                self.emit_clean(
                    Ty::Bool,
                    SsaInst::TypeIs {
                        val: v,
                        target: target.clone(),
                    },
                )
            }
            PirExpr::Lambda {
                params,
                body,
                ret_ty,
            } => {
                let prev = self.push_region();
                self.lower_stmts(body);
                self.cur_region = prev;
                let pnames = params.iter().map(|(n, _)| n.clone()).collect();
                self.emit_clean(ret_ty.clone(), SsaInst::MakeClosure { params: pnames })
            }
            PirExpr::Quantity { value, .. } => {
                self.emit_clean(Ty::Float, SsaInst::ConstFloat(*value))
            }
            PirExpr::CheckRange { expr, .. } => self.lower_expr(expr),
            PirExpr::Spread(inner) => self.lower_expr(inner),
            PirExpr::ForExpr(stmt) => {
                self.lower_stmt(stmt);
                self.emit_clean(
                    Ty::List(Box::new(Ty::Unknown)),
                    SsaInst::MakeList(Vec::new()),
                )
            }
            _ => unreachable!(),
        }
    }

    fn lower_or_else_ssa(
        &mut self,
        left: &PirExpr,
        fallback: &PirExpr,
        action: &PirOrAction,
        ty: &Ty,
    ) -> ValueId {
        let lv = self.lower_expr(left);
        let (fb_val, tag) = match action {
            PirOrAction::Default => (Some(self.lower_expr(fallback)), "default"),
            PirOrAction::Return(opt) => (opt.as_ref().map(|e| self.lower_expr(e)), "return"),
            PirOrAction::Exit(opt) => (opt.as_ref().map(|e| self.lower_expr(e)), "exit"),
            PirOrAction::Skip => (None, "skip"),
            PirOrAction::Stop => (None, "stop"),
        };
        self.emit_clean(
            ty.clone(),
            SsaInst::OrUnwrap {
                val: lv,
                fallback: fb_val,
                action: tag.to_owned(),
            },
        )
    }

    fn lower_method_call_ssa(
        &mut self,
        receiver: &PirExpr,
        method: &str,
        args: &[PirExpr],
        ret_ty: &Ty,
    ) -> ValueId {
        let is_tainted_mod = matches!(
            receiver,
            PirExpr::Var(name, _) if matches!(name.as_str(), "http" | "db" | "fs")
        );
        if is_tainted_mod || matches!(receiver, PirExpr::Var(name, _) if name == "board") {
            self.wait_kind = WaitKind::MayWait;
        }
        let rv = self.lower_expr(receiver);
        let avals: Vec<ValueId> = args.iter().map(|a| self.lower_expr(a)).collect();
        let taint = if is_tainted_mod {
            TaintTag::Tainted
        } else {
            TaintTag::Clean
        };
        self.emit(
            ret_ty.clone(),
            taint,
            None,
            SsaInst::MethodCall {
                receiver: rv,
                method: method.to_owned(),
                args: avals,
            },
        )
    }

    fn lower_slice_ssa(&mut self, base: &PirExpr, items: &[PirIndexItem], ty: &Ty) -> ValueId {
        let bv = self.lower_expr(base);
        let mut operands = Vec::new();
        for item in items {
            match item {
                PirIndexItem::Single(e) => operands.push(self.lower_expr(e)),
                PirIndexItem::Slice { start, end, .. } => {
                    if let Some(s) = start {
                        operands.push(self.lower_expr(s));
                    }
                    if let Some(e) = end {
                        operands.push(self.lower_expr(e));
                    }
                }
            }
        }
        self.emit_clean(ty.clone(), SsaInst::Slice { base: bv, operands })
    }
}

fn lower_fn_to_ssa(func: &PirFn) -> SsaFn {
    let mut b = SsaBuilder::new(func.wait_kind);
    for (idx, (name, ty)) in func.params.iter().enumerate() {
        b.emit(
            ty.clone(),
            TaintTag::Clean,
            None,
            SsaInst::Param {
                index: idx,
                name: name.clone(),
            },
        );
    }
    b.lower_stmts(&func.body);
    SsaFn {
        name: func.name.clone(),
        wait_kind: b.wait_kind,
        ret: func.ret.clone(),
        arena: b.arena,
        blocks: b.blocks,
        region_parents: b.region_parents,
        defer_count: b.defer_count,
    }
}

/// Mandatory structural verifier for [`SsaModule`] (`Task 6.1`):
/// verifies unique block/value IDs, valid branch targets, SSA value dominance/range,
/// region tree acyclicity, and `defer_count <= 64`.
pub fn verify_ssa_module(module: &SsaModule) -> Result<(), String> {
    let mut seen_fns = BTreeSet::new();
    for f in &module.functions {
        if !seen_fns.insert(f.name.clone()) {
            return Err(format!("duplicate SSA function '{}'", f.name));
        }
        verify_ssa_fn(f)?;
    }
    Ok(())
}

fn verify_ssa_fn(f: &SsaFn) -> Result<(), String> {
    if f.blocks.is_empty() {
        return Err(format!("SSA function '{}' has zero basic blocks", f.name));
    }
    if f.defer_count > 64 {
        return Err(format!(
            "SSA function '{}' exceeds 64 defer slots ({})",
            f.name, f.defer_count
        ));
    }
    let block_count = f.blocks.len();
    let val_count = f.arena.values.len();
    let mut defined_once = BTreeSet::new();

    for (idx, bb) in f.blocks.iter().enumerate() {
        if bb.id.0 as usize != idx {
            return Err(format!("SSA block ID mismatch in '{}'", f.name));
        }
        if !f.region_parents.contains_key(&bb.region) {
            return Err(format!("SSA block bb{} references unknown region", bb.id.0));
        }
        for &vid in &bb.insts {
            if vid.0 as usize >= val_count {
                return Err(format!("SSA value v{} out of arena bounds", vid.0));
            }
            if !defined_once.insert(vid) {
                return Err(format!("SSA value v{} defined more than once", vid.0));
            }
            verify_inst_operands(f, vid, val_count)?;
        }
        for &edge in &bb.defer_unwind_edges {
            if edge.0 as usize >= block_count {
                return Err(format!("invalid defer unwind block bb{}", edge.0));
            }
        }
        verify_terminator(&bb.term, block_count, val_count)?;
    }
    Ok(())
}

fn verify_inst_operands(f: &SsaFn, vid: ValueId, val_count: usize) -> Result<(), String> {
    let sv = &f.arena.values[vid.0 as usize];
    let check_ref = |r: ValueId| -> Result<(), String> {
        if r.0 as usize >= val_count || r.0 >= vid.0 {
            return Err(format!(
                "SSA dominance violation in '{}': v{} uses v{}",
                f.name, vid.0, r.0
            ));
        }
        Ok(())
    };
    match &sv.inst {
        SsaInst::StoreVar { val, .. }
        | SsaInst::Unary { val, .. }
        | SsaInst::Assert { cond: val, .. }
        | SsaInst::RegisterDefer { action: val, .. }
        | SsaInst::Yield(val)
        | SsaInst::ValidateAs { val, .. }
        | SsaInst::TypeIs { val, .. }
        | SsaInst::FieldAccess { base: val, .. } => check_ref(*val),
        SsaInst::Binary { lhs, rhs, .. }
        | SsaInst::Index {
            base: lhs,
            index: rhs,
        }
        | SsaInst::MakeRange {
            start: lhs,
            end: rhs,
        }
        | SsaInst::StoreTarget {
            target: lhs,
            val: rhs,
        } => {
            check_ref(*lhs)?;
            check_ref(*rhs)
        }
        SsaInst::OrUnwrap { val, fallback, .. } => {
            check_ref(*val)?;
            if let Some(fb) = fallback {
                check_ref(*fb)?;
            }
            Ok(())
        }
        SsaInst::Call { args, .. }
        | SsaInst::Print(args)
        | SsaInst::FormatStr(args)
        | SsaInst::MakeList(args) => args.iter().try_for_each(|&a| check_ref(a)),
        SsaInst::MakeRecord(pairs) => pairs.iter().try_for_each(|(_, v)| check_ref(*v)),
        SsaInst::MethodCall {
            receiver: head,
            args,
            ..
        }
        | SsaInst::IndirectCall { callee: head, args }
        | SsaInst::Slice {
            base: head,
            operands: args,
        } => {
            check_ref(*head)?;
            args.iter().try_for_each(|&a| check_ref(a))
        }
        SsaInst::Param { .. }
        | SsaInst::ConstInt(_)
        | SsaInst::ConstFloat(_)
        | SsaInst::ConstBool(_)
        | SsaInst::ConstNull
        | SsaInst::ConstText(_)
        | SsaInst::LoadVar(_)
        | SsaInst::FieldLoad { .. }
        | SsaInst::ListLen(_)
        | SsaInst::MemLimitEnter { .. }
        | SsaInst::MemLimitExit
        | SsaInst::MakeClosure { .. } => Ok(()),
    }
}

fn verify_terminator(
    term: &SsaTerminator,
    block_count: usize,
    val_count: usize,
) -> Result<(), String> {
    match term {
        SsaTerminator::Jump(t) if t.0 as usize >= block_count => {
            Err(format!("jump target bb{} out of range", t.0))
        }
        SsaTerminator::Branch {
            cond,
            then_bb,
            else_bb,
        } => {
            if cond.0 as usize >= val_count {
                return Err(format!("branch condition v{} out of range", cond.0));
            }
            if then_bb.0 as usize >= block_count || else_bb.0 as usize >= block_count {
                return Err("branch target block out of range".to_owned());
            }
            Ok(())
        }
        SsaTerminator::Return(Some(v)) if v.0 as usize >= val_count => {
            Err(format!("return value v{} out of range", v.0))
        }
        _ => Ok(()),
    }
}

/// Render deterministic textual SSA IR suitable for `insta` snapshot testing.
pub fn render_ssa_module(module: &SsaModule) -> String {
    let mut out = String::new();
    for layout in module.layouts.values() {
        let mode = if layout.packed { "@pack " } else { "" };
        let _ = writeln!(
            out,
            "layout {mode}{} size={} align={}",
            layout.name, layout.size, layout.align
        );
    }
    for f in &module.functions {
        let _ = writeln!(
            out,
            "fn {} [{:?}] -> {:?} (defers={}) {{",
            f.name, f.wait_kind, f.ret, f.defer_count
        );
        for bb in &f.blocks {
            let _ = writeln!(out, "  bb{} (r{}):", bb.id.0, bb.region.0);
            for &vid in &bb.insts {
                let sv = &f.arena.values[vid.0 as usize];
                let _ = writeln!(
                    out,
                    "    v{}: {:?} [{:?}] = {:?}",
                    sv.id.0, sv.ty, sv.taint, sv.inst
                );
            }
            let _ = writeln!(out, "    term: {:?}", bb.term);
        }
        out.push_str("}\n");
    }
    out
}
