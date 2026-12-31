//! Built-in Cognitive Complexity, Halstead, Maintainability Index, and SQALE Technical Debt
//! Engine (Task 15.9).

use super::metrics::{count_complexity, measure_nesting};
use prpl_syntax::ast::{Block, Decorator, ElseBranch, Expr, FnDecl, Item, Program, Stmt};

/// Halstead software science metrics for a single function (Task 15.9).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HalsteadMetrics {
    /// Distinct operators (`n1`).
    pub distinct_operators: usize,
    /// Distinct operands (`n2`).
    pub distinct_operands: usize,
    /// Total operator occurrences (`N1`).
    pub total_operators: usize,
    /// Total operand occurrences (`N2`).
    pub total_operands: usize,
    /// Halstead vocabulary (`n1 + n2`).
    pub vocabulary: usize,
    /// Halstead program length (`N1 + N2`).
    pub length: usize,
    /// Halstead volume (`length * log2(vocabulary)`).
    pub volume: f64,
    /// Halstead difficulty (`(n1 / 2) * (N2 / n2)`).
    pub difficulty: f64,
    /// Halstead effort (`volume * difficulty`).
    pub effort: f64,
}

/// Complete per-function quality metrics (Task 15.9).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FunctionQualityMetrics {
    /// Function name.
    pub name: String,
    /// Source file path.
    pub file: String,
    /// 1-based start line.
    pub line: usize,
    /// Physical lines of code in function.
    pub lines: usize,
    /// Cyclomatic complexity (`1 + decision points`).
    pub cyclomatic: usize,
    /// `SonarQube`-spec nesting-weighted Cognitive Complexity.
    pub cognitive: usize,
    /// Maximum control-flow nesting depth.
    pub max_nesting: usize,
    /// Halstead volume/difficulty/effort metrics.
    pub halstead: HalsteadMetrics,
    /// Normalized Maintainability Index (`0.0..=100.0`).
    pub maintainability_index: f64,
    /// Remediation effort in minutes for this function.
    pub remediation_minutes: u32,
    /// True if function is marked `export`.
    pub exported: bool,
}

/// SQALE technical debt summary with `SonarQube` A–E rating (Task 15.9).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SqaleDebt {
    /// Total estimated remediation effort in minutes.
    pub remediation_minutes: u32,
    /// Technical debt ratio percentage (`remediation / dev_cost * 100`).
    pub debt_ratio_pct: f64,
    /// SQALE rating letter (`"A"`, `"B"`, `"C"`, `"D"`, `"E"`).
    pub rating: String,
}

/// Aggregated quality metrics for a parsed PRPL program (Task 15.9).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProgramQualityMetrics {
    /// Source file path.
    pub file: String,
    /// Total lines of code across all functions.
    pub total_loc: usize,
    /// Per-function complexity, Halstead, and Maintainability Index metrics.
    pub functions: Vec<FunctionQualityMetrics>,
    /// Escape-hatch records (`@allow_unsafe`, `@allow_mutation`, `@ignore_metric`).
    pub escape_hatches: usize,
    /// Aggregated SQALE technical debt and A–E rating.
    pub sqale: SqaleDebt,
}

/// Compute `SonarQube`-spec Cognitive Complexity for a function declaration (Task 15.9).
#[must_use]
pub fn compute_cognitive_complexity(fd: &FnDecl) -> usize {
    let mut calc = CognitiveCalc {
        fn_name: &fd.name,
        score: 0,
        nesting: 0,
    };
    calc.visit_block(&fd.body);
    calc.score
}

struct CognitiveCalc<'a> {
    fn_name: &'a str,
    score: usize,
    nesting: usize,
}

