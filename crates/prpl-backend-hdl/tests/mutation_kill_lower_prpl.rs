//! Mutation-killing integration tests for `lower_prpl.rs`, `lower_expr.rs`,
//! `lower_stmt.rs`, and `lower_prove.rs`.

use prpl_backend_hdl::{ClockDomain, infer_range_bit_width, lower_prpl_program, lower_prpl_source};
use prpl_syntax::ast::{
    Block, Expr, FnDecl, ForKind, Item, Param, Pattern, Program, RetType, Stmt, TypeExpr,
};

fn ident_expr(name: &str) -> Expr {
    Expr::Ident {
        mut_arg: false,
        span: None,
        name: name.into(),
        line: 1,
    }
}

fn int_expr(value: i64) -> Expr {
    Expr::Int {
        value,
        unsigned_pattern: false,
        unit: None,
        line: 1,
    }
}

fn named_ty(name: &str) -> TypeExpr {
    TypeExpr::Named {
        path: vec![name.into()],
        args: vec![],
    }
}

fn make_fn(name: &str, params: Vec<Param>, ret_ty: &str, stmts: Vec<Stmt>) -> Item {
    Item::FnDecl(FnDecl {
        doc: vec![],
        decorators: vec![],
        name: name.into(),
        tparams: vec![],
        params,
        ret: Some(RetType {
            is_yield: false,
            ok_ty: named_ty(ret_ty),
            err_ty: None,
        }),
        body: Block {
            stmts,
            line: 1,
            end_line: 1,
        },
        line: 1,
        end_line: 1,
    })
}

#[test]
fn infer_range_bit_width_zero_and_signed_boundaries() {
    assert_eq!(infer_range_bit_width(0, 0), 1);
    assert_eq!(infer_range_bit_width(0, 1), 1);
    assert_eq!(infer_range_bit_width(-1, 8), 5);
    assert_eq!(infer_range_bit_width(-1, 7), 4);
    assert_eq!(infer_range_bit_width(-16, 15), 5);
}

#[test]
fn lower_prpl_source_rejects_parse_error_with_hdl000() {
    let err = lower_prpl_source("bad_syntax", "fn ( {").expect_err("syntax error must fail");
    assert!(!err.is_empty());
    assert!(err.iter().all(|d| d.code == "HDL000"));
}

#[test]
fn fsm_types_clocks_and_port_widths() {
    let src = include_str!("../../../assets/prpl/mut_group_b/hdl/fsm_and_types.prpl");
    let m = lower_prpl_source("fsm_types", src).expect("fsm_and_types.prpl must lower");

    assert!(m.clocks.contains(&ClockDomain::new("clk")));
    assert!(m.clocks.contains(&ClockDomain::new("sys")));

    let port_width = |name: &str| m.ports.iter().find(|p| p.name == name).map(|p| p.width);
    for (name, expected) in [
        ("a", 16),
        ("b", 16),
        ("c", 32),
        ("d", 32),
        ("e", 8),
        ("f", 4),
        ("sys", 1),
        ("clk", 1),
        ("rst", 1),
    ] {
        assert_eq!(port_width(name), Some(expected), "port {name}");
    }
    assert!(!m.ports.iter().any(|p| p.name == "state"));
    assert_eq!(m.ports.iter().filter(|p| p.name == "sys").count(), 1);
    assert_eq!(m.ports.iter().filter(|p| p.name == "a").count(), 1);
}

#[test]
fn fsm_enum_and_comb_default_lowering() {
    let src = include_str!("../../../assets/prpl/mut_group_b/hdl/fsm_and_types.prpl");
    let m = lower_prpl_source("fsm_types", src).expect("fsm_and_types.prpl must lower");

    assert!(
        m.signals
            .iter()
            .any(|s| s.name == "step_default_clk_state" && s.is_reg)
    );
    assert_eq!(m.ff_blocks.len(), 1);
    assert_eq!(m.ff_blocks[0].name, "step_default_clk_reg");
    assert_eq!(m.ff_blocks[0].clock, ClockDomain::new("clk"));

    let widths_comb = m
        .comb_blocks
        .iter()
        .find(|c| c.name == "widths")
        .expect("widths comb");
    let (rhs, deps) = &widths_comb.default_assigns["widths_out"];
    assert_eq!(rhs, "(a + 1)");
    assert_eq!(deps, &vec!["a".to_owned()]);

    let step_comb = m
        .comb_blocks
        .iter()
        .find(|c| c.name == "step_default_clk")
        .expect("step comb");
    assert_eq!(
        step_comb.default_assigns["step_default_clk_next"].0,
        "step_default_clk_state"
    );
    assert_eq!(step_comb.branches.len(), 2);
    assert_eq!(
        step_comb.branches[0].assigns["step_default_clk_next"].0,
        "1"
    );
    assert_eq!(
        step_comb.branches[1].assigns["step_default_clk_next"].0,
        "2"
    );
    assert_eq!(step_comb.branches[1].cond, None);

    let pure_comb = m
        .comb_blocks
        .iter()
        .find(|c| c.name == "pure_with_clk")
        .expect("pure comb");
    assert_eq!(pure_comb.default_assigns["pure_with_clk_out"].0, "'0");
}

