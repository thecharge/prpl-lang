//! SMT-backed CEGIS Superoptimizer using vendored Z3 `Optimize` (`46.10`).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::format_push_string,
    clippy::needless_borrows_for_generic_args,
    clippy::similar_names
)]
//!
//! Synthesizes minimum-cycle branchless bare-metal instruction sequences for
//! hot pure scalar kernels (`abs`, `min`, `max`) and mathematically proves
//! bit-for-bit equivalence across all $2^{64}$ / $2^{128}$ signed 64-bit inputs.

use z3::ast::{BV, Int};
use z3::{Optimize, SatResult, Solver};

/// Bit-width of PRPL native signed integers (`i64`) for full formal verification.
pub const BITS: u32 = 64;
/// Width-reduced bitvector width used during synthesis before full 64-bit verification.
const SYNTH_BITS: u32 = 8;

/// Bare-metal branchless ISA operations with cycle latencies.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[repr(u8)]
pub enum SuperOp {
    /// Pass-through (`0` cycles; enables shorter sequences).
    Nop = 0,
    /// Two's-complement addition (`1` cycle).
    Add = 1,
    /// Two's-complement subtraction (`1` cycle).
    Sub = 2,
    /// Bitwise XOR (`1` cycle).
    Xor = 3,
    /// Bitwise AND (`1` cycle).
    And = 4,
    /// Bitwise OR (`1` cycle).
    Or = 5,
    /// Arithmetic right shift (`1` cycle).
    Ashr = 6,
    /// Signed less-than mask: `-1` if `a < b` else `0` (`cmp + sbb`, `2` cycles).
    SltMask = 7,
    /// Signed multiply (`3` cycles; avoided by `Optimize` unless necessary).
    Mul = 8,
}

impl SuperOp {
    const ALL: [Self; 9] = [
        Self::Nop,
        Self::Add,
        Self::Sub,
        Self::Xor,
        Self::And,
        Self::Or,
        Self::Ashr,
        Self::SltMask,
        Self::Mul,
    ];

    /// Hardware cycle latency used by Z3 `Optimize`.
    #[must_use]
    pub const fn cycles(self) -> i64 {
        match self {
            Self::Nop => 0,
            Self::Add | Self::Sub | Self::Xor | Self::And | Self::Or | Self::Ashr => 1,
            Self::SltMask => 2,
            Self::Mul => 3,
        }
    }

    fn from_id(id: i64) -> Self {
        Self::ALL.get(id as usize).copied().unwrap_or(Self::Nop)
    }
}

/// One SSA instruction in a synthesized bare-metal sequence.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct SynthInsn {
    /// Selected opcode.
    pub op: SuperOp,
    /// First operand register index.
    pub a1: usize,
    /// Second operand register index.
    pub a2: usize,
}

/// A formally verified branchless instruction sequence.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct VerifiedProgram {
    /// Synthesized instructions in SSA order.
    pub insns: Vec<SynthInsn>,
    /// Minimum total cycle latency proven by Z3 `Optimize`.
    pub total_cycles: i64,
    /// Number of CEGIS synthesis/verification iterations.
    pub iterations: usize,
}

impl VerifiedProgram {
    /// Emit the verified sequence as branchless C11 (works on native, WASM, embedded, CUDA/HIP).
    #[must_use]
    pub fn emit_c11(&self, param_names: &[&str]) -> String {
        let mut out = String::new();
        for (i, insn) in self.insns.iter().enumerate() {
            let dst = format!("_so{i}");
            let s1 = reg_name(insn.a1, param_names);
            let s2 = reg_name(insn.a2, param_names);
            let rhs = match insn.op {
                SuperOp::Nop => s1,
                SuperOp::Add => format!("(int64_t)((uint64_t){s1} + (uint64_t){s2})"),
                SuperOp::Sub => format!("(int64_t)((uint64_t){s1} - (uint64_t){s2})"),
                SuperOp::Xor => format!("(int64_t)((uint64_t){s1} ^ (uint64_t){s2})"),
                SuperOp::And => format!("(int64_t)((uint64_t){s1} & (uint64_t){s2})"),
                SuperOp::Or => format!("(int64_t)((uint64_t){s1} | (uint64_t){s2})"),
                SuperOp::Ashr => format!("({s1} >> ({s2} & 63))"),
                SuperOp::SltMask => format!("(-((int64_t)({s1} < {s2})))"),
                SuperOp::Mul => format!("(int64_t)((uint64_t){s1} * (uint64_t){s2})"),
            };
            out.push_str(&format!("int64_t {dst} = {rhs};\n"));
        }
        let last = self.insns.len().saturating_sub(1);
        out.push_str(&format!("return _so{last};\n"));
        out
    }

