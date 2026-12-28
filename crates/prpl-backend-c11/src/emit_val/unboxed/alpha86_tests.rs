//! Check unboxed C11 calls, bounds and runtime selection on typed PRPL input.

use super::{PirExpr, Ty, UTy, algo};
use std::collections::BTreeMap;

fn unboxed_src() -> &'static str {
    r"
use `std/sort`
use `std/search`
use `std/text`

fn helper(x: int): int { return x + 1 }

fn unboxed_all(n: int, xi: int[], xf: float[], s: text): int {
    let mut acc = 0
    let a = fill(4, 0)
    let b = fill(n, 0)
    for i in 0..4 { acc = acc + a[i] + (i % 2) }
    for j in 0..=3 { acc = acc + a[j] }
    for k in 0..n { acc = acc + b[k] }
    let si1 = sort.radix(xi)
    let si2 = sort.radix_parallel(xi)
    let si3 = sort.unstable(xi)
    let si4 = sort.stable(xi)
    let si5 = sort.argsort(xi)
    let nth_i = sort.nth(xi, 0)
    let top_i = sort.topk(xi, 1)
    let ok_i = sort.is_sorted(si1)
    let sf1 = sort.radix(xf)
    let sf2 = sort.radix_parallel(xf)
    let ok_f = sort.is_sorted(sf1)
    let p1 = search.binary(si1, 1)
    let p2 = search.lower_bound(si1, 1)
    let p3 = search.upper_bound(si1, 1)
    let p4 = search.interp(si1, 1)
    let ey = search.eytzinger_build(si1)
    let bt = search.btree_build(si1)
    let p5 = search.eytzinger(ey, 1)
    let p6 = search.btree(bt, 1)
    let sub = text.slice(s, 0, 1)
    let f1 = float(acc)
    let f2 = sqrt(abs(f1))
    let i1 = int(f2) + abs(-3)
    let t0 = now_ns()
    let len_sum = si2.len + si3.len + si4.len + si5.len + top_i.len + sf2.len + sub.len
    if ok_i && ok_f && t0 >= 0 { return helper(i1 + nth_i + p1 + p2 + p3 + p4 + p5 + p6 + len_sum) }
    return 0
}

print(unboxed_all(2, [2, 1], [2.0, 1.0], `ab`))
"
}