#[test]
fn custom_import_binary_deps_and_call_arg_lowering() {
    let src = include_str!("../../../assets/prpl/mut_group_b/hdl/custom_import_and_call.prpl");
    let m = lower_prpl_source("custom_call", src).expect("custom import & call must lower");

    let helper_comb = m
        .comb_blocks
        .iter()
        .find(|c| c.name == "helper")
        .expect("helper");
    assert_eq!(
        helper_comb.default_assigns["helper_out"].1,
        vec!["x".to_owned(), "y".to_owned()]
    );

    let caller_comb = m
        .comb_blocks
        .iter()
        .find(|c| c.name == "caller")
        .expect("caller");
    let (rhs, deps) = &caller_comb.default_assigns["caller_out"];
    assert_eq!(rhs, "helper(a, b)");
    assert_eq!(deps, &vec!["a".to_owned(), "b".to_owned()]);
}

#[test]
fn for_loop_unrolling_trim_dedup_inclusive_and_64_lane_bounds() {
    let src = include_str!("../../../assets/prpl/mut_group_b/hdl/for_loops.prpl");
    let m = lower_prpl_source("loop_edges", src).expect("for_loops.prpl must lower");
    let comb = &m.comb_blocks[0];

    // `_tap_` -> trim_start_matches('_') -> `tap__i_0`, deduplicated in signals, iter_env updated.
    assert_eq!(m.signals.iter().filter(|s| s.name == "tap__i_0").count(), 1);
    assert!(m.signals.iter().any(|s| s.name == "tap__i_2"));
    assert!(!m.signals.iter().any(|s| s.name == "tap__i_3"));
    assert!(m.signals.iter().any(|s| s.name == "lane_i_0"));
    assert_eq!(comb.default_assigns["lane_i_0"].0, "((seed + 8'd0) + 1)");
    assert_eq!(comb.default_assigns["tap__i_0"].0, "((seed + 8'd0) + 2)");

    // Inclusive `0..=2` produces 3 lanes (0, 1, 2) and NOT lane 3.
    assert!(m.signals.iter().any(|s| s.name == "inc_j_2"));
    assert!(!m.signals.iter().any(|s| s.name == "inc_j_3"));

    // Boundary `40..104`: span is exactly 64 (kills `<= 64` -> `< 64` and `upper - lo` -> `upper + lo`).
    assert!(m.signals.iter().any(|s| s.name == "hi_k_40"));
    assert!(m.signals.iter().any(|s| s.name == "hi_k_103"));
    assert!(!m.signals.iter().any(|s| s.name == "hi_k_104"));

    // Empty loop body rejected with HDL004.
    let empty_src = include_str!("../../../assets/prpl/mut_group_b/hdl/for_loop_empty.prpl");
    let err = lower_prpl_source("empty_loop", empty_src).expect_err("empty loop must fail");
    assert!(err.iter().any(|d| d.code == "HDL004"));
}