    /// Emit the verified sequence as branchless LLVM IR (`i64`).
    #[must_use]
    pub fn emit_llvm_ir(&self, param_names: &[&str]) -> String {
        let mut out = String::new();
        for (i, insn) in self.insns.iter().enumerate() {
            let dst = format!("%so{i}");
            let s1 = llvm_reg_name(insn.a1, param_names);
            let s2 = llvm_reg_name(insn.a2, param_names);
            let line = match insn.op {
                SuperOp::Nop => format!("  {dst} = add i64 {s1}, 0\n"),
                SuperOp::Add => format!("  {dst} = add i64 {s1}, {s2}\n"),
                SuperOp::Sub => format!("  {dst} = sub i64 {s1}, {s2}\n"),
                SuperOp::Xor => format!("  {dst} = xor i64 {s1}, {s2}\n"),
                SuperOp::And => format!("  {dst} = and i64 {s1}, {s2}\n"),
                SuperOp::Or => format!("  {dst} = or i64 {s1}, {s2}\n"),
                SuperOp::Ashr => format!("  {dst} = ashr i64 {s1}, {s2}\n"),
                SuperOp::SltMask => format!(
                    "  %cmp{i} = icmp slt i64 {s1}, {s2}\n  {dst} = sext i1 %cmp{i} to i64\n"
                ),
                SuperOp::Mul => format!("  {dst} = mul i64 {s1}, {s2}\n"),
            };
            out.push_str(&line);
        }
        let last = self.insns.len().saturating_sub(1);
        out.push_str(&format!("  ret i64 %so{last}\n"));
        out
    }
}

fn reg_name(idx: usize, params: &[&str]) -> String {
    if idx < params.len() {
        params[idx].to_owned()
    } else {
        format!("_so{}", idx - params.len())
    }
}

fn llvm_reg_name(idx: usize, params: &[&str]) -> String {
    if idx < params.len() {
        params[idx].to_owned()
    } else {
        format!("%so{}", idx - params.len())
    }
}

/// Target scalar kernel for CEGIS superoptimization.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum SuperoptKernel {
    /// Branchless `abs(x)` over all $2^{64}$ signed 64-bit integers.
    AbsI64,
    /// Branchless overflow-safe `min(x, y)` over all $2^{128}$ pairs of 64-bit signed integers.
    MinI64,
    /// Branchless overflow-safe `max(x, y)` over all $2^{128}$ pairs of 64-bit signed integers.
    MaxI64,
}

/// Synthesize and formally prove a minimum-cycle branchless bare-metal sequence for `kernel`.
#[must_use]
pub fn superoptimize(kernel: SuperoptKernel) -> Option<VerifiedProgram> {
    match kernel {
        SuperoptKernel::AbsI64 => cegis_unary_abs(),
        SuperoptKernel::MinI64 => cegis_binary_minmax(true),
        SuperoptKernel::MaxI64 => cegis_binary_minmax(false),
    }
}

fn spec_abs(x: &BV, bits: u32) -> BV {
    let zero = BV::from_i64(0, bits);
    x.bvslt(&zero).ite(&x.bvneg(), x)
}

fn spec_minmax(x: &BV, y: &BV, is_min: bool) -> BV {
    if is_min {
        x.bvslt(y).ite(x, y)
    } else {
        x.bvsgt(y).ite(x, y)
    }
}

fn op_cost_int(op_var: &Int) -> Int {
    let mut cost = Int::from_i64(SuperOp::ALL[SuperOp::ALL.len() - 1].cycles());
    for idx in (0..SuperOp::ALL.len() - 1).rev() {
        let eq = op_var.eq(&Int::from_i64(idx as i64));
        cost = eq.ite(&Int::from_i64(SuperOp::ALL[idx].cycles()), &cost);
    }
    cost
}

fn read_sym_reg(idx: &Int, regs: &[BV]) -> BV {
    let mut expr = regs[0].clone();
    for (i, reg) in regs.iter().enumerate().skip(1) {
        expr = idx.eq(&Int::from_i64(i as i64)).ite(reg, &expr);
    }
    expr
}

fn exec_symbolic(init_regs: Vec<BV>, bits: u32, ops: &[Int], a1s: &[Int], a2s: &[Int]) -> BV {
    let mut regs = init_regs;
    let neg_one = BV::from_i64(-1, bits);
    let zero = BV::from_i64(0, bits);
    for i in 0..ops.len() {
        let v1 = read_sym_reg(&a1s[i], &regs);
        let v2 = read_sym_reg(&a2s[i], &regs);
        let op = &ops[i];
        let slt = v1.bvslt(&v2).ite(&neg_one, &zero);
        let r8 = v1.bvmul(&v2);
        let r7 = op.eq(&Int::from_i64(7)).ite(&slt, &r8);
        let r6 = op.eq(&Int::from_i64(6)).ite(&v1.bvashr(&v2), &r7);
        let r5 = op.eq(&Int::from_i64(5)).ite(&v1.bvor(&v2), &r6);
        let r4 = op.eq(&Int::from_i64(4)).ite(&v1.bvand(&v2), &r5);
        let r3 = op.eq(&Int::from_i64(3)).ite(&v1.bvxor(&v2), &r4);
        let r2 = op.eq(&Int::from_i64(2)).ite(&v1.bvsub(&v2), &r3);
        let r1 = op.eq(&Int::from_i64(1)).ite(&v1.bvadd(&v2), &r2);
        let res = op.eq(&Int::from_i64(0)).ite(&v1, &r1);
        regs.push(res);
    }
    regs.pop().expect("non-empty regs")
}

