//! Unit and integration tests for Task 4.7 (`crates/prpl-expand`):
//! bounded compile-time `@decorator` evaluator, generic monomorphizer, and `prpl shake`.

use prpl_expand::{
    DecoratorBudget, InstantiationKey, expand_decorators, monomorphize_program, shake_program,
};
use prpl_syntax::ast::{Expr, Item, Stmt, TypeExpr};
use prpl_syntax::parse;

#[test]
fn decorator_evaluator_expands_retry_trace_enforces_e021_and_bounds() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_decorator_evaluator_expands_retry_trace_enforces.prpl"
    ));
    let prog = parse(src, "dec.prpl").program;
    let res = expand_decorators(&prog, DecoratorBudget::default(), "dec.prpl");
    assert_eq!(res.expanded_count, 2);
    assert!(res.diags.iter().any(|d| d.code == "E021"));

    // Verify zero residual @retry/@trace decorators on fetch and loop/print AST synthesized.
    let Item::Export { item, .. } = &res.program.items[0] else {
        panic!("expected export")
    };
    let Item::FnDecl(fd) = item.as_ref() else {
        panic!("expected fn")
    };
    assert!(
        !fd.decorators
            .iter()
            .any(|d| d.name == "retry" || d.name == "trace")
    );
    assert!(matches!(
        fd.body.stmts[0],
        Stmt::Expr {
            expr: Expr::Call { .. },
            ..
        }
    ));
    assert!(matches!(
        fd.body.stmts[1],
        Stmt::Expr {
            expr: Expr::For { .. },
            ..
        }
    ));

    // Tiny step budget triggers sandbox limit E017.
    let tiny = DecoratorBudget {
        max_steps: 1,
        max_nodes: 1,
    };
    let bounded = expand_decorators(&prog, tiny, "dec.prpl");
    assert!(bounded.diags.iter().any(|d| d.code == "E017"));

    // Zero or huge retry count triggers memory sandbox limit E017.
    let huge_src = "@idempotent\n@retry(99999)\nfn big() { print(`x`) }\n";
    let huge = expand_decorators(
        &parse(huge_src, "big.prpl").program,
        DecoratorBudget::default(),
        "big.prpl",
    );
    assert!(huge.diags.iter().any(|d| d.code == "E017"));
}

#[test]
fn monomorphizer_specializes_generic_functions_types_and_checks_arity() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_monomorphizer_specializes_generic_functions_type.prpl"
    ));
    let prog = parse(src, "mono.prpl").program;
    let keys = vec![
        InstantiationKey {
            name: "identity".to_owned(),
            args: vec!["int".to_owned()],
        },
        InstantiationKey {
            name: "identity".to_owned(),
            args: vec!["text".to_owned()],
        },
        InstantiationKey {
            name: "Box".to_owned(),
            args: vec!["float".to_owned()],
        },
        InstantiationKey {
            name: "VecN".to_owned(),
            args: vec!["float".to_owned(), "4".to_owned()],
        },
    ];
    let out = monomorphize_program(&prog, &keys, "mono.prpl");
    assert!(out.diags.is_empty(), "diags: {:?}", out.diags);
    assert_eq!(out.instantiations.len(), 4);
    assert!(out.instantiations.values().any(|v| v == "identity__int"));
    assert!(out.instantiations.values().any(|v| v == "Box__float"));
    assert!(out.instantiations.values().any(|v| v == "VecN__float__4"));

    // Confirm concrete ArrayDim::Fixed(4) substituted into VecN__float__4.
    let vec_decl = out
        .program
        .items
        .iter()
        .find_map(|it| match it {
            Item::TypeDecl(t) if t.name == "VecN__float__4" => Some(t),
            _ => None,
        })
        .expect("VecN__float__4");
    assert!(matches!(
        &vec_decl.ty,
        TypeExpr::Array { dims, .. } if matches!(dims.as_slice(), [prpl_syntax::ast::ArrayDim::Fixed(4)])
    ));

    // Wrong arity emits E005.
    let bad = monomorphize_program(
        &prog,
        &[InstantiationKey {
            name: "Box".to_owned(),
            args: vec!["int".to_owned(), "text".to_owned()],
        }],
        "mono.prpl",
    );
    assert!(bad.diags.iter().any(|d| d.code == "E005"));
}

#[test]
fn tree_shaker_prunes_unreachable_items_and_respects_keep_tests() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_tree_shaker_prunes_unreachable_items_and_respect.prpl"
    ));
    let ast_prog = parse(src, "shake.prpl").program;

    let prod = shake_program(&ast_prog, false);
    assert!(prod.kept.contains("api"));
    assert!(prod.kept.contains("helper"));
    assert!(prod.kept.contains("UsedType"));
    assert!(prod.removed.contains("dead_fn"));
    assert!(prod.removed.contains("DeadType"));
    assert!(prod.removed.contains("test_helper"));
    assert!(prod.removed.contains("table_rows"));

    let with_tests = shake_program(&ast_prog, true);
    assert!(with_tests.kept.contains("test_helper"));
    assert!(with_tests.kept.contains("table_rows"));
    assert!(with_tests.removed.contains("dead_fn"));
    assert!(with_tests.removed.contains("DeadType"));
}