#[test]
fn for_loop_invalid_ranges_and_wide_int_literals_via_ast() {
    // Test invalid constant ranges (-1..2, 0..0, 0..65) via AST.
    for (lo, hi) in [(-1, 2), (0, 0), (0, 65)] {
        let prog = Program {
            items: vec![make_fn(
                "bad_rng",
                vec![],
                "u8",
                vec![Stmt::Expr {
                    expr: Expr::For {
                        kind: ForKind::Each {
                            pat: Pattern::Ident("i".into()),
                            iter: Box::new(Expr::Range {
                                start: Box::new(int_expr(lo)),
                                end: Box::new(int_expr(hi)),
                                inclusive: false,
                                line: 1,
                            }),
                            cap: None,
                        },
                        body: Block {
                            stmts: vec![Stmt::Let {
                                decorators: vec![],
                                is_mut: false,
                                pat: Pattern::Ident("v".into()),
                                ty: None,
                                value: ident_expr("i"),
                                line: 1,
                            }],
                            line: 1,
                            end_line: 1,
                        },
                        line: 1,
                    },
                    line: 1,
                }],
            )],
        };
        let err = lower_prpl_program("bad_rng", &prog).expect_err("invalid range must fail");
        assert!(
            err.iter().any(|d| d.code == "HDL004"),
            "({lo}..{hi}): {err:?}"
        );
    }

    // Test i64::MIN and negative 64-bit literal rendering via AST.
    let prog = Program {
        items: vec![
            make_fn(
                "min_i64",
                vec![],
                "int",
                vec![Stmt::Return {
                    value: Some(int_expr(i64::MIN)),
                    line: 1,
                }],
            ),
            make_fn(
                "neg_wide",
                vec![],
                "int",
                vec![Stmt::Return {
                    value: Some(int_expr(-5_000_000_000)),
                    line: 1,
                }],
            ),
        ],
    };
    let m = lower_prpl_program("wide_lits", &prog).expect("wide literals must lower");
    assert_eq!(
        m.comb_blocks[0].default_assigns["min_i64_out"].0,
        "64'sh8000000000000000"
    );
    assert_eq!(
        m.comb_blocks[1].default_assigns["neg_wide_out"].0,
        "-64'sd5000000000"
    );
}

#[test]
fn nested_if_branches_terminal_assign_and_else_guards() {
    let src = include_str!("../../../assets/prpl/mut_group_b/hdl/nested_if_branches.prpl");
    let m = lower_prpl_source("nested_if", src).expect("nested_if_branches.prpl must lower");

    // `branch_cases`: `if a` (assign+return -> 1 branch), `if b` (assign only -> 1 branch), `if c` (let only -> 0 branches).
    let bc = m
        .comb_blocks
        .iter()
        .find(|c| c.name == "branch_cases")
        .expect("branch_cases");
    assert_eq!(bc.branches.len(), 2);
    assert_eq!(bc.branches[0].cond.as_deref(), Some("a"));
    assert_eq!(bc.branches[0].assigns["x"].0, "2");
    assert_eq!(bc.branches[0].assigns["branch_cases_out"].0, "2");
    assert_eq!(bc.branches[1].cond.as_deref(), Some("b"));
    assert_eq!(bc.branches[1].assigns["x"].0, "3");

    // `else_nested`: `else` block has `let` + nested `if` -> branches guarded by `!(a)`.
    let en = m
        .comb_blocks
        .iter()
        .find(|c| c.name == "else_nested")
        .expect("else_nested");
    assert_eq!(en.branches.len(), 3);
    assert_eq!(en.branches[0].cond.as_deref(), Some("a"));
    assert_eq!(en.branches[1].cond.as_deref(), Some("(!(a) && b)"));
    assert_eq!(en.branches[2].cond.as_deref(), Some("(!(a) && !(b))"));

    // `nested_outer`: inner `else` under outer guard `a` -> guarded by `(a && !(b))`, NOT None.
    let no = m
        .comb_blocks
        .iter()
        .find(|c| c.name == "nested_outer")
        .expect("nested_outer");
    assert_eq!(no.branches.len(), 2);
    assert_eq!(no.branches[0].cond.as_deref(), Some("(a && b)"));
    assert_eq!(no.branches[1].cond.as_deref(), Some("(a && !(b))"));
}

#[test]
fn hosted_calls_matrix_and_nested_callee_rejected_with_hdl005() {
    let src = include_str!("../../../assets/prpl/mut_group_b/hdl/hosted_calls_matrix.prpl");
    let err = lower_prpl_source("hosted_mat", src).expect_err("hosted calls must fail");
    // 1 for `use std` + 6 hosted `http.fetch` calls (top, elseif, else, arg, lhs, rhs) = 7 diagnostics.
    assert_eq!(err.len(), 7, "diags: {err:?}");
    assert!(err.iter().all(|d| d.code == "HDL005"));

    // Nested callee `(http.fetch())()` kills `scan_expr_hosted_calls(callee)`.
    let inner_call = Expr::Call {
        callee: Box::new(Expr::Field {
            span: None,
            value: Box::new(ident_expr("http")),
            field: "fetch".into(),
            line: 1,
        }),
        args: vec![],
        line: 1,
    };
    let outer_call = Expr::Call {
        callee: Box::new(inner_call),
        args: vec![],
        line: 1,
    };
    let prog = Program {
        items: vec![make_fn(
            "f",
            vec![Param {
                is_rest: false,
                is_mut: false,
                pat: Pattern::Ident("x".into()),
                optional: false,
                ty: named_ty("u8"),
                default: None,
                line: 1,
            }],
            "u8",
            vec![Stmt::Expr {
                expr: outer_call,
                line: 1,
            }],
        )],
    };
    let err2 = lower_prpl_program("nested_callee", &prog).expect_err("nested callee must fail");
    assert!(err2.iter().any(|d| d.code == "HDL005"));
}