fn exec_concrete(init_regs: Vec<BV>, insns: &[SynthInsn]) -> BV {
    exec_concrete_bits(init_regs, BITS, insns)
}

fn exec_concrete_bits(init_regs: Vec<BV>, bits: u32, insns: &[SynthInsn]) -> BV {
    let mut regs = init_regs;
    let neg_one = BV::from_i64(-1, bits);
    let zero = BV::from_i64(0, bits);
    for insn in insns {
        let v1 = &regs[insn.a1];
        let v2 = &regs[insn.a2];
        let res = match insn.op {
            SuperOp::Nop => v1.clone(),
            SuperOp::Add => v1.bvadd(v2),
            SuperOp::Sub => v1.bvsub(v2),
            SuperOp::Xor => v1.bvxor(v2),
            SuperOp::And => v1.bvand(v2),
            SuperOp::Or => v1.bvor(v2),
            SuperOp::Ashr => v1.bvashr(v2),
            SuperOp::SltMask => v1.bvslt(v2).ite(&neg_one, &zero),
            SuperOp::Mul => v1.bvmul(v2),
        };
        regs.push(res);
    }
    regs.pop().expect("non-empty regs")
}

fn cegis_unary_abs() -> Option<VerifiedProgram> {
    const NUM_INSNS: usize = 3;
    let opt = Optimize::new();
    let (ops, a1s, a2s) = setup_synth_vars(&opt, NUM_INSNS, 2);

    let shift_synth = BV::from_i64(i64::from(SYNTH_BITS - 1), SYNTH_BITS);
    let shift_full = BV::from_i64(i64::from(BITS - 1), BITS);
    for ex in [0i64, 5, -5, -128] {
        let xv = BV::from_i64(ex, SYNTH_BITS);
        let out = exec_symbolic(
            vec![xv.clone(), shift_synth.clone()],
            SYNTH_BITS,
            &ops,
            &a1s,
            &a2s,
        );
        opt.assert(&out.eq(&spec_abs(&xv, SYNTH_BITS)));
    }

    for iteration in 1..=20 {
        if opt.check(&[]) != SatResult::Sat {
            return None;
        }
        let insns = extract_program(&opt, &ops, &a1s, &a2s)?;
        // Formally verify across ALL 2^64 64-bit signed inputs!
        let verify = Solver::new();
        let x = BV::new_const("x", BITS);
        let cand = exec_concrete(vec![x.clone(), shift_full.clone()], &insns);
        verify.assert(&cand.eq(&spec_abs(&x, BITS)).not());
        if verify.check() == SatResult::Unsat {
            let total_cycles = insns.iter().map(|i| i.op.cycles()).sum();
            return Some(VerifiedProgram {
                insns,
                total_cycles,
                iterations: iteration,
            });
        }
        let model = verify.get_model()?;
        let ce = model.eval(&x, true)?.as_i64()?;
        let xv = BV::from_i64(i64::from(ce as i8), SYNTH_BITS);
        let out = exec_symbolic(
            vec![xv.clone(), shift_synth.clone()],
            SYNTH_BITS,
            &ops,
            &a1s,
            &a2s,
        );
        opt.assert(&out.eq(&spec_abs(&xv, SYNTH_BITS)));
    }
    None
}

