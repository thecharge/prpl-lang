//! Bound recursive syntax and left-deep expressions before subsequent compiler passes.
use prpl_syntax::parse;

#[test]
fn rejects_long_spines_at_each_precedence() {
    for part in [
        " + 1", " * 1", " ^ 1", " & 1", " << 1", " && x", " || x", " |> f", " or x", ".field",
        "[0]", "()",
    ] {
        let source = format!("// test\nlet x = 1{}\n", part.repeat(20_000));
        assert_depth_error(&source, part);
    }
    assert_depth_error(
        &format!("// test\nlet x = {}true\n", "!".repeat(20_000)),
        "prefix",
    );
    let group = format!("(1{})", " + 1".repeat(65));
    assert_depth_error(
        &format!("// test\nlet x = {group}{}\n", " + 1".repeat(65)),
        "nested",
    );
}

fn assert_depth_error(source: &str, part: &str) {
    let parsed = parse(source, "chain.prpl");
    let errors = parsed
        .diags
        .iter()
        .filter(|d| d.code == "E001" && d.message.contains("nesting depth"))
        .collect::<Vec<_>>();
    assert_eq!(errors.len(), 1, "{part:?}");
    assert_eq!(errors[0].line, 2, "{part:?}");
    assert_eq!(errors[0].file, "chain.prpl");
}

#[test]
fn sibling_costs_do_not_accumulate() {
    let arm = format!("(1{})", " + 1".repeat(66));
    let pairs = vec![format!("{arm} * {arm}"); 120];
    let parsed = parse(&format!("let xs = [{}]\n", pairs.join(", ")), "wide.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
}
