//! Mutation-killing tests for `compliance::quality_engine`.

use prpl_check::compliance::{
    FunctionQualityMetrics, HalsteadMetrics, analyze_program_quality, compute_cognitive_complexity,
    compute_halstead, compute_maintainability_index, compute_sqale_debt,
};
use prpl_syntax::ast::{
    AssignOp, BinOp, Block, Decorator, ElseBranch, Expr, FnDecl, ForKind, Item, LambdaBody,
    Pattern, Program, Stmt, UnaryOp,
};

fn ident(name: &str) -> Expr {
    Expr::Ident {
        mut_arg: false,
        span: None,
        name: name.to_owned(),
        line: 1,
    }
}

fn int(value: i64) -> Expr {
    Expr::Int {
        value,
        unsigned_pattern: false,
        unit: None,
        line: 1,
    }
}

fn bin(op: BinOp, left: Expr, right: Expr) -> Expr {
    Expr::Binary {
        op,
        left: Box::new(left),
        right: Box::new(right),
        line: 1,
    }
}

fn call(callee: Expr, args: Vec<Expr>) -> Expr {
    Expr::Call {
        callee: Box::new(callee),
        args: args.into_iter().map(|a| (false, a)).collect(),
        line: 1,
    }
}

fn block(stmts: Vec<Stmt>) -> Block {
    Block {
        stmts,
        line: 1,
        end_line: 1,
    }
}

fn if_stmt(cond: Expr, then_stmts: Vec<Stmt>, else_branch: Option<ElseBranch>) -> Stmt {
    Stmt::If {
        cond,
        then_block: block(then_stmts),
        else_branch,
        line: 1,
    }
}

fn expr_stmt(expr: Expr) -> Stmt {
    Stmt::Expr { expr, line: 1 }
}

fn fn_decl(name: &str, stmts: Vec<Stmt>, line: usize, end_line: usize) -> FnDecl {
    FnDecl {
        doc: vec![],
        decorators: vec![],
        name: name.to_owned(),
        tparams: vec![],
        params: vec![],
        ret: None,
        body: Block {
            stmts,
            line,
            end_line,
        },
        line,
        end_line,
    }
}

fn dec(name: &str) -> Decorator {
    Decorator {
        name: name.to_owned(),
        args: vec![],
        line: 1,
    }
}

#[test]
fn cognitive_nesting_resets_across_if_else_elseif_and_for() {
    // Two sequential `if`s: each at nesting 0 => 1 + 1 = 2 (kills L120 `-=` -> `+=`).
    let f1 = fn_decl(
        "seq_if",
        vec![
            if_stmt(ident("a"), vec![], None),
            if_stmt(ident("b"), vec![], None),
        ],
        1,
        5,
    );
    assert_eq!(compute_cognitive_complexity(&f1), 2);

    // `if { } else { if {} }` followed by `if {}`:
    // outer if (+1), else (+1), inner if at nesting 1 (+2), trailing if at nesting 0 (+1) = 5.
    // Kills L135 (visit_block in else) and L136 (nesting -= 1 after else).
    let f2 = fn_decl(
        "else_nested",
        vec![
            if_stmt(
                ident("a"),
                vec![],
                Some(ElseBranch::Block(block(vec![if_stmt(
                    ident("b"),
                    vec![],
                    None,
                )]))),
            ),
            if_stmt(ident("c"), vec![], None),
        ],
        1,
        8,
    );
    assert_eq!(compute_cognitive_complexity(&f2), 5);

    // `if {} else if (a && b) { if {} }` followed by `if {}`:
    // outer if (+1), else if (+1), `&&` (+1), nested if (+2), trailing if (+1) = 6.
    // Kills L147 (cond in else-if), L149 (then_block in else-if), L150 (nesting -= 1).
    let f3 = fn_decl(
        "elseif_nested",
        vec![
            if_stmt(
                ident("x"),
                vec![],
                Some(ElseBranch::ElseIf(Box::new(if_stmt(
                    bin(BinOp::And, ident("a"), ident("b")),
                    vec![if_stmt(ident("y"), vec![], None)],
                    None,
                )))),
            ),
            if_stmt(ident("z"), vec![], None),
        ],
        1,
        10,
    );
    assert_eq!(compute_cognitive_complexity(&f3), 6);

    // `for` followed by `if`: for (+1), trailing if at nesting 0 (+1) = 2. Kills L181.
    let for_expr = Expr::For {
        kind: ForKind::Forever,
        body: block(vec![]),
        line: 1,
    };
    let f4 = fn_decl(
        "for_then_if",
        vec![expr_stmt(for_expr), if_stmt(ident("a"), vec![], None)],
        1,
        6,
    );
    assert_eq!(compute_cognitive_complexity(&f4), 2);
}

