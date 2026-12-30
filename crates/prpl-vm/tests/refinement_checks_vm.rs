//! Unit & integration tests for VM non-coercing `check(...)` contract enforcement
//! across let, call, return, record, list, array, optional, union, lambda, yield,
//! generics, indexed records, and mutation boundaries — plus redundancy elision proof.

use prpl_syntax::parse;
use prpl_vm::{VmConfig, VmOutcome, run_program};

fn run_lines(lines: &[&str]) -> VmOutcome {
    let src = lines.join("\n");
    let parsed = parse(&src, "vm_check.prpl");
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    run_program(&parsed.program, &VmConfig::default())
}

const REJECTION_HEADER: &[&str] = &[
    "use `std/regex`",
    "type LowerName = text(3, 20) check(v => regex.is_match(`^[a-z]+$`, v), `lowercase only`)",
    "type Account = { name: LowerName, opt?: LowerName }",
    "type Window = { start: int(0, 23), finish: int(1, 24) } check(w => w.start < w.finish, `start must precede finish`)",
    "type NameOrInt = LowerName | int",
    "type Mat = LowerName[2]",
    "type OpenRec = { fixed: LowerName, [k: text]: LowerName }",
    "type Tag = { kind: `ok`, byte: u8 } check(t => t.byte > 0, `pos`)",
    "type Wrap<T> = { item: T }",
    "fn take(x: LowerName): text { return x }",
    "fn make(raw: text): LowerName { return raw }",
    "fn make_win(a: int, b: int): Window { return { start: a, finish: b } }",
    "fn take_opt(x?: LowerName): text { return x or `none` }",
    "fn take_rest(...xs: LowerName): int { return xs.len }",
];

fn assert_rejected_f005(cases: &[(&str, &str)]) {
    for (body, expected_msg) in cases {
        let mut lines: Vec<&str> = REJECTION_HEADER.to_vec();
        lines.push(body);
        let out = run_lines(&lines);
        let fault = out
            .fault
            .as_ref()
            .unwrap_or_else(|| panic!("expected F005 fault for `{body}`"));
        assert_eq!(fault.code, "F005", "wrong fault code for `{body}`");
        assert!(
            fault
                .message
                .to_lowercase()
                .contains(&expected_msg.to_lowercase()),
            "expected `{expected_msg}` in `{}` for `{body}`",
            fault.message
        );
    }
}

#[test]
fn vm_enforces_named_text_and_record_checks_across_all_boundaries() {
    let ok = run_lines(&[
        "use `std/regex`",
        "type LowerName = text(3, 20) check(v => regex.is_match(`^[a-z]+$`, v), `lowercase only`)",
        "type Account = { name: LowerName, seats: int(1, 100) }",
        "type Window = { start: int(0, 23), finish: int(1, 24) } check(w => w.start < w.finish, `start must precede finish`)",
        "type NameOrInt = LowerName | int",
        "fn get_name(x: LowerName): text { return x }",
        "fn make_name(raw: text): LowerName { return raw }",
        "fn produce(a: int, b: int): Window { return { start: a, finish: b } }",
        "fn id_win(w: Window): Window { return w }",
        "let raw = `good`",
        "let n: LowerName = raw",
        "let copy: LowerName = n",
        "let acc: Account = { name: copy, seats: 10 }",
        "let mut m: LowerName = `good`",
        "m = `alpha`",
        "let mut ma: Account = { name: `good`, seats: 1 }",
        "ma.name = `beta`",
        "let mut xs: LowerName[] = [`good`]",
        "xs[0] = `gamma`",
        "let opt1: LowerName? = null",
        "let opt2: LowerName? = `good`",
        "let u1: NameOrInt = 42",
        "let u2: NameOrInt = `good`",
        "let lam = (x: LowerName) => { let y: LowerName = x\n return y }",
        "let w = id_win(produce(9, 17))",
        "let mut mw: Window = { start: 9, finish: 17 }",
        "mw.start = 10",
        "print(`{get_name(raw)} {make_name(raw)} {acc.name} {m} {ma.name} {xs[0]} {opt1 is null} {opt2} {u1} {u2} {lam(raw)} {w.finish - w.start} {mw.finish - mw.start}`)",
    ]);
    assert!(ok.fault.is_none(), "unexpected fault: {:?}", ok.fault);
    assert_eq!(
        ok.stdout.trim(),
        "good good good alpha beta gamma true good 42 good good 8 7"
    );
}

