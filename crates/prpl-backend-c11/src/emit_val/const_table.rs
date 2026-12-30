//! Emit constant numeric list literals as `static const` C11 tables in `.rodata`/flash.

use super::ValEmitter;
use prpl_pir::PirExpr;
use prpl_syntax::ast::UnaryOp;
use std::fmt::Write as _;

/// Minimum element count to hoist a constant numeric list into `.rodata`.
const MIN_CONST_TABLE_LEN: usize = 4;

enum ConstTable {
    I8(Vec<i8>),
    I64(Vec<i64>),
    F64(Vec<f64>),
}

fn const_int(expr: &PirExpr) -> Option<i64> {
    match expr {
        PirExpr::Int(n) => Some(*n),
        PirExpr::Unary {
            op: UnaryOp::Neg,
            expr,
            ..
        } => match expr.as_ref() {
            PirExpr::Int(n) => n.checked_neg(),
            _ => None,
        },
        _ => None,
    }
}

fn const_float(expr: &PirExpr) -> Option<f64> {
    match expr {
        PirExpr::Float(f) if f.is_finite() => Some(*f),
        PirExpr::Unary {
            op: UnaryOp::Neg,
            expr,
            ..
        } => match expr.as_ref() {
            PirExpr::Float(f) if f.is_finite() => Some(-*f),
            _ => None,
        },
        _ => None,
    }
}

fn classify(items: &[(bool, PirExpr)]) -> Option<ConstTable> {
    if items.len() < MIN_CONST_TABLE_LEN || items.iter().any(|(spread, _)| *spread) {
        return None;
    }
    if let Some(ints) = items
        .iter()
        .map(|(_, expr)| const_int(expr))
        .collect::<Option<Vec<i64>>>()
    {
        if let Some(bytes) = ints
            .iter()
            .map(|&n| i8::try_from(n).ok())
            .collect::<Option<Vec<i8>>>()
        {
            return Some(ConstTable::I8(bytes));
        }
        return Some(ConstTable::I64(ints));
    }
    let floats = items
        .iter()
        .map(|(_, expr)| const_float(expr))
        .collect::<Option<Vec<f64>>>()?;
    Some(ConstTable::F64(floats))
}

fn write_chunked<T>(out: &mut String, items: &[T], mut fmt_item: impl FnMut(&mut String, &T)) {
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push_str(if idx % 16 == 0 { ",\n    " } else { ", " });
        }
        fmt_item(out, item);
    }
}

fn emit_table_decls(hoisted: &mut String, id: &str, table: &ConstTable) {
    match table {
        ConstTable::I8(vals) => {
            let n = vals.len();
            let _ = write!(
                hoisted,
                "static const int8_t _prpl_ro_i8_{id}[{n}] = {{\n    "
            );
            write_chunked(hoisted, vals, |s, v| {
                let _ = write!(s, "{v}");
            });
            let _ = writeln!(
                hoisted,
                "\n}};\nstatic prpl_vlist_t _prpl_ro_list_{id} = {{ .signed_bytes = (int8_t *)_prpl_ro_i8_{id}, .shared = true, .len = {n}, .cap = {n} }};"
            );
        }
        ConstTable::I64(vals) => {
            let n = vals.len();
            let _ = write!(
                hoisted,
                "static const struct {{ int64_t len; int64_t capacity; int64_t values[{n}]; }} _prpl_ro_i64_{id} = {{ {n}, {n}, {{\n    "
            );
            write_chunked(hoisted, vals, |s, &v| {
                if v == i64::MIN {
                    s.push_str("INT64_MIN");
                } else {
                    let _ = write!(s, "{v}LL");
                }
            });
            let _ = writeln!(
                hoisted,
                "\n}} }};\nstatic prpl_vlist_t _prpl_ro_list_{id} = {{ .shared = true, .integers = (prpl_int_buffer *)&_prpl_ro_i64_{id}, .len = {n}, .cap = {n} }};"
            );
        }
        ConstTable::F64(vals) => {
            let n = vals.len();
            let _ = write!(
                hoisted,
                "static const double _prpl_ro_f64_{id}[{n}] = {{\n    "
            );
            write_chunked(hoisted, vals, |s, &v| {
                let _ = write!(s, "{v:?}");
            });
            let _ = writeln!(
                hoisted,
                "\n}};\nstatic prpl_vlist_t _prpl_ro_list_{id} = {{ .numbers = (double *)_prpl_ro_f64_{id}, .shared = true, .len = {n}, .cap = {n} }};"
            );
        }
    }
}