#[test]
fn cognitive_logic_chains_calls_and_nested_exprs() {
    // `a && b && c`: same operator chain => +1 only (kills L166 `!=` -> `true`).
    let same_chain = bin(
        BinOp::And,
        bin(BinOp::And, ident("a"), ident("b")),
        ident("c"),
    );
    let f1 = fn_decl("same_chain", vec![expr_stmt(same_chain)], 1, 3);
    assert_eq!(compute_cognitive_complexity(&f1), 1);

    // `a && (b || c)`: right child switches op => +2 (kills L170 visit right).
    let right_switch = bin(
        BinOp::And,
        ident("a"),
        bin(BinOp::Or, ident("b"), ident("c")),
    );
    let f2 = fn_decl("right_switch", vec![expr_stmt(right_switch)], 1, 3);
    assert_eq!(compute_cognitive_complexity(&f2), 2);

    // `(a && b) == c`: non-logic binary visits left => +1 (kills L173 visit left).
    let non_logic = bin(
        BinOp::Eq,
        bin(BinOp::And, ident("a"), ident("b")),
        ident("c"),
    );
    let f3 = fn_decl("non_logic", vec![expr_stmt(non_logic)], 1, 3);
    assert_eq!(compute_cognitive_complexity(&f3), 1);

    // Non-recursive call `other()` => 0 (kills L195 `name == self.fn_name` -> `true`).
    let f4 = fn_decl(
        "caller",
        vec![expr_stmt(call(ident("other"), vec![]))],
        1,
        3,
    );
    assert_eq!(compute_cognitive_complexity(&f4), 0);

    // Call whose callee is a lambda containing an `if`, and arg contains `a && b`:
    // lambda nesting=1, if inside lambda (+2), arg `a && b` (+1) = 3.
    // Kills L199 (visit callee) and L201 (visit args).
    let lambda_callee = Expr::Lambda {
        params: vec![],
        body: LambdaBody::Block(block(vec![if_stmt(ident("k"), vec![], None)])),
        line: 1,
    };
    let f5 = fn_decl(
        "callee_and_arg",
        vec![expr_stmt(call(
            lambda_callee,
            vec![bin(BinOp::And, ident("a"), ident("b"))],
        ))],
        1,
        5,
    );
    assert_eq!(compute_cognitive_complexity(&f5), 3);

    // Unary `! (a && b)` walks inner expr via NestedWalk => +1 (kills L206 walk_expr).
    let unary_logic = Expr::Unary {
        op: UnaryOp::Not,
        expr: Box::new(bin(BinOp::And, ident("a"), ident("b"))),
        line: 1,
    };
    let f6 = fn_decl("unary_walk", vec![expr_stmt(unary_logic)], 1, 3);
    assert_eq!(compute_cognitive_complexity(&f6), 1);
}

