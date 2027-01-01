//! Polyhedral loop optimizer: L1 cache tiling and loop interchange (`R34`, `46.7`).
#![allow(clippy::similar_names)]
//!
//! Reorder only exclusive, constant-size loops with independent row-major destinations.
//! Leave unsupported shapes and expressions in source order.

use prpl_pir::{PirExpr, PirFn, PirStmt};
use prpl_syntax::ast::BinOp;
use prpl_types::Ty;

/// Default L1-cache tile size (32 × 32 f32/f64 tiles fit inside 32–48 KB L1D).
pub const L1_TILE_SIZE: i64 = 32;

/// Summary of polyhedral loop transformations applied to a module.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolyhedralReport {
    /// Number of affine loop nests tiled and interchanged.
    pub nests_tiled: usize,
}

/// Apply polyhedral L1 tiling and unit-stride loop interchange to `func`.
pub fn optimize_polyhedral_fn(func: &mut PirFn) -> PolyhedralReport {
    let mut report = PolyhedralReport::default();
    transform_stmts(&mut func.body, &mut report);
    report
}

/// Apply polyhedral L1 tiling to a slice of top-level statements.
pub fn optimize_polyhedral_stmts(stmts: &mut [PirStmt]) -> PolyhedralReport {
    let mut report = PolyhedralReport::default();
    transform_stmts(stmts, &mut report);
    report
}