impl CognitiveCalc<'_> {
    fn visit_block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.visit_stmt_cog(stmt);
        }
    }

    fn visit_stmt_cog(&mut self, stmt: &Stmt) {
        if let Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } = stmt
        {
            self.score += 1 + self.nesting;
            self.visit_expr_cog(cond, None);
            self.nesting += 1;
            self.visit_block(then_block);
            self.nesting -= 1;
            if let Some(eb) = else_branch {
                self.visit_else_cog(eb);
            }
            return;
        }
        let mut w = StmtExprWalk(self);
        prpl_syntax::walk_stmt(&mut w, stmt);
    }

    fn visit_else_cog(&mut self, eb: &ElseBranch) {
        match eb {
            ElseBranch::Block(b) => {
                self.score += 1;
                self.nesting += 1;
                self.visit_block(b);
                self.nesting -= 1;
            }
            ElseBranch::ElseIf(inner) => {
                if let Stmt::If {
                    cond,
                    then_block,
                    else_branch,
                    ..
                } = inner.as_ref()
                {
                    self.score += 1;
                    self.visit_expr_cog(cond, None);
                    self.nesting += 1;
                    self.visit_block(then_block);
                    self.nesting -= 1;
                    if let Some(next_eb) = else_branch {
                        self.visit_else_cog(next_eb);
                    }
                }
            }
        }
    }

    fn visit_expr_cog(&mut self, expr: &Expr, parent_logic: Option<prpl_syntax::ast::BinOp>) {
        use prpl_syntax::ast::BinOp;
        if let Expr::Binary {
            op, left, right, ..
        } = expr
        {
            if matches!(op, BinOp::And | BinOp::Or) {
                if parent_logic != Some(*op) {
                    self.score += 1;
                }
                self.visit_expr_cog(left, Some(*op));
                self.visit_expr_cog(right, Some(*op));
                return;
            }
            self.visit_expr_cog(left, None);
            self.visit_expr_cog(right, None);
            return;
        }
        if let Expr::For { body, .. } = expr {
            self.score += 1 + self.nesting;
            self.nesting += 1;
            self.visit_block(body);
            self.nesting -= 1;
            return;
        }
        if let Expr::Lambda { body, .. } = expr {
            self.nesting += 1;
            match body {
                prpl_syntax::ast::LambdaBody::Expr(e) => self.visit_expr_cog(e, None),
                prpl_syntax::ast::LambdaBody::Block(b) => self.visit_block(b),
            }
            self.nesting -= 1;
            return;
        }
        if let Expr::Call { callee, args, .. } = expr {
            if let Expr::Ident { name, .. } = callee.as_ref()
                && name == self.fn_name
            {
                self.score += 1;
            }
            self.visit_expr_cog(callee, None);
            for (_, a) in args {
                self.visit_expr_cog(a, None);
            }
            return;
        }
        let mut w = NestedWalk(self);
        prpl_syntax::walk_expr(&mut w, expr);
    }
}

struct StmtExprWalk<'a, 'b>(&'a mut CognitiveCalc<'b>);

impl prpl_syntax::AstVisitor for StmtExprWalk<'_, '_> {
    fn visit_expr(&mut self, expr: &Expr) {
        self.0.visit_expr_cog(expr, None);
    }
}

struct NestedWalk<'a, 'b>(&'a mut CognitiveCalc<'b>);

impl prpl_syntax::AstVisitor for NestedWalk<'_, '_> {
    fn visit_stmt(&mut self, stmt: &Stmt) {
        self.0.visit_stmt_cog(stmt);
    }
    fn visit_expr(&mut self, e: &Expr) {
        self.0.visit_expr_cog(e, None);
    }
}

struct HalsteadVisitor {
    ops: std::collections::BTreeSet<String>,
    operands: std::collections::BTreeSet<String>,
    total_ops: usize,
    total_operands: usize,
}

impl HalsteadVisitor {
    fn op(&mut self, k: &str) {
        self.ops.insert(k.to_owned());
        self.total_ops += 1;
    }

    fn operand(&mut self, k: String) {
        self.operands.insert(k);
        self.total_operands += 1;
    }

    fn record_expr_operator(&mut self, expr: &Expr) {
        if let Expr::Binary { op, .. } = expr {
            self.op(&format!("{op:?}"));
        } else if let Expr::Unary { op, .. } = expr {
            self.op(&format!("u:{op:?}"));
        } else if matches!(expr, Expr::Call { .. }) {
            self.op("call");
        } else if matches!(expr, Expr::For { .. }) {
            self.op("for");
        }
    }