#[test]
fn halstead_zero_boundaries_and_empty_statements() {
    // Empty function: vocabulary == 0 => volume == 0.0, difficulty == 0.0, effort == 0.0.
    // Kills L314 (`vocabulary > 0` -> `true` / `>=`).
    let empty = fn_decl("empty", vec![], 1, 1);
    let h_empty = compute_halstead(&empty);
    assert_eq!(h_empty.vocabulary, 0);
    assert!(h_empty.volume.abs() < 1e-12);
    assert!(h_empty.difficulty.abs() < 1e-12);
    assert!(h_empty.effort.abs() < 1e-12);

    // Bare `return`: n1 = 1 ("return"), n2 = 0 => difficulty == 0.0.
    // Kills L319 (`n2 > 0` -> `true` / `>=`) and L282/L283 (`Stmt::Return`).
    let bare_ret = fn_decl(
        "bare_ret",
        vec![Stmt::Return {
            value: None,
            line: 1,
        }],
        1,
        1,
    );
    let h_ret = compute_halstead(&bare_ret);
    assert_eq!(h_ret.distinct_operators, 1);
    assert_eq!(h_ret.total_operators, 1);
    assert_eq!(h_ret.distinct_operands, 0);
    assert!(h_ret.difficulty.abs() < 1e-12);

    // `skip` statement: 0 operators, 0 operands (kills `if matches!(stmt, ...)` -> `true` on L276-282).
    let skip_fn = fn_decl("skip_fn", vec![Stmt::Skip { line: 1 }], 1, 1);
    let h_skip = compute_halstead(&skip_fn);
    assert_eq!((h_skip.total_operators, h_skip.total_operands), (0, 0));
}

#[test]
fn halstead_exact_volume_difficulty_and_effort() {
    // `return x + x + 1`:
    // ops: "return", "Add" (x2) => n1 = 2, N1 = 3
    // operands: "id:x" (x2), "i:1" => n2 = 2, N2 = 3
    // vocabulary = 4, length = 6, volume = 6 * log2(4) = 12.0
    // difficulty = (2 / 2) * (3 / 2) = 1.5, effort = 18.0
    let arith = fn_decl(
        "arith",
        vec![Stmt::Return {
            value: Some(bin(
                BinOp::Add,
                bin(BinOp::Add, ident("x"), ident("x")),
                int(1),
            )),
            line: 1,
        }],
        1,
        1,
    );
    let h = compute_halstead(&arith);
    assert_eq!((h.distinct_operators, h.total_operators), (2, 3));
    assert_eq!((h.distinct_operands, h.total_operands), (2, 3));
    assert_eq!((h.vocabulary, h.length), (4, 6));
    assert!((h.volume - 12.0).abs() < 1e-9);
    assert!((h.difficulty - 1.5).abs() < 1e-9);
    assert!((h.effort - 18.0).abs() < 1e-9);
}

#[test]
fn halstead_statement_and_expr_operator_kinds() {
    // Exercise Stmt::Let, Stmt::Assign, Stmt::If, Expr::Call, Expr::For individually.
    let f_let = fn_decl(
        "f_let",
        vec![Stmt::Let {
            decorators: vec![],
            is_mut: false,
            pat: Pattern::Ident("x".to_owned()),
            ty: None,
            value: int(5),
            line: 1,
        }],
        1,
        1,
    );
    assert_eq!(compute_halstead(&f_let).total_operators, 1);
    assert_eq!(compute_halstead(&f_let).total_operands, 1);

    let f_assign = fn_decl(
        "f_assign",
        vec![Stmt::Assign {
            target: ident("x"),
            op: AssignOp::Set,
            value: int(1),
            line: 1,
        }],
        1,
        1,
    );
    assert_eq!(compute_halstead(&f_assign).total_operators, 1);
    assert_eq!(compute_halstead(&f_assign).total_operands, 2);

    let f_if = fn_decl("f_if", vec![if_stmt(ident("c"), vec![], None)], 1, 1);
    assert_eq!(compute_halstead(&f_if).total_operators, 1);

    let f_call = fn_decl(
        "f_call",
        vec![expr_stmt(call(ident("g"), vec![int(1)]))],
        1,
        1,
    );
    assert_eq!(compute_halstead(&f_call).total_operators, 1);
    assert_eq!(compute_halstead(&f_call).total_operands, 2);

    let f_for = fn_decl(
        "f_for",
        vec![expr_stmt(Expr::For {
            kind: ForKind::Forever,
            body: block(vec![]),
            line: 1,
        })],
        1,
        1,
    );
    assert_eq!(compute_halstead(&f_for).total_operators, 1);
}