fn cegis_binary_minmax(is_min: bool) -> Option<VerifiedProgram> {
    const NUM_INSNS: usize = 4;
    let opt = Optimize::new();
    let (ops, a1s, a2s) = setup_synth_vars(&opt, NUM_INSNS, 2);

    for (ex_x, ex_y) in [
        (0i64, 0i64),
        (5, 3),
        (-5, 3),
        (-10, -20),
        (-128, 1),
        (127, -128),
    ] {
        let xv = BV::from_i64(ex_x, SYNTH_BITS);
        let yv = BV::from_i64(ex_y, SYNTH_BITS);
        let out = exec_symbolic(vec![xv.clone(), yv.clone()], SYNTH_BITS, &ops, &a1s, &a2s);
        opt.assert(&out.eq(&spec_minmax(&xv, &yv, is_min)));
    }

    for iteration in 1..=24 {
        if opt.check(&[]) != SatResult::Sat {
            return None;
        }
        let insns = extract_program(&opt, &ops, &a1s, &a2s)?;
        // Stage A: verify across all 2^16 8-bit pairs for exact synthesis feedback.
        let v_small = Solver::new();
        let sx = BV::new_const("sx", SYNTH_BITS);
        let sy = BV::new_const("sy", SYNTH_BITS);
        let cand_s = exec_concrete_bits(vec![sx.clone(), sy.clone()], SYNTH_BITS, &insns);
        v_small.assert(&cand_s.eq(&spec_minmax(&sx, &sy, is_min)).not());
        if v_small.check() == SatResult::Sat {
            let model = v_small.get_model()?;
            let ce_x = model.eval(&sx, true)?.as_i64()?;
            let ce_y = model.eval(&sy, true)?.as_i64()?;
            let xv = BV::from_i64(ce_x, SYNTH_BITS);
            let yv = BV::from_i64(ce_y, SYNTH_BITS);
            let out = exec_symbolic(vec![xv.clone(), yv.clone()], SYNTH_BITS, &ops, &a1s, &a2s);
            opt.assert(&out.eq(&spec_minmax(&xv, &yv, is_min)));
            continue;
        }
        // Stage B: formally verify across ALL 2^128 64-bit signed (x, y) pairs!
        let verify = Solver::new();
        let x = BV::new_const("x", BITS);
        let y = BV::new_const("y", BITS);
        let cand = exec_concrete_bits(vec![x.clone(), y.clone()], BITS, &insns);
        verify.assert(&cand.eq(&spec_minmax(&x, &y, is_min)).not());
        if verify.check() == SatResult::Unsat {
            let total_cycles = insns.iter().map(|i| i.op.cycles()).sum();
            return Some(VerifiedProgram {
                insns,
                total_cycles,
                iterations: iteration,
            });
        }
        return None;
    }
    None
}

fn setup_synth_vars(
    opt: &Optimize,
    num_insns: usize,
    init_count: usize,
) -> (Vec<Int>, Vec<Int>, Vec<Int>) {
    let mut ops = Vec::with_capacity(num_insns);
    let mut a1s = Vec::with_capacity(num_insns);
    let mut a2s = Vec::with_capacity(num_insns);
    let mut cost = Int::from_i64(0);
    for i in 0..num_insns {
        let op = Int::new_const(format!("op_{i}"));
        let a1 = Int::new_const(format!("a1_{i}"));
        let a2 = Int::new_const(format!("a2_{i}"));
        let limit = Int::from_i64((init_count + i) as i64);
        opt.assert(&op.ge(&Int::from_i64(0)));
        opt.assert(&op.lt(&Int::from_i64(SuperOp::ALL.len() as i64)));
        opt.assert(&a1.ge(&Int::from_i64(0)));
        opt.assert(&a1.lt(&limit));
        opt.assert(&a2.ge(&Int::from_i64(0)));
        opt.assert(&a2.lt(&limit));
        cost = Int::add(&[&cost, &op_cost_int(&op)]);
        ops.push(op);
        a1s.push(a1);
        a2s.push(a2);
    }
    opt.minimize(&cost);
    (ops, a1s, a2s)
}

fn extract_program(
    opt: &Optimize,
    ops: &[Int],
    a1s: &[Int],
    a2s: &[Int],
) -> Option<Vec<SynthInsn>> {
    let model = opt.get_model()?;
    let mut insns = Vec::with_capacity(ops.len());
    for i in 0..ops.len() {
        let op = SuperOp::from_id(model.eval(&ops[i], true)?.as_i64()?);
        let a1 = model.eval(&a1s[i], true)?.as_i64()? as usize;
        let a2 = model.eval(&a2s[i], true)?.as_i64()? as usize;
        insns.push(SynthInsn { op, a1, a2 });
    }
    Some(insns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cegis_synthesizes_and_proves_branchless_abs_i64() {
        let prog = superoptimize(SuperoptKernel::AbsI64).expect("proven abs");
        assert!(
            prog.total_cycles <= 3,
            "expected <=3 cycles, got {}",
            prog.total_cycles
        );
        let c11 = prog.emit_c11(&["x", "63"]);
        assert!(c11.contains("return _so2;"));
        let llvm = prog.emit_llvm_ir(&["%x", "63"]);
        assert!(llvm.contains("ret i64 %so2"));
    }

    #[test]
    fn cegis_synthesizes_and_proves_overflow_safe_min_i64() {
        let prog = superoptimize(SuperoptKernel::MinI64).expect("proven min");
        assert!(
            prog.total_cycles <= 5,
            "expected <=5 cycles, got {}",
            prog.total_cycles
        );
        let llvm = prog.emit_llvm_ir(&["%x", "%y"]);
        assert!(llvm.contains("icmp slt"));
    }
}
