//! SMT-LIB2 data types, literal encoders, and entry points for PRPL `prove`
//! blocks (`Task 7.2`, `S-VER-3`, `S-VER-4`): exact 64-bit bit-vectors
//! (`(_ BitVec 64)`), IEEE 754 `Float64`, signed overflow obligations (`F002`),
//! and `@bound(n)` loop unrolling.

use crate::lower_pir::lower_one_pir_prove;
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::ast::{BinOp, Expr, Program, ProveDecl, UnaryOp};

/// SMT-LIB2 scalar sort tracked for symbolic variables and counterexample models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum SmtSort {
    /// 64-bit bit-vector (`int` when `signed == true`, `u64` when `signed == false`).
    Bv64 {
        /// True for checked signed `int`, false for wrapping unsigned `u64`.
        signed: bool,
    },
    /// IEEE 754 binary64 floating point (`(_ FloatingPoint 11 53)`).
    Float64,
    /// Boolean (`Bool`).
    Bool,
}

impl SmtSort {
    /// Return the canonical SMT-LIB2 sort spelling.
    pub fn smt2_name(self) -> &'static str {
        match self {
            Self::Bv64 { .. } => "(_ BitVec 64)",
            Self::Float64 => "Float64",
            Self::Bool => "Bool",
        }
    }
}

/// Metadata for a declared symbolic variable in a `prove` block.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SmtVarInfo {
    /// SMT-LIB2 identifier name (e.g. `x` or `a__limbs__0`).
    pub smt_name: String,
    /// Human-readable PRPL display name (e.g. `x` or `a.limbs[0]`).
    pub display_name: String,
    /// SMT sort for decoding counterexample values from solver models.
    pub sort: SmtSort,
    /// Original bit-vector width and extension, when narrower than a PRPL int.
    pub narrow: Option<prpl_syntax::bitwise::IntFormat>,
}

/// Lowered SMT-LIB2 obligation scripts for one `prove` block.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SmtObligation {
    /// First unsupported operation, or the proof declaration for block-wide results.
    pub line: usize,
    /// The solver must find an input satisfying all active assumptions.
    pub assumptions_check_smt2: Option<String>,
    /// Whether a reachable path needs another loop iteration.
    pub bound_check_smt2: Option<String>,
    /// Whether any conditional user assertion can be reached.
    pub reachability_smt2: Option<String>,
    /// Reason this proof needs a theory outside the supported fragment.
    pub unsupported: Option<&'static str>,
    /// Human-readable proof name.
    pub name: String,
    /// Number of `assert(...)` obligations generated.
    pub obligation_count: usize,
    /// `@bound(n)` unrolling depth applied (`S-VER-4`).
    pub unroll_bound: usize,
    /// Complete standalone SMT-LIB2 script (`QF_BV` or `QF_FPBV`) with `(check-sat)`.
    pub smt2: String,
    /// SMT-LIB2 script body (no `(check-sat)`) for checking F002 signed overflow reachability.
    pub overflow_check_smt2: Option<String>,
    /// Reachability of checked division or remainder by zero (F004).
    pub zero_check_smt2: Option<String>,
    /// SMT-LIB2 script body (no `(check-sat)`) for checking negated user assertions.
    pub assertion_check_smt2: String,
    /// Declared symbolic variables in declaration order for model extraction.
    pub vars: Vec<SmtVarInfo>,
    /// True if floating-point theory (`QF_FPBV`) is required.
    pub uses_float: bool,
    /// True if any reachable path performs checked signed `int` arithmetic.
    pub has_checked_signed_arith: bool,
}

/// Extract `@bound(n)` decorator value from a `prove` block (defaults to 8).
pub fn prove_unroll_bound(prove: &ProveDecl) -> usize {
    for d in &prove.decorators {
        if d.name == "bound"
            && let Some(Expr::Int { value, .. }) = d.args.first()
            && let Ok(n) = usize::try_from(*value)
        {
            return n.clamp(1, 256);
        }
    }
    8
}

/// Lower every `PirProve` block in a lowered `PirModule` into SMT-LIB2 obligations.
pub fn lower_pir_proofs(pir: &PirModule) -> Vec<SmtObligation> {
    pir.proves
        .iter()
        .map(|prove| lower_one_pir_prove(pir, prove))
        .collect()
}