#[test]
fn vm_elides_redundant_predicate_calls_on_immutable_validated_values() {
    let out = run_lines(&[
        "fn is_even(v: int): bool { return v % 2 == 0 }",
        "fn is_even2(v: int): bool { return v % 2 == 0 }",
        "type Even = int check(v => is_even(v), `even`)",
        "type Even2 = int check(v => is_even2(v), `even2`)",
        "type Boxed = { v: Even, tag: int }",
        "type TwoEvens = { a: Even, b: Even }",
        "fn make_even(x: int): Even { return x }",
        "fn make_even2(x: int): Even2 { return x }",
        "fn take_even(x: Even): int { let copy: Even = x\n return copy }",
        "let raw = 4",
        "let e1: Even = raw",
        "let e2: Even = e1",
        "let b1: Boxed = { v: e1, tag: 1 }",
        "let e3: Even = make_even(6)",
        "let e4: Even = make_even2(8)",
        "let mut m: Even = raw",
        "let e5: Even = m",
        "let b2: Boxed = { ...b1, v: e1 }",
        "let t2: TwoEvens = { a: e1, b: raw }",
        "let lam = (x: Even) => { let c: Even = x\n return c }",
        "let lv = lam(2)",
        "let tv = take_even(2)",
        "let mut sh = 0",
        "if true { let e1: int = 10\n let inner: Even = e1\n sh = inner }",
        "print(`{e2} {b1.v} {e3} {e4} {e5} {b2.v} {t2.a} {lv} {tv} {sh}`)",
    ]);
    assert!(out.fault.is_none(), "{:?}", out.fault);
    assert_eq!(out.stdout.trim(), "4 4 6 8 4 4 4 2 2 10");
    assert_eq!(out.fn_stats.get("is_even").map_or(0, |(c, _)| *c), 11);
}

#[test]
fn vm_rejects_invalid_values_with_f005_at_each_boundary() {
    assert_rejected_f005(&[
        ("let raw = `BAD!`\nlet n: LowerName = raw", "lowercase only"),
        ("let raw = `ab`\nlet n: LowerName = raw", "3 to 20"),
        ("let raw = `BAD!`\ntake(raw)", "lowercase only"),
        ("let raw = `BAD!`\nmake(raw)", "lowercase only"),
        (
            "let raw = `BAD!`\nlet a: Account = { name: raw }",
            "lowercase only",
        ),
        (
            "let raw = `BAD!`\nlet mut n: LowerName = `good`\nn = raw",
            "lowercase only",
        ),
        (
            "let raw = `BAD!`\nlet mut a: Account = { name: `good` }\na.name = raw",
            "lowercase only",
        ),
        (
            "let raw = `BAD!`\nlet mut xs: LowerName[] = [`good`]\nxs[0] = raw",
            "lowercase only",
        ),
        (
            "let raw = `BAD!`\nlet o: LowerName? = raw",
            "lowercase only",
        ),
        (
            "let raw = `BAD!`\nlet u: NameOrInt = raw",
            "no matching union member",
        ),
        (
            "let raw = `BAD!`\nlet f = (x: LowerName) => x\nf(raw)",
            "lowercase only",
        ),
        ("let raw = `BAD!`\ntake_opt(raw)", "lowercase only"),
        ("let raw = `BAD!`\ntake_rest(`good`, raw)", "lowercase only"),
        (
            "let a = 17\nlet b = 9\nlet w: Window = { start: a, finish: b }",
            "start must precede finish",
        ),
        ("make_win(17, 9)", "start must precede finish"),
        (
            "let mut w: Window = { start: 9, finish: 17 }\nw.start = 20",
            "start must precede finish",
        ),
        ("let m: Mat = [`good`]", "shape"),
        (
            "let raw = `BAD!`\nlet m: Mat = [`good`, raw]",
            "lowercase only",
        ),
        (
            "let raw = `BAD!`\nlet r: OpenRec = { fixed: `good`, extra: raw }",
            "lowercase only",
        ),
        ("let r = {}\nlet a: Account = r", "missing required field"),
        ("let x = 1\nlet a: Account = x", "expected record"),
        ("let x = 1\nlet xs: LowerName[] = x", "expected list"),
        ("let r = { kind: `no`, byte: 1 }\nlet t: Tag = r", "literal"),
        (
            "let r = { kind: `ok`, byte: 300 }\nlet t: Tag = r",
            "out of range",
        ),
        (
            "let raw = `BAD!`\nlet w: Wrap<LowerName> = { item: raw }",
            "lowercase only",
        ),
        (
            "let raw = `BAD!`\nlet a: Account = { name: `good`, opt: raw }",
            "lowercase only",
        ),
    ]);
}

