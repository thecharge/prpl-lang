//! Check parser spans independently of the resolved module identity.
use prpl_syntax::{ast::Item, fmt::format_source, parse};

#[test]
fn paths_and_aliases_have_independent_source_ranges() {
    let text = "// 🧭\nuse  `std/bits`   as  flags\nprint(flags.xor(1, 2))\n";
    let parsed = parse(text, "file.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let Item::Use {
        path_span,
        alias: Some(local),
        ..
    } = &parsed.program.items[0]
    else {
        panic!()
    };
    assert_eq!(&text[path_span.start..path_span.end], "`std/bits`");
    assert_eq!(&text[local.span.start..local.span.end], "flags");
    assert_eq!(parsed.cst.to_string(), text);
    let canonical = format_source(text);
    assert_eq!(local.references.len(), 1);
    let usage = local.references[0];
    assert_eq!(&text[usage.start..usage.end], "flags");
    assert!(canonical.contains("use `std/bits` as flags\nprint(flags.xor(1, 2))"));
    assert_eq!(format_source(&canonical), canonical);
}

#[test]
fn renamed_standard_module_requires_its_new_binding() {
    let parsed = parse(
        "use `std/bits` as flags\nprint(bits.xor(1,2))\n",
        "alias.prpl",
    );
    assert_eq!(parsed.diags.len(), 1);
    assert_eq!(parsed.diags[0].code, "E002");
    assert!(parsed.diags[0].fix.contains("flags"));
}

#[test]
fn collisions_report_each_binding() {
    for other in [
        "use `std/text` as flags",
        "let flags = 0",
        "fn flags() {}",
        "type flags = int",
    ] {
        let text = format!("use `std/bits` as flags\n{other}\n");
        let parsed = parse(&text, "file.prpl");
        assert_eq!(parsed.diags.len(), 2, "{text}");
        for (i, diag) in parsed.diags.iter().enumerate() {
            assert_eq!(diag.code, "E014");
            assert_eq!(diag.line, i + 1);
            let span = diag.span.unwrap();
            assert_eq!(&text[span.start..span.end], "flags");
        }
    }
}