#[test]
fn maintainability_index_exact_formula_and_clamps() {
    let expected = ((171.0 - 5.2 * 100.0_f64.ln() - 0.23 * 5.0 - 16.2 * 20.0_f64.ln()) * 100.0
        / 171.0)
        .clamp(0.0, 100.0);
    let actual = compute_maintainability_index(100.0, 5, 20);
    assert!(
        (actual - expected).abs() < 1e-9,
        "got {actual} vs {expected}"
    );

    // Zero volume and zero LOC must clamp to 1.0 before ln() (kills `.max(1.0)` -> `.min(1.0)`).
    let zero_vol = compute_maintainability_index(0.0, 10, 20);
    let exp_zero_vol =
        ((171.0 - 0.23 * 10.0 - 16.2 * 20.0_f64.ln()) * 100.0 / 171.0).clamp(0.0, 100.0);
    assert!((zero_vol - exp_zero_vol).abs() < 1e-9);

    let zero_loc = compute_maintainability_index(50.0, 10, 0);
    let exp_zero_loc =
        ((171.0 - 5.2 * 50.0_f64.ln() - 0.23 * 10.0) * 100.0 / 171.0).clamp(0.0, 100.0);
    assert!((zero_loc - exp_zero_loc).abs() < 1e-9);
}

fn dummy_fn_metrics(remediation_minutes: u32) -> FunctionQualityMetrics {
    FunctionQualityMetrics {
        name: "f".to_owned(),
        file: "t.prpl".to_owned(),
        line: 1,
        lines: 10,
        cyclomatic: 1,
        cognitive: 0,
        max_nesting: 0,
        halstead: HalsteadMetrics {
            distinct_operators: 0,
            distinct_operands: 0,
            total_operators: 0,
            total_operands: 0,
            vocabulary: 0,
            length: 0,
            volume: 0.0,
            difficulty: 0.0,
            effort: 0.0,
        },
        maintainability_index: 100.0,
        remediation_minutes,
        exported: false,
    }
}

#[test]
fn sqale_debt_exact_rating_boundaries_and_hatches() {
    // total_loc = 10 => dev_cost_minutes = 300.0.
    // Exact band boundaries: 5%, 10%, 20%, 50%, >50%.
    let band_a = compute_sqale_debt(&[dummy_fn_metrics(15)], 10, 0);
    assert_eq!(band_a.rating, "A");
    assert!((band_a.debt_ratio_pct - 5.0).abs() < 1e-9);

    let band_b = compute_sqale_debt(&[dummy_fn_metrics(30)], 10, 0);
    assert_eq!(band_b.rating, "B");
    assert!((band_b.debt_ratio_pct - 10.0).abs() < 1e-9);

    let band_c = compute_sqale_debt(&[dummy_fn_metrics(60)], 10, 0);
    assert_eq!(band_c.rating, "C");
    assert!((band_c.debt_ratio_pct - 20.0).abs() < 1e-9);

    let band_d = compute_sqale_debt(&[dummy_fn_metrics(150)], 10, 0);
    assert_eq!(band_d.rating, "D");
    assert!((band_d.debt_ratio_pct - 50.0).abs() < 1e-9);

    let band_e = compute_sqale_debt(&[dummy_fn_metrics(151)], 10, 0);
    assert_eq!(band_e.rating, "E");

    // Escape hatches add 10 minutes each; fn_minutes + hatch_minutes (kills mul->div, add->sub).
    let with_hatches = compute_sqale_debt(&[dummy_fn_metrics(20)], 10, 3);
    assert_eq!(with_hatches.remediation_minutes, 50);

    // total_loc = 0 clamps to 1 => dev_cost = 30.0 (kills max(1) -> min(1)).
    let zero_loc = compute_sqale_debt(&[dummy_fn_metrics(15)], 0, 0);
    assert!((zero_loc.debt_ratio_pct - 50.0).abs() < 1e-9);
    assert_eq!(zero_loc.rating, "D");
}

