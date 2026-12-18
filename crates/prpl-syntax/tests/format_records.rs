//! Check formatting together with record composition and source binding extraction.
use prpl_syntax::{format_source, parser::parse_with_bindings};

#[test]
fn formatting_preserves_omit_keys_and_destructured_names() {
    let source = "type Person={id:int,name:text,email:text}\ntype User={...Omit<Person,id|email>,active:bool}\nlet {name:label,active}=user\n";
    let clean = format_source(source);
    assert_ne!(source, clean);
    assert_eq!(format_source(&clean), clean);
    assert!(clean.contains("id | email"), "{clean}");
    for text in [source, &clean] {
        let (parsed, bindings) = parse_with_bindings(text, "user.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let names = bindings
            .iter()
            .map(|b| &text[b.span.start..b.span.end])
            .collect::<Vec<_>>();
        assert_eq!(names, ["label", "active"]);
    }
}