fn emit_src(src: &str) -> String {
    let parsed = prpl_syntax::parse(src, "mut_lib.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "mut_lib.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = prpl_pir::lower_program(&parsed.program, &checked);
    crate::emit_c11(&pir, None).expect("emit_c11")
}

#[test]
fn alpha86_unboxed_emit_and_data_runtime_kill_mutants() {
    let bare = emit_src("fn main() {\n  let xs = [1, 2]\n  print(xs)\n}\n");
    let with_loop =
        emit_src("fn main() {\n  let xs = [1, 2]\n  for i in 0..2 { print(xs, i) }\n}\n");
    let with_as =
        emit_src("fn main() {\n  let xs = [1, 2]\n  let s = 1 as text\n  print(xs, s)\n}\n");
    let with_sort = emit_src("use `std/sort`\nfn main() { print(sort.radix([2, 1])) }\n");
    let with_search = emit_src("use `std/search`\nfn main() { print(search.binary([1, 2], 2)) }\n");
    assert!(!bare.contains("prpl_board_") && !bare.contains("prpl_sort_radix"));
    assert!(with_loop.contains("prpl_board_") && with_as.contains("prpl_board_"));
    assert!(with_search.contains("static inline int64_t prpl_usearch_lower_bound_i64("));
    assert!(with_sort.contains("prpl_sort_radix") && with_search.contains("prpl_sort_radix"));
    let source = emit_src(unboxed_src());
    // Definitions in the shared runtime do not establish that the function calls them.
    let (_, body) = source
        .split_once("int64_t * restrict prpl_ud_a")
        .expect("unboxed locals");
    let (c, _) = body.split_once("\n}").expect("end of unboxed function");
    for sym in [
        "prpl_uv_a.data = prpl_ud_a;",
        "int64_t * restrict prpl_ud_b",
        "prpl_uv_b.data = prpl_ud_b;",
        "prpl_ud_a[prpl_uv_i]",
        "prpl_ud_a[prpl_uv_j]",
        "prpl_ud_b[prpl_uv_k]",
        "UINT64_C(2)",
        "prpl_usort_radix_i64(prpl_uv_xi)",
        "prpl_usort_radix_f64(prpl_uv_xf)",
        "prpl_usort_radix_parallel_i64(prpl_uv_xi)",
        "prpl_usort_unstable_i64",
        "prpl_usort_stable_i64",
        "prpl_usort_argsort_i64",
        "prpl_usort_nth_i64",
        "prpl_usort_topk_i64",
        "prpl_usort_is_sorted_i64(prpl_uv_si1)",
        "prpl_usort_is_sorted_f64(prpl_uv_sf1)",
        "prpl_usearch_binary_i64",
        "prpl_usearch_lower_bound_i64",
        "prpl_usearch_upper_bound_i64",
        "prpl_usearch_interp_i64",
        "prpl_usearch_eytzinger_build_i64",
        "prpl_usearch_eytzinger_i64",
        "prpl_usearch_btree_build_i64",
        "prpl_usearch_btree_i64",
        "prpl_utext_slice",
        "sqrt(",
        "fabs(",
        "llabs(",
    ] {
        assert!(c.contains(sym), "missing {sym}");
    }
    let unit_src = "fn alloc_only(n: int): int {\n  let a = fill(4, 0)\n  return a[0] + n\n}\nfn main() { print(alloc_only(1)) }\n";
    let parsed = prpl_syntax::parse(unit_src, "unit_mut.prpl");
    let checked = prpl_check::check_program(&parsed.program, "unit_mut.prpl");
    let pir = prpl_pir::lower_program(&parsed.program, &checked);
    let units = crate::emit_val::units::emit_units(&pir).expect("emit_units");
    assert!(
        units.functions.is_empty(),
        "allocating fn without mut params must not be emitted as standalone unit"
    );
}

#[test]
fn typed_methods_reject_invalid_specializations_without_allocating() {
    let env = BTreeMap::from([("s".to_owned(), UTy::Text)]);
    for (module, method) in [
        ("text", "slice"),
        ("sort", "radix"),
        ("sort", "is_sorted"),
        ("sort", "topk"),
        ("search", "binary"),
    ] {
        let receiver = PirExpr::Var(module.into(), Ty::Int);
        let args = [PirExpr::Var("s".into(), Ty::Text)];
        let mut allocates = false;
        let ty = algo::check_method_call(
            &receiver,
            method,
            &args,
            &env,
            &BTreeMap::new(),
            &mut allocates,
        );
        assert_eq!((ty, allocates), (None, false), "{module}.{method}");
    }
}

#[test]
fn bridge_converts_each_argument_from_its_own_value() {
    for (ty, conversion) in [
        (UTy::Int, "pv_unbox_i64(input)"),
        (UTy::Float, "pv_unbox_f64(input)"),
        (UTy::Bool, "pv_unbox_bool(input)"),
        (UTy::Text, "pv_unbox_text(input)"),
        (UTy::IntList, "prpl_uvec_i64_from_pv(input)"),
        (UTy::FloatList, "prpl_uvec_f64_from_pv(input)"),
        (UTy::BoolList, "prpl_uvec_bool_from_pv(input)"),
        (UTy::TextList, "prpl_uvec_text_from_pv(input)"),
    ] {
        assert!(ty.unbox_argument("input").contains(conversion), "{ty:?}");
    }
}

#[test]
fn scalar_operations_keep_the_argument_type_and_conversion() {
    let bounds = BTreeMap::new();
    for (name, ty, expected, code) in [
        ("len", UTy::Text, UTy::Int, "prpl_utf8_len"),
        ("len", UTy::IntList, UTy::Int, ".len"),
        ("int", UTy::Float, UTy::Int, "(int64_t)"),
        ("float", UTy::Int, UTy::Float, "(double)"),
        ("sqrt", UTy::Float, UTy::Float, "sqrt("),
        ("abs", UTy::Float, UTy::Float, "fabs("),
        ("abs", UTy::Int, UTy::Int, "llabs("),
    ] {
        let input = match ty {
            UTy::Text => Ty::Text,
            UTy::IntList => Ty::List(Box::new(Ty::Int)),
            UTy::Float => Ty::Float,
            _ => Ty::Int,
        };
        let args = [PirExpr::Var("v".into(), input)];
        let values = [("v".into(), ty)];
        let (expr, result) = algo::emit_builtin_call(name, &args, &values, &bounds, 7).unwrap();
        assert_eq!(result, expected);
        assert!(
            expr.contains(code) && expr.contains('v'),
            "{name}({ty:?}) -> {expr}"
        );
    }
    let (clock, ty) = algo::emit_builtin_call("now_ns", &[], &[], &bounds, 7).unwrap();
    assert_eq!((clock.as_str(), ty), ("pv_monotonic_now_ns()", UTy::Int));
    let args = [PirExpr::Int(3), PirExpr::Float(1.0)];
    let values = [("3".into(), UTy::Int), ("1.0".into(), UTy::Float)];
    let (expr, ty) = algo::emit_builtin_call("fill", &args, &values, &bounds, 7).unwrap();
    assert_eq!(ty, UTy::FloatList);
    assert_eq!(expr, "prpl_uvec_f64_fill(3, 1.0)");
}

#[test]
fn list_length_text_length_and_record_fields_are_distinct() {
    let env = BTreeMap::from([("s".to_owned(), UTy::Text)]);
    let field = |name: &str| PirExpr::Field {
        base: "s".into(),
        record_name: String::new(),
        field: name.into(),
        ty: Ty::Int,
    };
    assert_eq!(algo::emit_leaf_expr(&field("size"), &env), None);
    let (length, ty) = algo::emit_leaf_expr(&field("len"), &env).unwrap();
    assert_eq!(ty, UTy::Int);
    assert!(length.contains("prpl_utf8_len") && length.contains("prpl_uv_s"));
    let list = PirExpr::ListLen("xs".into());
    assert_eq!(
        algo::emit_leaf_expr(&list, &env),
        Some(("prpl_uv_xs.len".into(), UTy::Int))
    );
    let literal = PirExpr::Text("abc".into());
    let (text, ty) = algo::emit_leaf_expr(&literal, &env).unwrap();
    assert_eq!(ty, UTy::Text);
    assert!(text.contains("\"abc\", 3"));
}

#[test]
fn unsigned_division_requires_a_nonnegative_dividend_and_positive_divisor() {
    for (left, right, fast) in [
        (0, 2, true),
        (7, 2, true),
        (-1, 2, false),
        (1, 0, false),
        (1, -2, false),
    ] {
        let args = [PirExpr::Int(left), PirExpr::Int(right)];
        let values = [(left.to_string(), UTy::Int), (right.to_string(), UTy::Int)];
        let (expr, ty) =
            algo::emit_builtin_call("div", &args, &values, &BTreeMap::new(), 7).unwrap();
        assert_eq!(ty, UTy::Int);
        if fast {
            assert!(expr.contains(" / UINT64_C(2)"), "{expr}");
        } else {
            assert_eq!(expr, format!("prpl_div_i64({left}, {right}, 7)"));
        }
    }
}

// A text argument alone prevents splitting even when the body needs no text runtime.
#[test]
fn separate_unit_requires_an_independent_signature() {
    let source = r"
fn plain(n: int): int { return n }
fn with_label(label: text, n: int): int { return n }
fn main() { print(plain(1), with_label(`a`, 2)) }
";
    let parsed = prpl_syntax::parse(source, "signature.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "signature.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = prpl_pir::lower_program(&parsed.program, &checked);
    let units = crate::emit_val::units::emit_units(&pir).expect("emit units");
    let names: Vec<_> = units.functions.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"plain"));
    assert!(!names.contains(&"with_label"));
}