/// Emit a constant numeric list literal as a `static const` `.rodata` table when eligible.
pub(super) fn try_emit(
    emitter: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    items: &[(bool, PirExpr)],
) -> Option<String> {
    let table = classify(items)?;
    let id = emitter.next_const_table_id();
    emit_table_decls(&mut emitter.hoisted_lambdas, &id, &table);
    let lv = emitter.fresh("lst");
    let _ = writeln!(
        out,
        "{pad}prpl_val_t {lv} = {{.tag = PV_LIST, .as.list = &_prpl_ro_list_{id}}};"
    );
    Some(lv)
}

#[cfg(test)]
mod tests {
    use crate::emit_c11;

    fn emit_src(src: &str) -> String {
        let parsed = prpl_syntax::parse(src, "const_table.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "const_table.prpl");
        assert!(checked.diags.is_empty(), "{:?}", checked.diags);
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        emit_c11(&pir, None).expect("emit_c11")
    }

    fn main_body(c: &str) -> &str {
        c.split("int main(").nth(1).expect("main body")
    }

    #[test]
    fn const_numeric_tables_emit_static_const_rodata_without_push_loops() {
        let i8_c = emit_src("let w: i8[] = [-128, -93, 18, 89, 78, 127]\nprint(w[0], w[5])");
        assert!(i8_c.contains("static const int8_t _prpl_ro_i8_"));
        assert!(i8_c.contains(".signed_bytes = (int8_t *)_prpl_ro_i8_"));
        assert!(i8_c.contains("-128, -93, 18, 89, 78, 127"));
        assert!(!main_body(&i8_c).contains("pv_list_push_mut"));

        let i64_c = emit_src("let big = [128, -2000, 300000, -9223372036854775807]\nprint(big[2])");
        assert!(i64_c.contains("_prpl_ro_i64_"));
        assert!(i64_c.contains(".integers = (prpl_int_buffer *)&_prpl_ro_i64_"));
        assert!(i64_c.contains("128LL, -2000LL, 300000LL, -9223372036854775807LL"));
        assert!(!main_body(&i64_c).contains("pv_list_push_mut"));

        let f64_c = emit_src("let flt = [1.5, -2.25, 3.0, 4.75]\nprint(flt[1])");
        assert!(f64_c.contains("static const double _prpl_ro_f64_"));
        assert!(f64_c.contains(".numbers = (double *)_prpl_ro_f64_"));
        assert!(f64_c.contains("1.5, -2.25, 3.0, 4.75"));
        assert!(!main_body(&f64_c).contains("pv_list_push_mut"));
    }

    #[test]
    fn small_dynamic_and_spread_lists_fall_back_to_push_loops() {
        let small_c = emit_src("let s = [1, 2, 3]\nprint(s[0])");
        assert!(!small_c.contains("_prpl_ro_i8_"));
        assert!(main_body(&small_c).contains("pv_list_push_mut"));

        let dyn_c = emit_src("let x = 5\nlet dyn = [1, 2, 3, x]\nprint(dyn[3])");
        assert!(!dyn_c.contains("_prpl_ro_i8_"));
        assert!(main_body(&dyn_c).contains("pv_list_push_mut"));

        let spread_c = emit_src("let a = [1, 2]\nlet b = [...a, 3, 4, 5]\nprint(b[0])");
        assert!(!spread_c.contains("_prpl_ro_i8_"));
        assert!(main_body(&spread_c).contains("pv_list_spread_mut"));
    }

    #[test]
    fn classify_and_emit_handle_spreads_non_finite_floats_and_i64_min() {
        use super::{ConstTable, UnaryOp, classify, emit_table_decls};
        use prpl_pir::PirExpr;

        // Spread of constant ints must be rejected (catches any->false and any->all).
        let spread_const = vec![
            (true, PirExpr::Int(1)),
            (false, PirExpr::Int(2)),
            (false, PirExpr::Int(3)),
            (false, PirExpr::Int(4)),
        ];
        assert!(classify(&spread_const).is_none());

        // Non-finite floats (direct and negated) must be rejected.
        let inf_list = vec![
            (false, PirExpr::Float(1.0)),
            (false, PirExpr::Float(f64::INFINITY)),
            (false, PirExpr::Float(2.0)),
            (false, PirExpr::Float(3.0)),
        ];
        assert!(classify(&inf_list).is_none());
        let neg_nan_list = vec![
            (false, PirExpr::Float(1.0)),
            (
                false,
                PirExpr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(PirExpr::Float(f64::NAN)),
                    line: 1,
                },
            ),
            (false, PirExpr::Float(2.0)),
            (false, PirExpr::Float(3.0)),
        ];
        assert!(classify(&neg_nan_list).is_none());

        // i64::MIN formats as INT64_MIN while normal i64 formats with LL suffix.
        let mut buf = String::new();
        emit_table_decls(
            &mut buf,
            "min0",
            &ConstTable::I64(vec![i64::MIN, 42, -7, 99]),
        );
        assert!(buf.contains("INT64_MIN, 42LL, -7LL, 99LL"));

        // Tables >16 elements wrap onto a new indented line at index 16.
        let mut wrapped = String::new();
        emit_table_decls(&mut wrapped, "wrap0", &ConstTable::I8(vec![7i8; 17]));
        assert!(wrapped.contains("7,\n    7"));

        // Function-prefixed const table IDs are used inside sharded functions.
        let mut sharded_src = String::new();
        for i in 0..64 {
            let _ = std::fmt::Write::write_fmt(
                &mut sharded_src,
                format_args!(
                    "fn f_{i}(k: int, s: text): text {{ let t = [1, 2, 3, 4]\n return s + text(t[k] + {i}) }}\n"
                ),
            );
        }
        sharded_src.push_str("print(f_0(0, `v`))\n");
        let parsed = prpl_syntax::parse(&sharded_src, "sharded_const.prpl");
        let checked = prpl_check::check_program(&parsed.program, "sharded_const.prpl");
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        let units = crate::emit_native_units(&pir).expect("emit_native_units");
        assert!(
            units
                .functions
                .iter()
                .any(|(_, body)| body.contains("_prpl_ro_i8_f_0_0")),
            "sharded function must prefix const table symbol with function name"
        );
    }

    #[test]
    fn const_numeric_table_executes_reads_and_cow_mutation_cleanly() {
        let mut vals = Vec::with_capacity(20);
        for i in 0..20 {
            vals.push(((i * 7) % 100 - 50).to_string());
        }
        let src = format!(
            "let w: i8[] = [{}]\nlet mut m = [10, 20, 30, 40]\nm[1] = 99\nprint(w[0], w[19], m[0], m[1], m[3])",
            vals.join(", ")
        );
        let c_src = emit_src(&src);
        assert!(c_src.contains("static const int8_t _prpl_ro_i8_"));
        assert!(c_src.contains(",\n    "), "tables >16 elems wrap lines");
        let dir = tempfile::tempdir().expect("tempdir");
        let bin = dir.path().join("const_table_bin");
        crate::compile_c11_with_options(
            &c_src,
            &bin,
            &crate::BuildOptions {
                sanitize: true,
                opt_level: 1,
                ..crate::BuildOptions::default()
            },
        )
        .expect("compile const_table_bin");
        let out = std::process::Command::new(&bin).output().expect("run");
        assert!(
            out.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "-50 -17 10 99 40"
        );
    }
}