fn transform_stmts(stmts: &mut [PirStmt], report: &mut PolyhedralReport) {
    for stmt in stmts.iter_mut() {
        if let Some(tiled) = try_tile_gemm_nest(stmt) {
            *stmt = tiled;
            report.nests_tiled += 1;
            continue;
        }
        match stmt {
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                transform_stmts(then_body, report);
                transform_stmts(else_body, report);
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::MemLimit { body, .. } => transform_stmts(body, report),
            PirStmt::Let { .. }
            | PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
    }
}

/// Match a canonical 3-deep affine reduction nest:
/// ```prpl
/// for i in 0..N {
///   for j in 0..M {
///     for k in 0..K {
///       C[i * M + j] = C[i * M + j] + A[i * K + k] * B[k * M + j]
///     }
///   }
/// }
/// ```
/// Since addition is associative over integers and reduction order is preserved per `(i, j)`
/// when `k` is tiled/interchanged with `j` (pure accumulation into disjoint `C[i, j]` slots),
/// tiling `(i, k, j)` into `(ii, kk, jj, i, k, j)` preserves exact `k`-accumulation order
/// for every `(i, j)` element — guaranteeing bit-identical IEEE-754 floating-point results!
fn try_tile_gemm_nest(stmt: &PirStmt) -> Option<PirStmt> {
    let PirStmt::ForRange {
        var: i_var,
        start: PirExpr::Int(0),
        end: n_end,
        body: i_body,
        inclusive: false,
    } = stmt
    else {
        return None;
    };
    let [
        PirStmt::ForRange {
            var: j_var,
            start: PirExpr::Int(0),
            end: m_end,
            body: j_body,
            inclusive: false,
        },
    ] = i_body.as_slice()
    else {
        return None;
    };
    let [
        PirStmt::ForRange {
            var: k_var,
            start: PirExpr::Int(0),
            end: k_end,
            body: k_body,
            inclusive: false,
        },
    ] = j_body.as_slice()
    else {
        return None;
    };
    if i_var == j_var || j_var == k_var || i_var == k_var {
        return None;
    }
    let width = constant_dimensions(n_end, m_end, k_end)?;
    if [i_var, j_var, k_var]
        .iter()
        .any(|name| name.starts_with("__poly_"))
    {
        return None;
    }
    if !is_pure_affine_gemm_body(k_body, i_var, j_var, width) {
        return None;
    }

    let tile = L1_TILE_SIZE;
    let ii_var = format!("__poly_ii_{i_var}");
    let kk_var = format!("__poly_kk_{k_var}");
    let jj_var = format!("__poly_jj_{j_var}");

    let n_blocks = ceil_div_expr(n_end.clone(), tile);
    let k_blocks = ceil_div_expr(k_end.clone(), tile);
    let m_blocks = ceil_div_expr(m_end.clone(), tile);

    let i_start = mul_const(&ii_var, tile);
    let i_stop = min_bound_expr(add_const(i_start.clone(), tile), n_end.clone());
    let k_start = mul_const(&kk_var, tile);
    let k_stop = min_bound_expr(add_const(k_start.clone(), tile), k_end.clone());
    let j_start = mul_const(&jj_var, tile);
    let j_stop = min_bound_expr(add_const(j_start.clone(), tile), m_end.clone());

    // Innermost loop is `j` (unit-stride across C[i, j] and B[k, j] for SIMD FMA!).
    // Outer `kk` -> `k` preserves the EXACT sequential `k = 0..K` accumulation order
    // for every `(i, j)` cell, so floating-point sums are bit-for-bit identical!
    let j_loop = for_range(j_var, j_start, j_stop, k_body.clone());
    let k_loop = for_range(k_var, k_start, k_stop, vec![j_loop]);
    let i_loop = for_range(i_var, i_start, i_stop, vec![k_loop]);
    let jj_loop = for_range(&jj_var, PirExpr::Int(0), m_blocks, vec![i_loop]);
    let kk_loop = for_range(&kk_var, PirExpr::Int(0), k_blocks, vec![jj_loop]);
    Some(for_range(&ii_var, PirExpr::Int(0), n_blocks, vec![kk_loop]))
}

fn variable(expr: &PirExpr, name: &str) -> bool {
    matches!(expr, PirExpr::Var(id, Ty::Int) if id == name)
}

// Only interchange rows with a provably injective destination i * width + j.
fn row_major(index: &PirExpr, i: &str, j: &str, width: i64) -> bool {
    let PirExpr::Binary {
        op: BinOp::Add,
        left,
        right,
        ..
    } = index
    else {
        return false;
    };
    let PirExpr::Binary {
        op: BinOp::Mul,
        left: row,
        right: stride,
        ..
    } = left.as_ref()
    else {
        return false;
    };
    variable(row, i)
        && matches!(stride.as_ref(), PirExpr::Int(n) if *n == width)
        && variable(right, j)
}

fn independent(expr: &PirExpr, target: &str) -> bool {
    match expr {
        PirExpr::Int(_) | PirExpr::Float(_) => true,
        PirExpr::Var(name, _) => name != target && !name.starts_with("__poly_"),
        PirExpr::Binary {
            op: BinOp::Add | BinOp::Mul | BinOp::Sub,
            left,
            right,
            ..
        }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        } => independent(left, target) && independent(right, target),
        PirExpr::Word { .. }
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Format(_)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
        | PirExpr::Unary { .. }
        | PirExpr::Binary { .. }
        | PirExpr::Call { .. }
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Slice { .. }
        | PirExpr::As { .. }
        | PirExpr::Quantity { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Is { .. }
        | PirExpr::OrElse { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(_, _) => false,
    }
}

fn is_pure_affine_gemm_body(body: &[PirStmt], i: &str, j: &str, width: i64) -> bool {
    let [
        PirStmt::AssignTarget {
            target: PirExpr::Index { base, index, .. },
            op,
            value,
            ..
        },
    ] = body
    else {
        return false;
    };
    let PirExpr::Var(target, _) = base.as_ref() else {
        return false;
    };
    if target.starts_with("__poly_") || !row_major(index, i, j, width) {
        return false;
    }
    if *op == prpl_syntax::ast::AssignOp::Add {
        return independent(value, target);
    }
    let PirExpr::Binary {
        op: BinOp::Add,
        left,
        right,
        ..
    } = value
    else {
        return false;
    };
    let PirExpr::Index { base, index, .. } = left.as_ref() else {
        return false;
    };
    *op == prpl_syntax::ast::AssignOp::Set
        && matches!(base.as_ref(), PirExpr::Var(name, _) if name == target)
        && row_major(index, i, j, width)
        && independent(right, target)
}

fn constant_dimensions(n: &PirExpr, m: &PirExpr, k: &PirExpr) -> Option<i64> {
    let [PirExpr::Int(n), PirExpr::Int(m), PirExpr::Int(k)] = [n, m, k] else {
        return None;
    };
    let limit = i64::MAX - L1_TILE_SIZE;
    if ![n, m, k].into_iter().all(|v| (1..=limit).contains(v)) {
        return None;
    }
    n.checked_mul(*m)?;
    Some(*m)
}

fn for_range(var: &str, start: PirExpr, end: PirExpr, body: Vec<PirStmt>) -> PirStmt {
    PirStmt::ForRange {
        var: var.to_owned(),
        start,
        end,
        inclusive: false,
        body,
    }
}

fn mul_const(var: &str, c: i64) -> PirExpr {
    PirExpr::Binary {
        op: BinOp::Mul,
        left: Box::new(PirExpr::Var(var.to_owned(), Ty::Int)),
        right: Box::new(PirExpr::Int(c)),
        ty: Ty::Int,
        line: 0,
    }
}

fn add_const(expr: PirExpr, c: i64) -> PirExpr {
    PirExpr::Binary {
        op: BinOp::Add,
        left: Box::new(expr),
        right: Box::new(PirExpr::Int(c)),
        ty: Ty::Int,
        line: 0,
    }
}

fn ceil_div_expr(n: PirExpr, tile: i64) -> PirExpr {
    PirExpr::Call {
        callee: "div".to_owned(),
        args: vec![add_const(n, tile - 1), PirExpr::Int(tile)],
        ret_ty: Ty::Int,
        line: 0,
    }
}

fn min_bound_expr(a: PirExpr, b: PirExpr) -> PirExpr {
    PirExpr::Ternary {
        cond: Box::new(PirExpr::Binary {
            op: BinOp::Lt,
            left: Box::new(a.clone()),
            right: Box::new(b.clone()),
            ty: Ty::Bool,
            line: 0,
        }),
        then_expr: Box::new(a),
        else_expr: Box::new(b),
        ty: Ty::Int,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiled(end: &str, rhs: &str) -> usize {
        let source = format!(
            "@allow_mutation(`accumulate`)\nfn f(): int {{\nlet mut c = [0,0,0,0]\nfor i in 0..{end} {{\nfor j in 0..2 {{\nfor k in 0..2 {{\nc[i * 2 + j] = {rhs}\n}}\n}}\n}}\nreturn c[0]\n}}"
        );
        let program = prpl_syntax::parse(&source, "loop.prpl").program;
        let checked = prpl_check::check_program(&program, "loop.prpl");
        let mut pir = prpl_pir::lower_program(&program, &checked);
        optimize_polyhedral_fn(&mut pir.functions[0]).nests_tiled
    }

    #[test]
    fn only_independent_cells_can_change_order() {
        assert_eq!(tiled("2", "c[1 - j] + k"), 0);
        assert_eq!(tiled("=1", "c[i * 2 + j] + k"), 0);
        assert_eq!(tiled("2", "c[i * 2 + j] + k"), 1);
    }
}