#[test]
fn empty_range_cannot_prove_an_index_in_bounds() {
    let c = emit_src(
        r"
fn read_first(n: int): int {
    let a = fill(4, n)
    let mut acc = 0
    for empty in 1..1 { acc = acc + a[empty] }
    for single in 1..=1 { acc = acc + a[single] }
    return acc
}
print(read_first(3))
",
    );
    assert!(c.contains("prpl_ud_a[prpl_uv_single]"));
    assert!(
        c.lines()
            .any(|line| line.contains("prpl_uvec_i64_at(") && line.contains("prpl_uv_empty"))
    );
}

#[test]
fn check_method_call_returns_none_when_argument_cannot_unbox() {
    let recv = PirExpr::Var("text".to_owned(), prpl_check::Ty::Unknown);
    let mut allocs = false;
    assert_eq!(
        algo::check_method_call(
            &recv,
            "byte_len",
            &[PirExpr::Null],
            &BTreeMap::new(),
            &BTreeMap::new(),
            &mut allocs,
        ),
        None
    );
}

#[test]
fn compound_updates_keep_overflow_and_unknown_index_checks() {
    let c = emit_src(
        r"
fn counter(j: int): int {
    let mut xs = fill(8, 0)
    for i in 0..8 { xs[i] += i }
    xs[j] -= 1
    return xs[0]
}
fn main() { print(counter(0)) }",
    );
    assert!(c.contains("prpl_ud_xs[prpl_uv_i] = prpl_add_i64("));
    assert!(c.contains("pv_resolve_idx(prpl_uv_j, prpl_uv_xs.len,"));
    assert!(c.contains("prpl_ud_xs[at] = prpl_sub_i64("));
}

#[test]
fn float_updates_keep_fractional_values_and_resolve_constant_subscripts_once() {
    let c = emit_src(
        r"
fn counter(j: int): float {
    let mut xs = fill(8, 0.25)
    for i in 0..8 { xs[i] += 0.5 }
    xs[3] -= 0.25
    return xs[j]
}
fn main() { print(counter(3)) }",
    );
    assert!(c.contains("prpl_uv_xs.data[prpl_uv_i] += 0.5;"));
    assert_eq!(
        c.matches("pv_resolve_idx(INT64_C(3), prpl_uv_xs.len,")
            .count(),
        1
    );
    assert!(c.contains("prpl_uv_xs.data[at] -= 0.25;"));
}