#[test]
fn vm_enforces_generator_yield_and_generic_value_contracts() {
    let gen_bad = run_lines(&[
        "type Even = int check(v => v % 2 == 0, `must be even`)",
        "fn evens(n: int): yield Even { yield n }",
        "for x in evens(3) { print(x) }",
    ]);
    assert_eq!(gen_bad.fault.as_ref().map(|f| f.code), Some("F005"));

    let gen_ok = run_lines(&[
        "type Even = int check(v => v % 2 == 0, `must be even`)",
        "type Small = int(1, 10)",
        "fn evens(n: int): yield Even { yield n }",
        "fn smalls(n: int): yield Small { yield n }",
        "for x in evens(4) { print(x) }",
        "for y in smalls(5) { print(y) }",
    ]);
    assert!(gen_ok.fault.is_none(), "{:?}", gen_ok.fault);
    assert_eq!(gen_ok.stdout.trim(), "4\n5");

    let extra_ok = run_lines(&[
        "use `std/regex`",
        "enum Color { Red, Blue }",
        "type LowerName = text(3, 20) check(v => regex.is_match(`^[a-z]+$`, v), `lowercase only`)",
        "type OptRec = { req: LowerName, opt?: LowerName, def: LowerName = `good` }",
        "type OpenRec = { fixed: LowerName, [k: text]: LowerName }",
        "type Node = { next?: Node }",
        "type DecRec = { price: decimal, c: Color } check(r => true, `ok`)",
        "type Money<cur: text> = { cents: int(0, _), cur: text } check(m => m.cur == cur, `cur`)",
        "fn take_opt(x?: LowerName): text { return x or `none` }",
        "fn add_money<c: text>(a: Money<c>, b: Money<c>): Money<c> { return { cents: a.cents + b.cents, cur: a.cur } }",
        "let o1: OptRec = { req: `good` }",
        "let o2: OptRec = { req: `good`, opt: null }",
        "let open: OpenRec = { fixed: `good`, extra: `alpha` }",
        "let node: Node = {}",
        "let dr: DecRec = { price: 10d, c: Color.Red }",
        "let _: LowerName = `good`",
        "let _: int(1, 10) = 5",
        "let a: Money<`EUR`> = { cents: 10, cur: `EUR` }",
        "let sum = add_money(a, a)",
        "let cast_ok = `good` as LowerName",
        "let cast_bad = `BAD!` as LowerName",
        "print(`{o1.req} {o2.opt is null} {open.extra} {dr.price} {take_opt()} {sum.cents} {is_err(cast_ok)} {is_err(cast_bad)}`)",
    ]);
    assert!(extra_ok.fault.is_none(), "{:?}", extra_ok.fault);
    assert_eq!(
        extra_ok.stdout.trim(),
        "good true alpha 10 none 20 false true"
    );
}

#[test]
fn vm_enforces_scope_2d_array_and_scalar_negative_controls() {
    let param_rec = run_lines(&[
        "use `std/regex`",
        "type LowerName = text(3, 20) check(v => regex.is_match(`^[a-z]+$`, v), `lowercase only`)",
        "type OptRec = { req: LowerName, opt?: LowerName, def: LowerName = `good` }",
        "type MixedOpen = { id: int, [k: text]: LowerName }",
        "type PosByte = u8 check(v => v > 0, `pos`)",
        "type Cap<limit: int> = { n: int } check(c => c.n <= limit, `over`)",
        "type Ratio<hi: float> = { r: float } check(c => c.r <= hi, `over`)",
        "type Money<cur: text> = { cents: int(0, _), cur: text } check(m => m.cur == cur, `cur`)",
        "enum Color { Red, Blue }",
        "type ColorRec = { c: Color } check(w => true, `ok`)",
        "fn take_opt_rec(r: OptRec): text { return r.req }",
        "fn take_open(r: MixedOpen): int { return r.id }",
        "let r1 = { req: `good` }",
        "let r2 = { id: 7, extra: `alpha` }",
        "let b: PosByte = 5",
        "let c1: Cap<10> = { n: 5 }",
        "let f1: Ratio<1.5> = { r: 1.0 }",
        "let cr: ColorRec = { c: Color.Red }",
        "let j = { cents: 10, cur: `EUR` } as Money<`EUR`>",
        "let s: int(1, 10) = 5",
        "print(`{take_opt_rec(r1)} {take_open(r2)} {b} {c1.n} {f1.r} {s} {is_err(j)}`)",
    ]);
    assert!(param_rec.fault.is_none(), "{:?}", param_rec.fault);
    assert_eq!(param_rec.stdout.trim(), "good 7 5 5 1.0 5 false");

    let scope_and_2d = run_lines(&[
        "use `std/regex`",
        "type LowerName = text(3, 20) check(v => regex.is_match(`^[a-z]+$`, v), `lowercase only`)",
        "type Money<cur: text> = { cents: int(0, _), cur: text } check(m => m.cur == cur, `cur`)",
        "type Grid = LowerName[2, 2]",
        "type GenWrap<T> = { item: T } check(w => true, `ok`)",
        "type TwoFixedOpen = { id: int, label: text, [k: text]: LowerName }",
        "fn use_gen<T>(w: GenWrap<T>): int { return 1 }",
        "fn opt_range(x?: int(1, 10)): int { return x or 0 }",
        "let cur = `OUTER`",
        "let v = `OUTER_V`",
        "let m: Money<`EUR`> = { cents: 10, cur: `EUR` }",
        "let c = `good` as LowerName",
        "let g: Grid = [[`good`, `alpha`], [`beta`, `gamma`]]",
        "let open: TwoFixedOpen = { id: 1, label: `A`, extra: `good` }",
        "let gw = use_gen({ item: 99 })",
        "print(`{cur} {v} {m.cents} {is_err(c)} {g[1][1]} {open.label} {gw} {opt_range(null)}`)",
    ]);
    assert!(scope_and_2d.fault.is_none(), "{:?}", scope_and_2d.fault);
    assert_eq!(
        scope_and_2d.stdout.trim(),
        "OUTER OUTER_V 10 false gamma A 1 0"
    );
}

