//! Source-level controls for receiver and loop-carried data flow.
use prpl_check::compliance::check_compliance_with_policy;
use prpl_pkg::ComplianceConfig;

fn check(source: &str, lines: &[usize]) {
    let source = format!("let q = env(`SAMPLE`) or `x`\n{source}");
    let parsed = prpl_syntax::parse(&source, "policy.prpl");
    assert!(parsed.diags.is_empty(), "{source} {:?}", parsed.diags);
    let diagnostics = check_compliance_with_policy(
        &parsed.program,
        &ComplianceConfig::for_level(2),
        2,
        "policy.prpl",
    )
    .1;
    let hits = diagnostics
        .iter()
        .filter(|d| d.code == "E016")
        .map(|d| d.line)
        .collect::<Vec<_>>();
    assert_eq!(hits, lines, "{source}\n{diagnostics:?}");
}

#[test]
fn receivers_arguments_and_values_share_the_source_mask() {
    for expr in [
        "q.upper()",
        "q.upper().trim().lower()",
        "`a{q}`",
        "`ok`.replace(`k`, q)",
        "{ key: q }.key",
        "[q].map(x => x.lower())[0]",
        "true ? q : `x`",
        "(q as text) or `ok`",
        "q |> trim",
    ] {
        check(&format!("db.query({expr})"), &[2]);
    }
    check(
        "fn id(x: text): text { return x }\ndb.query(id(q).trim())",
        &[3],
    );
    check(
        "fn source(): text { return env(`KEY`) or `` }\ndb.query(source().trim())",
        &[3],
    );
    check("let xs = [q]\nxs.map(x => db.query(x.trim()))", &[3]);
    check("q |> db.query", &[2]);
    check("let xs = [`ok`]\nxs.map(q => db.query(q.trim()))", &[]);
    check("db.query_with(`db`, `select $1`, [q.upper()])", &[]);
    check("db.query_with(`db`, q.upper(), [])", &[2]);
}

#[test]
fn a_loop_can_carry_input_across_several_iterations() {
    check(
        "let mut s = ``\nfor i in 0..3 {\n    s += q\n    s += `!`\n}\ndb.query(s)",
        &[7],
    );
    check(
        "let mut a = ``\nlet mut b = ``\nfor i in 0..4 {\n    db.query(b)\n    b = a\n    a = q\n}\ndb.query(b)",
        &[5, 9],
    );
    check(
        "let mut x = ``\nfor i in 0..10 {\n    if i == 2 { x = q.upper() }\n    if i > 5 { db.query(x) }\n}",
        &[5],
    );
    check(
        "let mut x = ``\nfor i in 0..4 {\n    if i == 2 { x = q }\n    if i == 2 { skip }\n    db.query(x)\n    x = ``\n}",
        &[6],
    );
    check(
        "let mut x = ``\nfor i in 0..4 { x = q\n    if i == 2 { stop }\n    x = ``\n}\ndb.query(x)",
        &[7],
    );
    check(
        "let xs = for i in 0..2 { yield q.trim() }\ndb.query(xs[0])",
        &[3],
    );
    check("let mut x = ``\nfor k in [q] { x += k }\ndb.query(x)", &[4]);
}

#[test]
fn empty_loops_and_safe_replacements_do_not_create_false_positives() {
    for loop_code in [
        "for i in 0..0 { v = q }",
        "for false { v = q }",
        "for i in [] { v = q }",
        "for i in 0..3 { let v = q }",
        "for v in [q] { print(v) }",
        "for i in 0..3 { v += q\n    v = `ok`\n}",
    ] {
        check(&format!("let mut v = ``\n{loop_code}\ndb.query(v)"), &[]);
    }
    check("let mut v = q\nv = `safe`\ndb.query(v)", &[]);
    check(
        "let mut v = q\nif true { v = `a` } else { v = `b` }\ndb.query(v)",
        &[],
    );
    check(
        "let mut v = q\nfor i in 0..0 { v = `clean` }\ndb.query(v)",
        &[4],
    );
    check(
        "let mut v = ``\nfor i in 0..1 {\n    db.query(v)\n    v = q\n}",
        &[],
    );
}

#[test]
fn order_and_nested_control_flow_preserve_function_results() {
    check(
        "fn a(): text { return b() }\nfn b(): text { return c() }\nfn c(): text { return env(`K`) or `` }\ndb.query(a())",
        &[5],
    );
    check(
        "fn a(): text {\n    for i in 0..3 { if i > 1 { return env(`K`) or `` } }\n    return ``\n}\ndb.query(a())",
        &[6],
    );
    check(
        "let mut x = ``\nlet mut i = 0\nfor i < 3 {\n    db.query(x)\n    x = q\n    i += 1\n}",
        &[5],
    );
}

#[test]
fn readonly_searches_are_sources_and_only_writes_check_their_path() {
    check("regex.search_file(q, `file`, {})", &[]);
    check("regex.search_files(q, [`file`], {})", &[]);
    check(
        "write(regex.search_file(`x`, `file`, {}).lines[0], q)",
        &[2],
    );
    check(
        "db.query(text(regex.search_files(`x`, [`file`], {}).matches))",
        &[2],
    );
}

#[test]
fn path_sanitizers_work_across_calls_without_clearing_other_sinks() {
    let source = r"fn paths(key: text): text[] {
    let mut files: text[] = []
    for k in [key] {
        let path = fs.safe_path(`logs`, k) or exit `bad key`
        files = files.push(path)
    }
    return files
}
let sources = paths(q)
write(`archive`, sources, `atomic_lines`)
db.query(sources[0])";
    check(source, &[12]);
    check(
        "fn path(k: text): text { return fs.safe_path(`logs`, k) or k }\nwrite(path(q), ``)",
        &[3],
    );
    check(
        "fn path(k: text): text { let x = fs.safe_path(`logs`, k) or return k\n    return x }\nwrite(path(q), ``)",
        &[4],
    );
    check(
        "fn take(k: text): text { return k.upper() }\nwrite(q |> take, ``)",
        &[3],
    );
}

#[test]
fn indirect_and_expression_returns_preserve_masks() {
    check(
        "fn bad(): text {\n    let x = fs.safe_path(`logs`, `x`) or return q\n    return x\n}\ndb.query(bad())",
        &[6],
    );
    check(
        "fn bad(): text {\n    let xs = for i in 0..2 { return q }\n    return ``\n}\ndb.query(bad())",
        &[6],
    );
    check(
        "fn log_it([key]: text[]) { write(key, ``) }\nlog_it([q])",
        &[2],
    );
    check(
        "fn log_it(...keys: text[]) { write(keys[1], ``) }\nlog_it(`fixed`, q)",
        &[2],
    );
}

#[test]
fn generic_and_rest_arguments_keep_their_own_positions() {
    check(
        "fn save<T>(v: T, file: text) { write(file, text(v)) }\nsave(q, `local`)",
        &[],
    );
    check(
        "fn save<T>(v: T, file: text) { write(file, text(v)) }\nsave(1, q)",
        &[2],
    );
    check(
        "fn save(file: text, ...values: text[]) { write(file, values[0]) }\nsave(`local`, q)",
        &[],
    );
    check(
        "fn save(file: text, ...values: text[]) { write(values[1], file) }\nsave(`local`, `a`, q)",
        &[2],
    );
}
