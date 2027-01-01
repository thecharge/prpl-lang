//! Unit tests for internal `lower_prove.rs` invariants.

use super::{LoweredFnSig, ProveLowerCtx, lower_prove_block};
use prpl_syntax::ast::{Block, Expr, Stmt};
use std::collections::{BTreeMap, BTreeSet};

fn ident(name: &str) -> Expr {
    Expr::Ident {
        mut_arg: false,
        span: None,
        name: name.into(),
        line: 1,
    }
}

fn int_lit(value: i64) -> Expr {
    Expr::Int {
        value,
        unsigned_pattern: false,
        unit: None,
        line: 1,
    }
}

#[test]
fn validate_bound_nets_rejects_emitting_assertion_and_checks_port_net_dep() {
    // 1. Unbound identifier in assert -> returns EMPTY Vec<LoweredAssertion> and emits HDL007.
    let block = Block {
        stmts: vec![Stmt::Expr {
            expr: Expr::Call {
                callee: Box::new(ident("assert")),
                args: vec![(false, ident("unbound_sig"))],
                line: 1,
            },
            line: 1,
        }],
        line: 1,
        end_line: 1,
    };
    let enums = BTreeMap::new();
    let fn_sigs = BTreeMap::new();
    let declared_nets = BTreeSet::new();
    let mut diags = Vec::new();
    let mut ctx = ProveLowerCtx {
        prove_name: "p_unbound",
        enums: &enums,
        fn_sigs: &fn_sigs,
        declared_nets: &declared_nets,
        diags: &mut diags,
    };
    let assertions = lower_prove_block(&block, &mut ctx);
    assert!(
        assertions.is_empty(),
        "unbound net must not emit an assertion"
    );
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "HDL007");

    // 2. Call arg with non-matching expression pushes `port_net` into deps; if `port_net` is
    //    not in `declared_nets`, validate_bound_nets catches it (kills `deps.push(port_net)`).
    let mut sigs = BTreeMap::new();
    sigs.insert(
        "f".into(),
        LoweredFnSig {
            param_nets: vec!["missing_port".into()],
            out_net: "f_out".into(),
        },
    );
    let nets = BTreeSet::from(["f_out".to_owned()]);
    let call_block = Block {
        stmts: vec![Stmt::Expr {
            expr: Expr::Call {
                callee: Box::new(ident("assert")),
                args: vec![(
                    false,
                    Expr::Call {
                        callee: Box::new(ident("f")),
                        args: vec![(false, int_lit(1))],
                        line: 1,
                    },
                )],
                line: 1,
            },
            line: 1,
        }],
        line: 1,
        end_line: 1,
    };
    let mut diags2 = Vec::new();
    let mut ctx2 = ProveLowerCtx {
        prove_name: "p_port_dep",
        enums: &enums,
        fn_sigs: &sigs,
        declared_nets: &nets,
        diags: &mut diags2,
    };
    let assertions2 = lower_prove_block(&call_block, &mut ctx2);
    assert!(assertions2.is_empty());
    assert!(diags2.iter().any(|d| d.message.contains("missing_port")));
}