#[test]
fn prove_lowering_bindings_guards_bools_and_clock_port_dedup() {
    let src = include_str!("../../../assets/prpl/mut_group_b/hdl/prove_cases.prpl");
    let m = lower_prpl_source("prove_ok", src).expect("prove_cases.prpl must lower");

    // Default `clk` added to both `clocks` and `ports` exactly once.
    assert!(m.clocks.contains(&ClockDomain::new("clk")));
    assert_eq!(m.ports.iter().filter(|p| p.name == "clk").count(), 1);

    let prop = |name: &str| {
        m.sva_properties
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("missing prop {name} in {:?}", m.sva_properties))
    };

    // `my-prop 1` -> `p_my_prop_1`, `let a = any()` bound to declared net `a` -> guard `(b == a)`.
    let p1 = prop("p_my_prop_1");
    assert_eq!(p1.guard.as_deref(), Some("(b == a)"));
    assert_eq!(p1.expr, "(pair_sum_out >= 0)");

    // `bool_and_if_guard` -> 2 props, `g_extra` joined with conjunction, `true` -> `1'b1`, `false` -> `1'b0`.
    let p2_0 = prop("p_bool_and_if_guard_0");
    let p2_1 = prop("p_bool_and_if_guard_1");
    assert_eq!(
        p2_0.guard.as_deref(),
        Some("(((a == 1) && (b == 2)) && (pair_sum_out > 0))")
    );
    assert_eq!(p2_0.expr, "(flag_id_out == 1'b1)");
    assert_eq!(p2_1.expr, "(flag_id_out == 1'b0)");

    // `same_sym_and_expr_arg`: `pair_sum(s, s)` -> `(b == a)`, `pair_sum(c, c + 1)` -> `(b == (a + 1))`.
    assert_eq!(
        prop("p_same_sym_and_expr_arg_0").guard.as_deref(),
        Some("(b == a)")
    );
    assert_eq!(
        prop("p_same_sym_and_expr_arg_1").guard.as_deref(),
        Some("(b == (a + 1))")
    );

    // `same_port_no_extra`: `a -> a`, `b -> b` -> no extra guards (`guard == None`).
    assert_eq!(prop("p_same_port_no_extra").guard, None);
}

#[test]
fn prove_error_paths_unbound_guards_dedup_arity_and_no_vacuous_double_diag() {
    let src = include_str!("../../../assets/prpl/mut_group_b/hdl/prove_errors.prpl");
    let err = lower_prpl_source("prove_err", src).expect_err("prove_errors.prpl must fail");
    assert!(err.iter().all(|d| d.code == "HDL007"), "diags: {err:?}");

    // `ghost_guard`, `ghost_dup` (reported ONCE), `ghost_rhs`, `ghost_arg` all diagnosed.
    assert_eq!(
        err.iter()
            .filter(|d| d.message.contains("ghost_guard"))
            .count(),
        1
    );
    assert_eq!(
        err.iter()
            .filter(|d| d.message.contains("ghost_dup"))
            .count(),
        1
    );
    assert_eq!(
        err.iter()
            .filter(|d| d.message.contains("ghost_rhs"))
            .count(),
        1
    );
    assert_eq!(
        err.iter()
            .filter(|d| d.message.contains("ghost_arg"))
            .count(),
        1
    );
    assert!(err.iter().any(|d| d.message.contains("expected 2")));
    // When diagnostics were already emitted inside a prove block, no spurious "zero verifiable assertions" diag.
    assert!(
        !err.iter()
            .any(|d| d.message.contains("produced zero verifiable assertions")),
        "unexpected vacuous diag: {err:?}"
    );
}
