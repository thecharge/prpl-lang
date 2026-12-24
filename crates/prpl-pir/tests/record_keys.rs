//! Assignment guards follow the resolved binding, including nested scopes.
use prpl_pir::{PirStmt, lower_program, pir_verify};
use prpl_syntax::{ast::LiteralType, parse, record_contract::Entry};

#[test]
fn alias_and_shadowing_keep_the_right_contract() {
    let source = "type Label = `value`\ntype Row = { key_name: Label, [k: text]: int | Label }\ntype Alias = Row\nlet mut row: Alias = { key_name: `value` }\nif true {\n    let mut row: { [k: text]: bool } = {}\n    row[`flag`] = true\n}\nrow[`retry`] = 8\n";
    let parsed = parse(source, "record.prpl");
    assert!(parsed.diags.is_empty());
    let checked = prpl_check::check_program_with_soundness(&parsed.program, "record.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let module = lower_program(&parsed.program, &checked);
    pir_verify(&module).unwrap();
    let [
        _,
        PirStmt::If { then_body, .. },
        PirStmt::AssignTarget {
            contract: Some(outer),
            line: 9,
            ..
        },
    ] = module.main_stmts.as_slice()
    else {
        panic!("{:?}", module.main_stmts)
    };
    let [
        _,
        PirStmt::AssignTarget {
            contract: Some(inner),
            line: 7,
            ..
        },
    ] = then_body.as_slice()
    else {
        panic!()
    };
    let tag = Entry::Literal(LiteralType::Text("value".to_owned()));
    assert_eq!(outer.for_key("key_name"), std::slice::from_ref(&tag));
    assert_eq!(outer.for_key("retry"), &[Entry::Int, tag]);
    assert_eq!(inner.for_key("flag"), &[Entry::Bool]);
    assert_eq!(inner.for_key("key_name"), &[Entry::Bool]);
}