    fn record_expr_operand(&mut self, expr: &Expr) {
        if let Expr::Ident { name, .. } = expr {
            self.operand(format!("id:{name}"));
        } else if let Expr::Int { value, .. } = expr {
            self.operand(format!("i:{value}"));
        } else if let Expr::Float { value, .. } = expr {
            self.operand(format!("f:{value:.6}"));
        } else if let Expr::Bool { value, .. } = expr {
            self.operand(format!("b:{value}"));
        } else if let Expr::Str { parts, .. } = expr {
            self.operand(format!("s:{}", parts.len()));
        }
    }
}

impl prpl_syntax::AstVisitor for HalsteadVisitor {
    fn visit_stmt(&mut self, stmt: &Stmt) {
        if matches!(stmt, Stmt::Let { .. }) {
            self.op("let");
        } else if matches!(stmt, Stmt::Assign { .. }) {
            self.op("=");
        } else if matches!(stmt, Stmt::If { .. }) {
            self.op("if");
        } else if matches!(stmt, Stmt::Return { .. }) {
            self.op("return");
        }
        prpl_syntax::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        self.record_expr_operator(expr);
        self.record_expr_operand(expr);
        prpl_syntax::walk_expr(self, expr);
    }
}

/// Compute Halstead volume, difficulty, and effort for a function (Task 15.9).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn compute_halstead(fd: &FnDecl) -> HalsteadMetrics {
    use prpl_syntax::AstVisitor;

    let mut v = HalsteadVisitor {
        ops: std::collections::BTreeSet::new(),
        operands: std::collections::BTreeSet::new(),
        total_ops: 0,
        total_operands: 0,
    };
    for stmt in &fd.body.stmts {
        v.visit_stmt(stmt);
    }
    let n1 = v.ops.len();
    let n2 = v.operands.len();
    let vocabulary = n1 + n2;
    let length = v.total_ops + v.total_operands;
    let volume = if vocabulary > 0 {
        (length as f64) * (vocabulary as f64).log2()
    } else {
        0.0
    };
    let difficulty = if n2 > 0 {
        (n1 as f64 / 2.0) * (v.total_operands as f64 / n2 as f64)
    } else {
        0.0
    };
    let effort = volume * difficulty;
    HalsteadMetrics {
        distinct_operators: n1,
        distinct_operands: n2,
        total_operators: v.total_ops,
        total_operands: v.total_operands,
        vocabulary,
        length,
        volume,
        difficulty,
        effort,
    }
}

/// Compute normalized Maintainability Index (`0.0..=100.0`).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn compute_maintainability_index(volume: f64, cyclomatic: usize, loc: usize) -> f64 {
    let v = volume.max(1.0);
    let l = (loc.max(1)) as f64;
    let raw = 171.0 - 5.2 * v.ln() - 0.23 * (cyclomatic as f64) - 16.2 * l.ln();
    (raw * 100.0 / 171.0).clamp(0.0, 100.0)
}

/// Compute SQALE technical debt minutes and A–E rating from function metrics.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn compute_sqale_debt(
    functions: &[FunctionQualityMetrics],
    total_loc: usize,
    escape_hatches: usize,
) -> SqaleDebt {
    let fn_minutes: u32 = functions.iter().map(|f| f.remediation_minutes).sum();
    let hatch_minutes = u32::try_from(escape_hatches)
        .unwrap_or(u32::MAX)
        .saturating_mul(10);
    let remediation_minutes = fn_minutes.saturating_add(hatch_minutes);
    let dev_cost_minutes = (total_loc.max(1) as f64) * 30.0;
    let debt_ratio_pct = (f64::from(remediation_minutes) / dev_cost_minutes) * 100.0;
    let rating = if debt_ratio_pct <= 5.0 {
        "A"
    } else if debt_ratio_pct <= 10.0 {
        "B"
    } else if debt_ratio_pct <= 20.0 {
        "C"
    } else if debt_ratio_pct <= 50.0 {
        "D"
    } else {
        "E"
    };
    SqaleDebt {
        remediation_minutes,
        debt_ratio_pct,
        rating: rating.to_owned(),
    }
}

