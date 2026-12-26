//! Fast `kind(lib)` unit tests killing alpha.8.6 unboxed, bounds, and runtime-elision mutants.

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
    let sub = text.slice(s, 0, 1)
    let f1 = float(acc)
    let f2 = sqrt(abs(f1))
    let i1 = int(f2) + abs(-3)
    let t0 = now_ns()
    let len_sum = si2.len + si3.len + si4.len + si5.len + top_i.len + sf2.len + sub.len
    if ok_i && ok_f && t0 >= 0 { return helper(i1 + nth_i + p1 + p2 + p3 + p4 + len_sum) }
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
    assert!(with_sort.contains("prpl_sort_radix") && with_search.contains("prpl_sort_radix"));
    let c = emit_src(unboxed_src());
    for sym in [
        "prpl_ufn_unboxed_all",
        "int64_t * restrict prpl_ud_a",
        "int64_t * restrict prpl_ud_b",
        "prpl_ud_a[prpl_uv_i]",
        "prpl_ud_a[prpl_uv_j]",
        "prpl_ud_b[prpl_uv_k]",
        "UINT64_C(2)",
        "prpl_usort_radix_i64",
        "prpl_usort_radix_f64",
        "prpl_usort_radix_parallel_i64",
        "prpl_usort_unstable_i64",
        "prpl_usort_stable_i64",
        "prpl_usort_argsort_i64",
        "prpl_usort_nth_i64",
        "prpl_usort_topk_i64",
        "prpl_usort_is_sorted_i64",
        "prpl_usort_is_sorted_f64",
        "prpl_usearch_binary_i64",
        "prpl_usearch_lower_bound_i64",
        "prpl_usearch_upper_bound_i64",
        "prpl_usearch_interp_i64",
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
