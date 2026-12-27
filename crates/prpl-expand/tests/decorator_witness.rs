//! Check forwarded parameters, decorator aliases and diagnostic locations.
use prpl_expand::{DecoratorBudget, DecoratorExpandResult, expand_decorators};
use prpl_syntax::{
    ast::{Expr, Item, Stmt},
    parse,
};

fn expand(src: &str) -> DecoratorExpandResult {
    let p = parse(src, "witness.prpl");
    assert!(p.diags.is_empty(), "{:?}", p.diags);
    expand_decorators(&p.program, DecoratorBudget::default(), "witness.prpl")
}

#[test]
fn retry_forwards_each_parameter_to_the_last_call() {
    let result = expand(
        "@idempotent\n@retry(2)\nfn fetch(x: int, y: int): int or HttpError { return x + y }",
    );
    assert!(result.diags.is_empty(), "{:?}", result.diags);
    let Item::FnDecl(wrapper) = &result.program.items[0] else {
        panic!()
    };
    let Some(Stmt::Return {
        value: Some(Expr::Call { args, .. }),
        ..
    }) = wrapper.body.stmts.last()
    else {
        panic!()
    };
    assert_eq!(args.len(), 2);
    for ((rest, arg), expected) in args.iter().zip(["x", "y"]) {
        assert!(!*rest);
        assert!(matches!(arg, Expr::Ident { name, .. } if name == expected));
    }
}

#[test]
fn preserve_user_decorator_including_with_other_annotations() {
    let result = expand(
        "@decorator\n@idempotent\nfn retry(f: fn(int): int): fn(int): int { return f }\n@retry\nfn plus(x: int): int { return x + 1 }",
    );
    assert!(result.diags.is_empty(), "{:?}", result.diags);
    let Item::FnDecl(f) = &result.program.items[1] else {
        panic!()
    };
    assert_eq!(f.decorators.len(), 1);
    assert_eq!(f.decorators[0].name, "retry");
}

#[test]
fn decorator_alias_diagnostics_preserve_source_lines() {
    let result = expand(
        "use `std/fs` as disk\nuse `std/math` as m\n@decorator\nfn adapter(f: fn(int): int): fn(int): int {\n let _ = disk.exists(`example.txt`)\n let _ = m.abs(-1)\n return f\n}",
    );
    assert_eq!(result.diags.len(), 1, "{:?}", result.diags);
    assert_eq!(result.diags[0].code, "E015");
    assert!(
        result.diags[0].message.contains("fs.exists") && result.diags[0].line == 5,
        "{:?}",
        result.diags
    );
}

#[test]
fn expand_unresolved_aliases_before_import_rewriting() {
    let mut imports = parse(
        "use `std/fs` as disk\nuse `std/math` as m\n",
        "witness.prpl",
    );
    let body = parse(
        "@decorator\nfn adapter(f: fn(int): int): fn(int): int {\n let _ = disk.exists(`example.txt`)\n let _ = m.abs(-1)\n return f\n}",
        "witness.prpl",
    );
    assert!(imports.diags.is_empty() && body.diags.is_empty());
    imports.program.items.extend(body.program.items);
    let result = expand_decorators(&imports.program, DecoratorBudget::default(), "witness.prpl");
    assert_eq!(result.diags.len(), 1, "{:?}", result.diags);
    assert_eq!(result.diags[0].code, "E015");
    assert!(result.diags[0].message.contains("disk.exists"));
}

#[test]
fn backend_lowering_preserves_a_user_defined_retry_even_on_fallible_functions() {
    use prpl_expand::decorators::lower_retries;
    let target = "@idempotent\n@retry\nfn fetch(x: int): int or HttpError { return x }\n";
    let declaration = "@decorator\nfn retry(f: fn(int): int): fn(int): int { return f }\n";
    let custom = parse(&format!("{target}{declaration}"), "custom.prpl");
    assert!(custom.diags.is_empty(), "{:?}", custom.diags);
    assert_eq!(lower_retries(&custom.program).as_ref(), &custom.program);

    let builtin = parse(target, "builtin.prpl");
    assert!(builtin.diags.is_empty(), "{:?}", builtin.diags);
    let lowered = lower_retries(&builtin.program);
    assert_eq!(lowered.items.len(), 2);
    let Item::FnDecl(wrapper) = &lowered.items[0] else {
        panic!("missing retry wrapper");
    };
    assert!(wrapper.decorators.iter().all(|d| d.name != "retry"));
}