#[test]
fn monomorphizer_and_shaker_cover_complex_types_expressions_and_limits() {
    let m_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_monomorphizer_and_shaker_cover_complex_types_exp.prpl"
    ));
    let m_prog = parse(m_src, "m2.prpl").program;
    let ok = monomorphize_program(
        &m_prog,
        &[
            InstantiationKey {
                name: "Wrap".to_owned(),
                args: vec!["int".to_owned()],
            },
            InstantiationKey {
                name: "id".to_owned(),
                args: vec!["text".to_owned()],
            },
        ],
        "m2.prpl",
    );
    assert!(ok.diags.is_empty(), "diags: {:?}", ok.diags);

    // Wrong fn arity -> E005; too many requests -> E017.
    let bad_fn = monomorphize_program(
        &m_prog,
        &[InstantiationKey {
            name: "id".to_owned(),
            args: vec!["int".to_owned(), "text".to_owned()],
        }],
        "m2.prpl",
    );
    assert!(bad_fn.diags.iter().any(|d| d.code == "E005"));

    let many: Vec<InstantiationKey> = (0..300)
        .map(|i| InstantiationKey {
            name: "id".to_owned(),
            args: vec![format!("T{i}")],
        })
        .collect();
    let overflow = monomorphize_program(&m_prog, &many, "m2.prpl");
    assert!(overflow.diags.iter().any(|d| d.code == "E017"));

    // Tree shaker traversing extern, enum, prove, if/else-if/else, for, lambda, list, pipe, as, defer, yield, exit.
    let s_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_id.prpl"
    ));
    let s_prog = parse(s_src, "s2.prpl").program;
    let kept_all = shake_program(&s_prog, true);
    assert!(kept_all.kept.contains("main"));
    assert!(kept_all.kept.contains("f_used"));
    assert!(kept_all.kept.contains("c_used"));
    assert!(kept_all.kept.contains("TUsed"));
    assert!(kept_all.kept.contains("EUsed"));
    assert!(kept_all.removed.contains("TUnused"));
}

#[test]
fn expand_exact_boundaries_and_reachability_assertions() {
    // Decorators: exact boundary succeeds; step-1 or node-1 fails cleanly.
    let d_src = "@idempotent\n@retry(2)\n@trace\nfn ok() { print(`x`) }\n";
    let d_prog = parse(d_src, "b.prpl").program;
    assert!(
        expand_decorators(
            &d_prog,
            DecoratorBudget {
                max_steps: 3,
                max_nodes: 2
            },
            "b.prpl"
        )
        .diags
        .is_empty()
    );
    assert!(
        expand_decorators(
            &d_prog,
            DecoratorBudget {
                max_steps: 2,
                max_nodes: 10
            },
            "b.prpl"
        )
        .diags
        .iter()
        .any(|d| d.code == "E017")
    );
    assert!(
        expand_decorators(
            &d_prog,
            DecoratorBudget {
                max_steps: 10,
                max_nodes: 1
            },
            "b.prpl"
        )
        .diags
        .iter()
        .any(|d| d.code == "E017")
    );
}

#[test]
fn mono_exact_field_assertions() {
    let m_src = "type Plain = int\nfn plain(): int { return 1 }\ntype Box<T> = { v: T }\nfn id<T>(x: T): T { return x }\n";
    let m_out = monomorphize_program(
        &parse(m_src, "m.prpl").program,
        &[
            InstantiationKey {
                name: "Box".to_owned(),
                args: vec!["float".to_owned()],
            },
            InstantiationKey {
                name: "id".to_owned(),
                args: vec!["int".to_owned()],
            },
        ],
        "m.prpl",
    );
    assert!(
        m_out
            .program
            .items
            .iter()
            .any(|it| matches!(it, Item::TypeDecl(t) if t.name == "Plain"))
    );
    assert!(
        m_out
            .program
            .items
            .iter()
            .any(|it| matches!(it, Item::FnDecl(f) if f.name == "plain"))
    );
    let id_fn = m_out
        .program
        .items
        .iter()
        .find_map(|it| match it {
            Item::FnDecl(f) if f.name == "id__int" => Some(f),
            _ => None,
        })
        .expect("id__int");
    assert!(id_fn.tparams.is_empty());
    assert!(matches!(&id_fn.params[0].ty, TypeExpr::Named { path, .. } if path == &["int"]));
    assert!(
        matches!(&id_fn.ret.as_ref().unwrap().ok_ty, TypeExpr::Named { path, .. } if path == &["int"])
    );
    let box_ty = m_out
        .program
        .items
        .iter()
        .find_map(|it| match it {
            Item::TypeDecl(t) if t.name == "Box__float" => Some(t),
            _ => None,
        })
        .expect("Box__float");
    assert!(
        matches!(&box_ty.ty, TypeExpr::Record(fs) if matches!(&fs[0].ty, TypeExpr::Named { path, .. } if path == &["float"]))
    );
}

