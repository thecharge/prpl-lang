//! Core arena-allocated SSA IR types and data structures.

use crate::PirIsTarget;
use prpl_check::{Ty, WaitKind};
use prpl_syntax::ast::{BinOp, UnaryOp};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    /// Exact base-10 decimal constant.
    ConstDecimal(String),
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
    /// A fixed-width integer binding or calculation.
    Word {
        /// Declared width and signedness, independent of any literal value.
        format: prpl_syntax::bitwise::IntFormat,
        /// Operands are SSA references in evaluation order.
        operation: crate::PirWord<ValueId>,
        /// Source location for the first fault.
        line: usize,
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
        /// Evaluated failure message.
        message: ValueId,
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
    /// Preserve a numeric refinement and its source fault before the value is used.
    CheckRange {
        /// Declared scalar kind.
        scalar: prpl_syntax::range_guard::Scalar,
        /// Evaluated operand.
        val: ValueId,
        /// Inclusive endpoints and optional source diagnostic.
        limits: crate::PirLimits,
        /// Source binding line.
        line: usize,
    },
    /// Validate the declared ranges before publishing a value.
    CheckContract {
        /// Value evaluated exactly once.
        val: ValueId,
        /// Recursive plan shared with the interpreter.
        guard: prpl_syntax::range_guard::Guard,
        /// A fallible function can return its error unchanged.
        fallible: bool,
        /// Source line of this store, argument or return.
        line: usize,
    },
    /// Validate the final record after spread evaluation.
    CheckRecord {
        /// Record to return after validation.
        val: ValueId,
        /// Surviving field constraints.
        ranges: Vec<prpl_syntax::record_ranges::MergedRange>,
        /// Source binding line.
        line: usize,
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
    /// Ternary conditional select `cond ? then_val : else_val`.
    Select {
        /// Boolean condition value.
        cond: ValueId,
        /// Value selected when `cond` is true.
        then_val: ValueId,
        /// Value selected when `cond` is false.
        else_val: ValueId,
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
    Exit(Option<ValueId>),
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