/// Analyze a parsed PRPL program for Cognitive/Cyclomatic Complexity, Halstead,
/// Maintainability Index, and SQALE Technical Debt (Task 15.9).
#[must_use]
pub fn analyze_program_quality(program: &Program, file: &str) -> ProgramQualityMetrics {
    let mut functions = Vec::new();
    let mut escape_hatches = 0usize;
    for item in &program.items {
        collect_quality_item(item, false, file, &mut functions, &mut escape_hatches);
    }
    let total_loc = functions.iter().map(|f| f.lines).sum::<usize>().max(1);
    let sqale = compute_sqale_debt(&functions, total_loc, escape_hatches);
    ProgramQualityMetrics {
        file: file.to_owned(),
        total_loc,
        functions,
        escape_hatches,
        sqale,
    }
}

fn collect_quality_item(
    item: &Item,
    exported: bool,
    file: &str,
    out: &mut Vec<FunctionQualityMetrics>,
    hatches: &mut usize,
) {
    match item {
        Item::Export {
            decorators,
            item: inner,
            ..
        } => {
            *hatches += count_escape_decs(decorators);
            collect_quality_item(inner, true, file, out, hatches);
        }
        Item::FnDecl(fd) => {
            *hatches += count_escape_decs(&fd.decorators);
            let lines = fd.end_line.saturating_sub(fd.line) + 1;
            let cyclomatic = 1 + count_complexity(&fd.body);
            let cognitive = compute_cognitive_complexity(fd);
            let max_nesting = measure_nesting(&fd.body, 0);
            let halstead = compute_halstead(fd);
            let maintainability_index =
                compute_maintainability_index(halstead.volume, cyclomatic, lines);
            let remediation_minutes = fn_remediation_minutes(
                cognitive,
                cyclomatic,
                max_nesting,
                lines,
                maintainability_index,
            );
            out.push(FunctionQualityMetrics {
                name: fd.name.clone(),
                file: file.to_owned(),
                line: fd.line,
                lines,
                cyclomatic,
                cognitive,
                max_nesting,
                halstead,
                maintainability_index,
                remediation_minutes,
                exported,
            });
        }
        Item::TypeDecl(td) => *hatches += count_escape_decs(&td.decorators),
        Item::EnumDecl(ed) => *hatches += count_escape_decs(&ed.decorators),
        Item::ExternDecl(ex) => *hatches += count_escape_decs(&ex.decorators),
        Item::Stmt(Stmt::Let { decorators, .. }) => *hatches += count_escape_decs(decorators),
        Item::Use { .. }
        | Item::TestDecl(_)
        | Item::ProveDecl(_)
        | Item::Stmt(
            Stmt::Assign { .. }
            | Stmt::If { .. }
            | Stmt::Return { .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. }
            | Stmt::Expr { .. },
        ) => {}
    }
}

fn count_escape_decs(decs: &[Decorator]) -> usize {
    decs.iter()
        .filter(|d| prpl_constants::ESCAPE_HATCH_DECORATORS.contains(&d.name.as_str()))
        .count()
}

fn fn_remediation_minutes(
    cognitive: usize,
    cyclomatic: usize,
    nesting: usize,
    lines: usize,
    mi: f64,
) -> u32 {
    let mut mins = 0u32;
    if cognitive > 15 {
        mins += u32::try_from(cognitive - 15).unwrap_or(100) * 5;
    }
    if cyclomatic > 15 {
        mins += u32::try_from(cyclomatic - 15).unwrap_or(100) * 3;
    }
    if nesting > 4 {
        mins += u32::try_from(nesting - 4).unwrap_or(20) * 10;
    }
    if lines > 80 {
        mins += u32::try_from(lines - 80).unwrap_or(200);
    }
    if mi < 50.0 {
        mins += 15;
    }
    mins
}