/// Lower every `prove "..." { ... }` declaration in an AST `Program` via PIR into SMT-LIB2.
pub fn lower_program_proofs(program: &Program) -> Vec<SmtObligation> {
    let checked = check_program(program, "<prove>");
    let pir = lower_program(program, &checked);
    lower_pir_proofs(&pir)
}

/// Format an `i64` as an exact 64-bit SMT-LIB2 hex bit-vector literal.
pub fn bv64_lit(v: i64) -> String {
    format!("#x{:016x}", v.cast_unsigned())
}

/// Format an `f64` as an exact IEEE 754 SMT-LIB2 `Float64` `(fp sign exp sig)` literal.
pub fn fp64_lit(v: f64) -> String {
    let bits = v.to_bits();
    let sign = (bits >> 63) & 1;
    let exp = (bits >> 52) & 0x7ff;
    let sig = bits & 0x000f_ffff_ffff_ffff;
    format!("(fp #b{sign:01b} #b{exp:011b} #x{sig:013x})")
}

/// Convert a simple AST expression into an exact SMT-LIB2 bit-vector/boolean S-expression.
pub fn expr_to_smt2(expr: &Expr) -> String {
    match expr {
        Expr::Int { value, .. } => bv64_lit(*value),
        Expr::WideInt { limbs, .. } => format!(
            "#x{:016x}{:016x}{:016x}{:016x}{:016x}{:016x}{:016x}{:016x}",
            limbs[7], limbs[6], limbs[5], limbs[4], limbs[3], limbs[2], limbs[1], limbs[0]
        ),
        Expr::Float { value, .. } => fp64_lit(*value),
        Expr::Bool { value, .. } => value.to_string(),
        Expr::Ident { name, .. } => name.clone(),
        Expr::Unary { op, expr, .. } => match op {
            UnaryOp::Not => format!("(not {})", expr_to_smt2(expr)),
            UnaryOp::Complement => format!("(bvnot {})", expr_to_smt2(expr)),
            UnaryOp::Neg => format!("(bvneg {})", expr_to_smt2(expr)),
        },
        Expr::Binary {
            op, left, right, ..
        } => {
            let l = expr_to_smt2(left);
            let r = expr_to_smt2(right);
            let exponent = match right.as_ref() {
                Expr::Int { value, .. } => Some(*value),
                _ => None,
            };
            binary_term(*op, &l, &r, exponent)
        }
        Expr::Call { callee, args, .. } => {
            let cname = match callee.as_ref() {
                Expr::Ident { name, .. } => name.clone(),
                _ => "fn_call".to_owned(),
            };
            if args.is_empty() {
                cname
            } else {
                let rendered: Vec<String> = args.iter().map(|(_, a)| expr_to_smt2(a)).collect();
                format!("({cname} {})", rendered.join(" "))
            }
        }
        _ => bv64_lit(0),
    }
}

pub(crate) fn bit_symbol(bit: prpl_syntax::bitwise::BitOp) -> &'static str {
    use prpl_syntax::bitwise::BitOp;
    match bit {
        BitOp::And => "bvand",
        BitOp::Or => "bvor",
        BitOp::Xor => "bvxor",
        BitOp::Shl | BitOp::LimitedLeft(_) => "bvshl",
        BitOp::Shr | BitOp::LimitedRight(_) => "bvashr",
        BitOp::Ushr | BitOp::LimitedLogical(_) => "bvlshr",
    }
}

fn binary_term(op: BinOp, l: &str, r: &str, exponent: Option<i64>) -> String {
    let smt_op = match op {
        BinOp::Bit(bit) => bit_symbol(bit),
        BinOp::Add => "bvadd",
        BinOp::Sub => "bvsub",
        BinOp::Mul => "bvmul",
        BinOp::Div => "bvsdiv",
        BinOp::Rem => "bvsrem",
        BinOp::Eq => "=",
        BinOp::Pow => return crate::power::power_term(l, r, exponent, false),
        BinOp::Ne => return format!("(not (= {l} {r}))"),
        BinOp::Lt => "bvslt",
        BinOp::Le => "bvsle",
        BinOp::Gt => "bvsgt",
        BinOp::Ge => "bvsge",
        BinOp::And => "and",
        BinOp::Or => "or",
    };
    format!("({smt_op} {l} {r})")
}