#[test]
fn program_quality_escape_hatches_lines_and_remediation_boundaries() {
    // Empty program => total_loc == 1 (kills max(1) -> min(1)).
    let empty_prog = Program { items: vec![] };
    assert_eq!(analyze_program_quality(&empty_prog, "e.prpl").total_loc, 1);

    // Function with `@allow_unsafe` + `@pure`, lines 5..=14 (10 lines).
    let mut f = fn_decl("decorated", vec![], 5, 14);
    f.decorators = vec![dec(prpl_constants::ESCAPE_HATCH_DECORATORS[1]), dec("pure")];
    let r = analyze_program_quality(
        &Program {
            items: vec![Item::FnDecl(f)],
        },
        "d.prpl",
    );
    assert_eq!(r.escape_hatches, 1);
    assert_eq!(r.total_loc, 10);
    assert_eq!(r.functions[0].lines, 10);
    assert_eq!(r.functions[0].remediation_minutes, 0);

    // Boundary lines: 80 -> 0 mins; 81 -> 1 min.
    let f80 = fn_decl("l80", vec![], 1, 80);
    let f81 = fn_decl("l81", vec![], 1, 81);
    let r80 = analyze_program_quality(
        &Program {
            items: vec![Item::FnDecl(f80)],
        },
        "l.prpl",
    );
    let r81 = analyze_program_quality(
        &Program {
            items: vec![Item::FnDecl(f81)],
        },
        "l.prpl",
    );
    assert_eq!(r80.functions[0].remediation_minutes, 0);
    assert_eq!(r81.functions[0].remediation_minutes, 1);

    // Boundary nesting: 4 nested ifs -> nesting=4 (0 nesting mins), 5 nested ifs -> nesting=5 (+10).
    let mut nested4 = if_stmt(ident("a"), vec![], None);
    for _ in 0..3 {
        nested4 = if_stmt(ident("a"), vec![nested4], None);
    }
    let nested5 = if_stmt(ident("a"), vec![nested4.clone()], None);
    let fn4 = fn_decl("n4", vec![nested4], 1, 10);
    let fn5 = fn_decl("n5", vec![nested5], 1, 10);
    let q4 = analyze_program_quality(
        &Program {
            items: vec![Item::FnDecl(fn4)],
        },
        "n.prpl",
    );
    let q5 = analyze_program_quality(
        &Program {
            items: vec![Item::FnDecl(fn5)],
        },
        "n.prpl",
    );
    assert_eq!(q4.functions[0].max_nesting, 4);
    assert_eq!(q4.functions[0].remediation_minutes, 0);
    assert_eq!(q5.functions[0].max_nesting, 5);
    assert_eq!(q5.functions[0].remediation_minutes, 10);
}

#[test]
fn program_quality_cognitive_cyclomatic_and_mi_remediation_thresholds() {
    // 14 flat `if`s => cyclomatic=15, cognitive=14 => 0 mins.
    // 15 flat `if`s => cyclomatic=16 (+3 mins), cognitive=15 (0 cog mins) => 3 mins.
    // 16 flat `if`s => cyclomatic=17 (+6 mins), cognitive=16 (+5 mins) => 11 mins.
    let make_flat = |n: usize| {
        let stmts = (0..n).map(|_| if_stmt(ident("a"), vec![], None)).collect();
        let prog = Program {
            items: vec![Item::FnDecl(fn_decl("flat", stmts, 1, 20))],
        };
        analyze_program_quality(&prog, "f.prpl").functions[0].clone()
    };
    let m14 = make_flat(14);
    let m15 = make_flat(15);
    let m16 = make_flat(16);
    assert_eq!(
        (m14.cyclomatic, m14.cognitive, m14.remediation_minutes),
        (15, 14, 0)
    );
    assert_eq!(
        (m15.cyclomatic, m15.cognitive, m15.remediation_minutes),
        (16, 15, 3)
    );
    assert_eq!(
        (m16.cyclomatic, m16.cognitive, m16.remediation_minutes),
        (17, 16, 11)
    );

    // Very large line span forces MI < 50.0 => adds +15 mins on top of (lines - 80).
    let huge = fn_decl("huge", vec![], 1, 500);
    let q_huge = analyze_program_quality(
        &Program {
            items: vec![Item::FnDecl(huge)],
        },
        "h.prpl",
    );
    assert!(q_huge.functions[0].maintainability_index < 50.0);
    assert_eq!(q_huge.functions[0].remediation_minutes, (500 - 80) + 15);
}