#[test]
fn shake_unique_reachability_edges() {
    let sh_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_shake_unique_reachability_edges.prpl"
    ));
    let sh = shake_program(&parse(sh_src, "sh.prpl").program, false);
    for sym in [
        "TExt", "TSub", "TEnumSub", "TAs", "ext_f", "f_top", "f_if", "f_str", "f_or", "f_for",
        "f_lam", "f_list",
    ] {
        assert!(sh.kept.contains(sym), "expected {sym} kept");
    }
    assert!(
        sh.program
            .items
            .iter()
            .any(|it| matches!(it, Item::ExternDecl(e) if e.name == "ext_f"))
    );
    assert!(
        sh.program
            .items
            .iter()
            .any(|it| matches!(it, Item::TypeDecl(t) if t.name == "TAs"))
    );
}

#[test]
fn retry_expansion_avoids_existing_declarations_and_is_idempotent() {
    let src = "@idempotent\n@retry(2)\nfn fetch(): int or HttpError { return 7 }\nfn __prpl_retry_fetch_3(): int { return 8 }";
    let parsed = parse(src, "retry.prpl");
    assert!(parsed.diags.is_empty());
    let result = expand_decorators(&parsed.program, DecoratorBudget::default(), "retry.prpl");
    assert!(result.diags.is_empty());
    let lowered = prpl_expand::decorators::lower_retries(&parsed.program);
    assert_eq!(lowered.as_ref(), &result.program);
    assert_eq!(prpl_expand::decorators::lower_retries(&lowered), lowered);
    let Item::FnDecl(attempt) = &lowered.items[2] else {
        panic!("missing attempt")
    };
    assert_ne!(attempt.name, "__prpl_retry_fetch_3");
}

#[test]
fn validate_rebinds_parsed_body_for_route_handler() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_validate_rebinds_parsed_body_for_route_handler.prpl"
    ));
    let parsed = parse(src, "val_body.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let expanded = expand_decorators(&parsed.program, DecoratorBudget::default(), "val_body.prpl");
    assert!(expanded.diags.is_empty(), "{:?}", expanded.diags);
    let debug = format!("{:#?}", expanded.program);
    assert!(debug.contains("__arg_body"), "missing rebound __arg_body");
    assert!(debug.contains("__v_body"), "missing validated __v_body");
}

#[test]
fn custom_retry_decorator_allows_mut_inside_returned_lambda() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_custom_retry_decorator_allows_mut_inside_returne.prpl"
    ));
    let parsed = parse(src, "retry_dec.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let expanded = expand_decorators(
        &parsed.program,
        DecoratorBudget::default(),
        "retry_dec.prpl",
    );
    assert!(
        expanded.diags.is_empty(),
        "unexpected diags: {:?}",
        expanded.diags
    );
}

#[test]
fn custom_decorator_collection_distinguishes_local_exported_and_plain_fns() {
    let local_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_custom_decorator_collection_distinguishes_local_.prpl"
    ));
    let local_p = parse(local_src, "local_dec.prpl");
    assert!(local_p.diags.is_empty(), "{:?}", local_p.diags);
    let local_exp = expand_decorators(
        &local_p.program,
        DecoratorBudget::default(),
        "local_dec.prpl",
    );
    assert!(
        local_exp.diags.is_empty(),
        "local @decorator should shadow builtin @retry: {:?}",
        local_exp.diags
    );

    let export_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_a.prpl"
    ));
    let export_p = parse(export_src, "export_dec.prpl");
    assert!(export_p.diags.is_empty(), "{:?}", export_p.diags);
    let export_exp = expand_decorators(
        &export_p.program,
        DecoratorBudget::default(),
        "export_dec.prpl",
    );
    assert!(
        export_exp.diags.is_empty(),
        "exported @decorator should shadow builtin @retry: {:?}",
        export_exp.diags
    );

    let plain_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/expand_all_b.prpl"
    ));
    let plain_p = parse(plain_src, "plain_dec.prpl");
    assert!(plain_p.diags.is_empty(), "{:?}", plain_p.diags);
    let plain_exp = expand_decorators(
        &plain_p.program,
        DecoratorBudget::default(),
        "plain_dec.prpl",
    );
    assert!(
        !plain_exp.diags.is_empty(),
        "non-@decorator fn named retry must not suppress builtin @retry checks"
    );
}
