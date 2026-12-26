//! Mutation-killing unit tests for `std/sort`, `std/search`, and scientific dispatch in `prpl-vm`.

use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};

fn run_ok(src: &str) -> String {
    let parsed = parse(src, "vm_algo.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(out.exit_code, 0, "fault={:?}", out.fault);
    out.stdout
}

fn run_fault(src: &str) {
    let parsed = parse(src, "vm_algo_err.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_ne!(
        out.exit_code, 0,
        "expected VM fault, stdout={:?}",
        out.stdout
    );
}

#[test]
fn vm_sort_and_search_cover_int_float_text_and_mixed_lists() {
    let src = r"
use `std/sort`
use `std/search`

let xi = [50, 10, 40, 20, 30]
assert(sort.radix(xi) == [10, 20, 30, 40, 50], `radix int`)
assert(sort.radix_parallel(xi) == [10, 20, 30, 40, 50], `radix_parallel int`)
assert(sort.unstable(xi) == [10, 20, 30, 40, 50], `unstable int`)
assert(sort.stable(xi) == [10, 20, 30, 40, 50], `stable int`)
assert(sort.argsort(xi) == [1, 3, 4, 2, 0], `argsort int`)
assert(sort.nth(xi, 2) == 30, `nth int`)
assert(sort.topk(xi, 2) == [50, 40], `topk int`)
assert(sort.is_sorted([1, 2, 3]), `sorted int`)
assert(!sort.is_sorted(xi), `unsorted int`)

let xf = [3.5, 1.5, 2.5]
let xf_sorted = sort.radix(xf)
assert(xf_sorted == [1.5, 2.5, 3.5], `radix float`)
assert(sort.is_sorted(xf_sorted), `compact float list`)
assert(sort.radix_parallel(xf) == [1.5, 2.5, 3.5], `radix_parallel float`)
assert(sort.unstable(xf) == [1.5, 2.5, 3.5], `unstable float`)
assert(sort.stable(xf) == [1.5, 2.5, 3.5], `stable float`)
assert(sort.argsort(xf) == [1, 2, 0], `argsort float`)
assert(sort.nth(xf, 1) == 2.5, `nth float`)
assert(sort.topk(xf, 2) == [3.5, 2.5], `topk float`)
assert(sort.is_sorted([1.0, 2.0]), `sorted float`)

let xm = [3, 1.5, 2]
assert(sort.radix(xm) == [1.5, 2.0, 3.0], `mixed int+float`)

let xt = [`c`, `a`, `b`]
assert(sort.unstable(xt) == [`a`, `b`, `c`], `unstable text`)
assert(sort.stable(xt) == [`a`, `b`, `c`], `stable text`)
assert(sort.argsort(xt) == [1, 2, 0], `argsort text`)
assert(sort.is_sorted([`a`, `b`, `c`]), `sorted text`)
assert(!sort.is_sorted(xt), `unsorted text`)

let si = [10, 20, 20, 30, 40]
assert(search.binary(si, 20) == 1, `binary int`)
assert(search.binary(si, 25) == -1, `binary int miss`)
assert(search.lower_bound(si, 20) == 1, `lb int`)
assert(search.lower_bound(si, 25) == 3, `lb int miss`)
assert(search.upper_bound(si, 20) == 3, `ub int`)
assert(search.interp(si, 30) == 3, `interp int`)
let eyt = search.eytzinger_build(si)
assert(search.eytzinger(eyt, 30) >= 0, `eyt`)
let bt = search.btree_build(si)
assert(search.btree(bt, 30) >= 0, `btree`)

let sf = [1.0, 2.0, 2.0, 4.0]
assert(search.binary(sf, 2.0) == 1, `binary float`)
assert(search.binary(sf, 2) == 1, `binary float with int target`)
assert(search.binary(sf, 2.5) == -1, `binary float miss`)
assert(search.lower_bound(sf, 2.0) == 1, `lb float`)
assert(search.lower_bound(sf, 2.5) == 3, `lb float miss`)
assert(search.upper_bound(sf, 2.0) == 3, `ub float`)
assert(search.interp(sf, 4.0) == 3, `interp float`)

let st = [`a`, `b`, `b`, `d`]
assert(search.binary(st, `b`) == 1, `binary text`)
assert(search.lower_bound(st, `b`) == 1, `lb text`)
assert(search.upper_bound(st, `b`) == 3, `ub text`)

assert(sort.radix([]) == [], `empty`)
assert(search.binary([], 1) == -1, `empty search`)
print(`algo_ok`)
";
    assert_eq!(run_ok(src).trim(), "algo_ok");
}

#[test]
fn vm_sort_and_search_error_paths_fault_cleanly() {
    run_fault("use `std/sort`\nlet _ = sort.radix()\n");
    run_fault("use `std/sort`\nlet _ = sort.nth([1, 2], 5)\n");
    run_fault("use `std/sort`\nlet _ = sort.nth([1, 2], `bad`)\n");
    run_fault("use `std/sort`\nlet _ = sort.nth(42, 0)\n");
    run_fault("use `std/sort`\nlet _ = sort.topk([1, 2], -1)\n");
    run_fault("use `std/sort`\nlet _ = sort.radix([`a`, `b`])\n");
    run_fault("use `std/sort`\nlet _ = sort.radix([1, `a`])\n");
    run_fault("use `std/sort`\nlet _ = sort.unstable([`a`, 1])\n");
    run_fault("use `std/sort`\nlet _ = sort.radix([true, false])\n");
    run_fault("use `std/sort`\nlet _ = sort.radix(42)\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger_build()\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger_build([1.5, 2.5])\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger_build([`a`])\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger_build(42)\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger([1, 2], `bad`)\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger(42, 1)\n");
    run_fault("use `std/search`\nlet _ = search.btree_build([`a`])\n");
    run_fault("use `std/search`\nlet _ = search.btree([1, 2], `bad`)\n");
    run_fault("use `std/search`\nlet _ = search.btree(42, 1)\n");
    run_fault("use `std/search`\nlet _ = search.binary()\n");
    run_fault("use `std/search`\nlet _ = search.binary([1, 2])\n");
    run_fault("use `std/search`\nlet _ = search.binary(42, 1)\n");
    run_fault("use `std/search`\nlet _ = search.binary([1, 2], `bad`)\n");
    run_fault("use `std/search`\nlet _ = search.binary([1.0, 2.0], `bad`)\n");
    run_fault("use `std/search`\nlet _ = search.binary([`a`, `b`], 1)\n");
    run_fault("use `std/search`\nlet _ = search.interp([`a`, `b`], `a`)\n");
    run_fault("use `std/fft`\nlet _ = fft.rfft(42)\n");
}

#[test]
fn vm_scientific_module_dispatch_covers_all_arms() {
    let src = r"
use `std/fft`
use `std/stats`
use `std/interpolate`
use `std/sparse`
use `std/spatial`
use `std/ndimage`
use `std/integrate`
use `std/optimize`

fn linear_fn(x: float): float {
    return x
}

let f = fft.rfft([1.0, 0.0, 0.0, 0.0])
assert(f.real.len == 3, `fft`)
let cdf = stats.normal_cdf(0.0)
assert(cdf > 0.49 && cdf < 0.51, `stats inference`)
let y = interpolate.linear([0.0, 1.0], [0.0, 10.0], [0.5])
assert(y[0] == 5.0, `interpolate`)
let sp = sparse.csr(2, 2, [0, 1], [0, 1], [1.0, 2.0])
assert(sp.rows == 2, `sparse`)
let d = spatial.cdist([[0.0, 0.0]], [[3.0, 4.0]])
assert(d[0][0] == 5.0, `spatial`)
let lbl = ndimage.label([[1.0, 0.0], [0.0, 1.0]], 4)
assert(lbl.count == 2, `ndimage`)
let area = integrate.quad(linear_fn, 0.0, 1.0, 0.001, 16)
assert(area.value > 0.49 && area.value < 0.51, `integrate`)
let root = optimize.brentq(linear_fn, -1.0, 1.0, 0.001, 50)
assert(root.root > -0.01 && root.root < 0.01, `optimize`)
print(`sci_ok`)
";
    assert_eq!(run_ok(src).trim(), "sci_ok");
}

#[test]
fn vm_algo_and_validate_kill_remaining_mutants() {
    let dir = std::env::temp_dir().join(format!("prpl_vm_mut_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let json_str_path = dir.join("str.json");
    let json_obj_path = dir.join("obj.json");
    let yaml_str_path = dir.join("str.yaml");
    let floats_path = dir.join("floats.json");
    std::fs::write(&json_str_path, r#""hello""#).unwrap();
    std::fs::write(&json_obj_path, r#"{"a":1}"#).unwrap();
    std::fs::write(&yaml_str_path, r#""hello""#).unwrap();
    std::fs::write(&floats_path, "[3.5, 1.5, 2.5]").unwrap();

    let src = r#"
use `std/sort`
use `std/search`

let fl = read(`floats.json`) as float[] or []
assert(sort.radix(fl) == [1.5, 2.5, 3.5], `FloatList radix`)

let js_s = read(`str.json`) as text or ``
assert(js_s == `hello`, `json string decodes to text`)
let js_o = read(`obj.json`) as text or ``
assert(js_o == `\{"a":1}`, `json object stays raw text`)
let ym_s = read(`str.yaml`) as text or ``
assert(ym_s == `"hello"`, `yaml string stays raw text`)
print(`mut_ok`)
"#;
    let parsed = parse(src, "vm_mut.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let cfg = VmConfig {
        base_dir: dir.clone(),
        ..VmConfig::default()
    };
    let out = run_program(&parsed.program, &cfg);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(out.exit_code, 0, "fault={:?}", out.fault);
    assert_eq!(out.stdout.trim(), "mut_ok");
}