#[test]
fn vm_rejects_scalar_word_generic_and_2d_array_violations() {
    for (src, code) in [
        (
            "type Money<cur: text> = { cents: int(0, _), cur: text } check(m => m.cur == cur, `cur`)\nlet raw = { cents: 100, cur: `USD` }\nlet m: Money<`EUR`> = raw",
            "F005",
        ),
        (
            "type Even = int check(v => v % 2 == 0, `even`)\ntype R = { a: Even }\nlet raw = { a: null }\nlet r: R = raw",
            "F005",
        ),
        (
            "type DecRec = { price: decimal } check(r => true, `ok`)\nlet raw = { price: 10 }\nlet r: DecRec = raw",
            "F005",
        ),
        (
            "type Boom = int check(v => (1 % v) == 0, `boom`)\nlet x = 0\nlet b: Boom = x",
            "F004",
        ),
        (
            "type Even = int check(v => v % 2 == 0, `must be even`)\nlet mut g: Even = 2\nfn bump(x: int) { g = x }\nbump(3)",
            "F005",
        ),
        (
            "type Pct = float(0.0, 100.0) check(v => v != 50.0, `not fifty`)\nlet x = 150.0\nlet p: Pct = x",
            "F005",
        ),
        (
            "type Pct = float(0.0, 100.0) check(v => v != 50.0, `not fifty`)\nlet x = `nope`\nlet p: Pct = x",
            "F005",
        ),
        (
            "type PosByte = u8 check(v => v > 0, `pos`)\nlet x = 300\nlet b: PosByte = x",
            "F005",
        ),
        (
            "type Cap<limit: int> = { n: int } check(c => c.n <= limit, `over`)\nlet x = { n: 20 }\nlet c: Cap<10> = x",
            "F005",
        ),
        (
            "enum Color { Red, Blue }\ntype ColorRec = { c: Color } check(w => true, `ok`)\nlet x = { c: 1 }\nlet r: ColorRec = x",
            "F005",
        ),
        ("let x = 20\nlet s: int(1, 10) = x", "F005"),
        ("let x = `bad`\nlet s: int(1, 10) = x", "F005"),
        (
            "type Even = int check(v => v % 2 == 0, `even`)\ntype BigEven = int check(v => v > 10, `big`)\nlet a: Even = 4\nlet b: BigEven = a",
            "F005",
        ),
        (
            "use `std/regex`\ntype LowerName = text(3, 20) check(v => regex.is_match(`^[a-z]+$`, v), `lowercase only`)\ntype Grid = LowerName[2, 2]\nlet raw = `BAD!`\nlet g: Grid = [[`good`, raw], [`alpha`, `beta`]]",
            "F005",
        ),
    ] {
        let out = run_lines(&[src]);
        assert_eq!(
            out.fault.as_ref().map(|f| f.code),
            Some(code),
            "failed for {src}"
        );
    }
}
