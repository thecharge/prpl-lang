//! Typed Abstract Syntax Tree (AST) for PRPL matching `prpl.gbnf`.

use crate::token::Span;
use serde::{Deserialize, Serialize};

/// A parsed PRPL source file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Program {
    /// Ordered top-level items.
    pub items: Vec<Item>,
}

/// A decorator `@name` or `@name(args...)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decorator {
    /// Decorator name without `@`.
    pub name: String,
    /// Optional argument expressions.
    pub args: Vec<Expr>,
    /// 1-based line number.
    pub line: usize,
}

/// A file-local import name and its exact source range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportAlias {
    /// Identifier after `as`.
    pub name: String,
    /// Identifier bytes without the `as` keyword.
    pub span: Span,
    /// Qualified uses of this local name, excluding shadowed expressions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<Span>,
}

/// Name used to select module exports inside the importing file.
pub fn import_name<'a>(path: &'a str, alias: Option<&'a ImportAlias>) -> &'a str {
    if let Some(alias) = alias {
        return &alias.name;
    }
    let tail = path.rsplit('/').next().unwrap_or(path);
    tail.split('@').next().unwrap_or(tail)
}

/// Top-level declaration or statement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Item {
    /// A canonical package path with an optional local name.
    Use {
        /// Package path string without quotes.
        path: String,
        /// Range of the original path literal including delimiters.
        #[serde(default)]
        path_span: Span,
        /// Local binding, independent of resolution and lock identity.
        #[serde(default)]
        alias: Option<ImportAlias>,
        /// 1-based line.
        line: usize,
    },
    /// `export <decl>`
    Export {
        /// Decorators attached to this export.
        decorators: Vec<Decorator>,
        /// Exported inner item.
        item: Box<Item>,
        /// 1-based line.
        line: usize,
    },
    /// `type Name<T> = TypeExpr`
    TypeDecl(TypeDecl),
    /// `enum Name<T> { Variant(T1, T2) }`
    EnumDecl(EnumDecl),
    /// `fn name<T>(params): ret { body }`
    FnDecl(FnDecl),
    /// `extern fn name(params): ret`
    ExternDecl(ExternDecl),
    /// `test "name" [for pat in expr] { body }`
    TestDecl(TestDecl),
    /// `prove "name" { body }`
    ProveDecl(ProveDecl),
    /// Top-level executable statement (entry file only, `S-PKG-4`).
    Stmt(Stmt),
}

/// `type Name<...> = TypeExpr`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeDecl {
    /// Decorators such as `@pack` or `@align(16)`.
    pub decorators: Vec<Decorator>,
    /// Declared type name.
    pub name: String,
    /// Generic type/value parameters.
    pub tparams: Vec<TypeParam>,
    /// Right-hand type expression.
    pub ty: TypeExpr,
    /// 1-based line.
    pub line: usize,
}

/// Generic parameter `T` or `size: int`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeParam {
    /// Parameter name.
    pub name: String,
    /// Optional value-parameter type (`int`, `float`, `text`, `bool`).
    pub value_ty: Option<TypeExpr>,
}

/// `enum Name<...> { ... }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnumDecl {
    /// Decorators.
    pub decorators: Vec<Decorator>,
    /// Enum name.
    pub name: String,
    /// Generic type parameters.
    pub tparams: Vec<TypeParam>,
    /// Enum variants.
    pub variants: Vec<Variant>,
    /// 1-based line.
    pub line: usize,
}

/// Single enum variant `Circle(float)` or `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variant {
    /// Variant name.
    pub name: String,
    /// Payload types.
    pub fields: Vec<TypeExpr>,
    /// 1-based line.
    pub line: usize,
}

/// `fn name<...>(params): ret { body }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FnDecl {
    /// Leading `///` doc lines.
    pub doc: Vec<String>,
    /// Decorators.
    pub decorators: Vec<Decorator>,
    /// Function name.
    pub name: String,
    /// Generic parameters.
    pub tparams: Vec<TypeParam>,
    /// Parameter list.
    pub params: Vec<Param>,
    /// Optional return specification.
    pub ret: Option<RetType>,
    /// Function body block.
    pub body: Block,
    /// 1-based start line.
    pub line: usize,
    /// 1-based closing brace line.
    pub end_line: usize,
}

/// `extern fn name(params): ret`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternDecl {
    /// Decorators (must include `@allow_unsafe`).
    pub decorators: Vec<Decorator>,
    /// External C symbol name.
    pub name: String,
    /// Parameter list.
    pub params: Vec<Param>,
    /// Optional return type.
    pub ret: Option<RetType>,
    /// 1-based line.
    pub line: usize,
}

/// Function return type specification `: [yield] T [or E]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetType {
    /// True for generator return `: yield T`.
    pub is_yield: bool,
    /// Success / yielded type.
    pub ok_ty: TypeExpr,
    /// Optional error type (`or E`).
    pub err_ty: Option<TypeExpr>,
}

/// Function parameter (`...rest: T[]` or `[mut] pat[?]: T [= default]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Param {
    /// True for rest parameter `...xs: T[]`.
    pub is_rest: bool,
    /// True for mutable parameter `mut x: T`.
    pub is_mut: bool,
    /// Binding pattern.
    pub pat: Pattern,
    /// True for optional parameter `x?: T`.
    pub optional: bool,
    /// Declared parameter type.
    pub ty: TypeExpr,
    /// Optional default expression.
    pub default: Option<Expr>,
    /// 1-based line.
    pub line: usize,
}

/// `test "name" [for pat in expr] { body }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestDecl {
    /// Leading `///` doc lines.
    pub doc: Vec<String>,
    /// Decorators (`@doc`, `@integration`, `@e2e`).
    pub decorators: Vec<Decorator>,
    /// Test display name (may contain `{expr}` interpolation).
    pub name: String,
    /// Optional table-test iterator `(pat, iter_expr)`.
    pub for_each: Option<(Pattern, Expr)>,
    /// Test body.
    pub body: Block,
    /// Exact source byte span for doc recipe extraction (`S-KB-4`).
    pub span: Span,
    /// 1-based line.
    pub line: usize,
}

/// `prove "name" { body }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProveDecl {
    /// Decorators such as `@bound(16)`.
    pub decorators: Vec<Decorator>,
    /// Proof name.
    pub name: String,
    /// Proof body.
    pub body: Block,
    /// 1-based line.
    pub line: usize,
}

/// `{ stmt* }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    /// Statements inside the block.
    pub stmts: Vec<Stmt>,
    /// 1-based opening brace line.
    pub line: usize,
    /// 1-based closing brace line.
    pub end_line: usize,
}

/// Executable statement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Stmt {
    /// `let [mut] pat [: T] = expr`
    Let {
        /// Optional decorators (e.g. `@pin`).
        decorators: Vec<Decorator>,
        /// True when `let mut`.
        is_mut: bool,
        /// Binding pattern.
        pat: Pattern,
        /// Optional explicit type annotation.
        ty: Option<TypeExpr>,
        /// Initializer expression.
        value: Expr,
        /// 1-based line.
        line: usize,
    },
    /// `target (=|+=|-=|*=|/=) value`
    Assign {
        /// Target expression.
        target: Expr,
        /// Assignment operator.
        op: AssignOp,
        /// Right-hand value.
        value: Expr,
        /// 1-based line.
        line: usize,
    },
    /// `if cond { ... } else { ... }`
    If {
        /// Condition expression.
        cond: Expr,
        /// Then branch.
        then_block: Block,
        /// Optional else branch (`If` or `Block`).
        else_branch: Option<ElseBranch>,
        /// 1-based line.
        line: usize,
    },
    /// `return [expr]`
    Return {
        /// Optional return expression.
        value: Option<Expr>,
        /// 1-based line.
        line: usize,
    },
    /// `yield expr`
    Yield {
        /// Yielded value.
        value: Expr,
        /// 1-based line.
        line: usize,
    },
    /// `defer expr`
    Defer {
        /// Deferred cleanup expression.
        expr: Expr,
        /// 1-based line.
        line: usize,
    },
    /// `exit [expr]`
    Exit {
        /// Optional exit message expression.
        message: Option<Expr>,
        /// 1-based line.
        line: usize,
    },
    /// `skip`
    Skip {
        /// 1-based line.
        line: usize,
    },
    /// `stop`
    Stop {
        /// 1-based line.
        line: usize,
    },
    /// Expression statement (including `for` loops and calls).
    Expr {
        /// Expression value.
        expr: Expr,
        /// 1-based line.
        line: usize,
    },
}

/// Statement loops and branches share the current yield destination. A loop
/// used as the value of a binding or another expression has its own collector.
pub fn block_has_yield(block: &Block) -> bool {
    block.stmts.iter().any(statement_yields)
}

fn statement_yields(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Yield { .. } => true,
        Stmt::Expr {
            expr: Expr::For { body, .. },
            ..
        } => block_has_yield(body),
        Stmt::If {
            then_block,
            else_branch,
            ..
        } => {
            block_has_yield(then_block)
                || match else_branch {
                    Some(ElseBranch::Block(b)) => block_has_yield(b),
                    Some(ElseBranch::ElseIf(next)) => statement_yields(next),
                    None => false,
                }
        }
        _ => false,
    }
}

/// Else branch of an `if` statement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ElseBranch {
    /// `else if ...`
    ElseIf(Box<Stmt>),
    /// `else { ... }`
    Block(Block),
}

/// Assignment operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssignOp {
    /// `=`
    Set,
    /// `+=`
    Add,
    /// `-=`
    Sub,
    /// `*=`
    Mul,
    /// `/=`
    Div,
}

/// Binary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinOp {
    /// `||`
    Or,
    /// `&&`
    And,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Rem,
    /// `^`
    Pow,
    /// Integer mask or shift.
    Bit(crate::bitwise::BitOp),
}

/// Unary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnaryOp {
    /// `-x`
    Neg,
    /// `!x`
    Not,
    /// `~x`
    Complement,
}

/// Segment of an interpolated string literal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StrPart {
    /// Literal text fragment.
    Literal(String),
    /// Embedded `{expr}` interpolation.
    Interp(Expr),
}

/// Action on the right side of `or`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OrAction {
    /// `or default_expr`
    Default(Box<Expr>),
    /// `or return [expr]`
    Return(Option<Box<Expr>>),
    /// `or exit [expr]`
    Exit(Option<Box<Expr>>),
    /// `or skip`
    Skip,
    /// `or stop`
    Stop,
}

/// Target of `x is ...`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IsTarget {
    /// `is null`
    Null,
    /// `is Type` or `is Enum.Variant(a, b)`
    Named {
        /// Path segments (1 or 2 identifiers).
        path: Vec<String>,
        /// Optional destructured payload patterns.
        bindings: Vec<Pattern>,
    },
}

impl IndexItem {
    /// Expressions evaluated for one axis, in source order.
    pub fn expressions(&self) -> impl Iterator<Item = &Expr> {
        match self {
            Self::Single(expr) => [Some(expr), None, None],
            Self::Slice {
                start, end, step, ..
            } => [start.as_deref(), end.as_deref(), step.as_deref()],
        }
        .into_iter()
        .flatten()
    }
}

/// Concurrency cap on a `for` loop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapSpec {
    /// `cap auto`
    Auto,
    /// `cap N`
    Fixed(i64),
}

/// Expression node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Expr {
    /// Integer literal with optional unit string.
    Int {
        /// Numeric value.
        value: i64,
        /// A prefixed literal whose high bit represents an unsigned magnitude.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unsigned_pattern: bool,
        /// Optional physical unit text.
        unit: Option<String>,
        /// 1-based line.
        line: usize,
    },
    /// Wide integer literal (> 64-bit signed, up to 512 bits unsigned magnitude).
    WideInt {
        /// Little-endian 64-bit limbs of the unsigned magnitude (`0..2^512`).
        limbs: [u64; 8],
        /// Optional physical unit text.
        unit: Option<String>,
        /// 1-based line.
        line: usize,
    },
    /// Float literal with optional unit string.
    Float {
        /// Numeric value.
        value: f64,
        /// Optional physical unit text.
        unit: Option<String>,
        /// 1-based line.
        line: usize,
    },
    /// Exact base-10 decimal literal (`19.99d`, `10d`).
    Decimal {
        /// Canonical base-10 string without underscores or trailing `d`.
        raw: String,
        /// 1-based line.
        line: usize,
    },
    /// Boolean literal.
    Bool {
        /// Value.
        value: bool,
        /// 1-based line.
        line: usize,
    },
    /// `null` literal.
    Null {
        /// 1-based line.
        line: usize,
    },
    /// Interpolated or plain text literal.
    Str {
        /// Segments.
        parts: Vec<StrPart>,
        /// True when triple-quoted.
        multiline: bool,
        /// 1-based line.
        line: usize,
    },
    /// Identifier reference.
    Ident {
        /// Whether the caller wrote an explicit mutable argument marker.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        mut_arg: bool,
        /// Source token for diagnostics and editor selections.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        span: Option<crate::Span>,
        /// Name.
        name: String,
        /// 1-based line.
        line: usize,
    },
    /// List literal `[a, ...rest, b]`.
    List {
        /// Elements with spread flag `(is_spread, expr)`.
        items: Vec<(bool, Expr)>,
        /// 1-based line.
        line: usize,
    },
    /// Record literal `{ ...base, k: v, shorthand }`.
    Record {
        /// Fields.
        fields: Vec<RecordFieldInit>,
        /// 1-based line.
        line: usize,
    },
    /// Unary operation.
    Unary {
        /// Operator.
        op: UnaryOp,
        /// Operand.
        expr: Box<Expr>,
        /// 1-based line.
        line: usize,
    },
    /// Binary operation.
    Binary {
        /// Operator.
        op: BinOp,
        /// Left operand.
        left: Box<Expr>,
        /// Right operand.
        right: Box<Expr>,
        /// 1-based line.
        line: usize,
    },
    /// Single-line ternary conditional `cond ? then_expr : else_expr`.
    Ternary {
        /// Boolean condition.
        cond: Box<Expr>,
        /// Value when `cond` is true.
        then_expr: Box<Expr>,
        /// Value when `cond` is false.
        else_expr: Box<Expr>,
        /// 1-based line.
        line: usize,
    },
    /// Integer range `a..b` (half-open) or `a..=b` (inclusive).
    Range {
        /// Inclusive start.
        start: Box<Expr>,
        /// End bound (exclusive when `inclusive == false`, inclusive when `inclusive == true`).
        end: Box<Expr>,
        /// True for `a..=b`, false for `a..b`.
        #[serde(default)]
        inclusive: bool,
        /// 1-based line.
        line: usize,
    },
    /// Validation cast `x as T`.
    As {
        /// Input expression.
        expr: Box<Expr>,
        /// Target type.
        ty: TypeExpr,
        /// 1-based line.
        line: usize,
    },
    /// Pattern/type test `x is Target`.
    Is {
        /// Tested expression.
        expr: Box<Expr>,
        /// Pattern target.
        target: IsTarget,
        /// 1-based line.
        line: usize,
    },
    /// Error/optional handler `x or action`.
    Or {
        /// Operator and unparenthesized operand boundaries for a word default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        boundary: Option<std::sync::Arc<crate::word_or::Boundary>>,
        /// Left fallible/optional expression.
        left: Box<Expr>,
        /// Handler action.
        action: OrAction,
        /// 1-based line.
        line: usize,
    },
    /// Pipeline `left |> right` (`a |> f(b)` means `f(a, b)`).
    Pipe {
        /// Left input.
        left: Box<Expr>,
        /// Right call or function expression.
        right: Box<Expr>,
        /// 1-based line.
        line: usize,
    },
    /// Function call `callee(args...)`.
    Call {
        /// Callee expression.
        callee: Box<Expr>,
        /// Arguments `(is_spread, expr)`.
        args: Vec<(bool, Expr)>,
        /// 1-based line.
        line: usize,
    },
    /// Field access `value.field`.
    Field {
        /// Source token for diagnostics and editor selections.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        span: Option<crate::Span>,
        /// Base expression.
        value: Box<Expr>,
        /// Field name.
        field: String,
        /// 1-based line.
        line: usize,
    },
    /// Index or multi-axis slice `a[i, lo:hi]`.
    Index {
        /// Base expression.
        value: Box<Expr>,
        /// Axis index/slice items.
        indices: Vec<IndexItem>,
        /// 1-based line.
        line: usize,
    },
    /// Short function `(x: T) => body`.
    Lambda {
        /// Parameters `(pat, optional_ty)`.
        params: Vec<(Pattern, Option<TypeExpr>)>,
        /// Body expression or block.
        body: LambdaBody,
        /// 1-based line.
        line: usize,
    },
    /// `for` loop expression (4 forms).
    For {
        /// Loop header kind.
        kind: ForKind,
        /// Loop body block.
        body: Block,
        /// 1-based line.
        line: usize,
    },
}

/// Record literal entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RecordFieldInit {
    /// `...expr`
    Spread(Expr),
    /// `name: expr` or shorthand `name`
    Field {
        /// Field name.
        name: String,
        /// Field value expression.
        value: Expr,
    },
}

/// Index or slice item inside `[...]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IndexItem {
    /// Single index `i`.
    Single(Expr),
    /// Slice `lo..hi`, `lo..=hi`, `lo:hi`, or stepped `lo..hi:step` / `lo:hi:step`.
    Slice {
        /// Optional start.
        start: Option<Box<Expr>>,
        /// Optional end.
        end: Option<Box<Expr>>,
        /// Optional step stride (positive or negative; defaults to `+1`, or `-1` when `start > end`).
        #[serde(default)]
        step: Option<Box<Expr>>,
        /// True for `lo..=hi` or `..=hi`.
        #[serde(default)]
        inclusive: bool,
    },
}

/// Body of a short function (`=> expr` or `=> { ... }`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LambdaBody {
    /// Single expression.
    Expr(Box<Expr>),
    /// Block body with explicit `return`.
    Block(Block),
}

/// The four `for` loop forms (`S-CTL-7`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ForKind {
    /// `for pat in iter [cap N|auto]`
    Each {
        /// Loop element binding pattern.
        pat: Pattern,
        /// Iterable expression.
        iter: Box<Expr>,
        /// Optional concurrency cap.
        cap: Option<CapSpec>,
    },
    /// `for cond`
    While(Box<Expr>),
    /// `for { ... }`
    Forever,
}

/// Destructuring binding pattern (`S-VAL-7`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Pattern {
    /// Identifier or `_`.
    Ident(String),
    /// `{ a, b: x = 1, ...rest }`
    Record(Vec<RecPatField>),
    /// `[a, b = 1, ...rest]`
    List(Vec<ListPatItem>),
}

/// Record destructuring field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RecPatField {
    /// `...rest`
    Rest(String),
    /// `field: pat = default`
    Field {
        /// Record field name.
        name: String,
        /// Inner binding pattern.
        pat: Pattern,
        /// Optional default value.
        default: Option<Expr>,
    },
}

/// List destructuring item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ListPatItem {
    /// `...rest`
    Rest(String),
    /// `pat = default`
    Item {
        /// Inner binding pattern.
        pat: Pattern,
        /// Optional default value.
        default: Option<Expr>,
    },
}

/// Type expression (`S-TYP-1` to `S-TYP-35`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TypeExpr {
    /// A mapped declaration before specialization.
    Mapped(Box<crate::mapped::Mapping>),
    /// One exact scalar value with its original source range.
    Literal(LiteralType, Span),
    /// A text dictionary with optional narrower, explicitly declared fields.
    Indexed {
        /// Ordered, canonical named fields.
        fields: Vec<RecordFieldDecl>,
        /// The constraint shared by every present key.
        index: Box<TextIndex>,
    },
    /// Named type with optional generic/unit arguments (`int`, `float<m/s>`, `Page<T, 10>`).
    Named {
        /// 1 or 2 path segments (`Person` or `pkg.Person`).
        path: Vec<String>,
        /// Optional generic/unit arguments.
        args: Vec<TypeArg>,
    },
    /// Record type `{ name: text = "unknown", bio?: text }`.
    Record(Vec<RecordFieldDecl>),
    /// Function type `fn(T1, T2): R [or E]`.
    Fn {
        /// Parameter types.
        params: Vec<TypeExpr>,
        /// Optional return type.
        ret: Option<Box<RetType>>,
    },
    /// List type `T[]`.
    List(Box<TypeExpr>),
    /// Fixed/shaped array `T[N, M]`.
    Array {
        /// Element type.
        elem: Box<TypeExpr>,
        /// Dimensions (`Some(n)` for literal, `None` for `_` or named dim).
        dims: Vec<ArrayDim>,
    },
    /// Optional type `T?`.
    Optional(Box<TypeExpr>),
    /// Range/length limit `T(lo, hi [, "msg"])`.
    Limits {
        /// Base type.
        base: Box<TypeExpr>,
        /// Lower bound (None for `_`).
        lo: Option<LimitBound>,
        /// Upper bound (None for `_`).
        hi: Option<LimitBound>,
        /// Optional custom validation message.
        message: Option<String>,
    },
    /// Custom check `T check(x => cond, "msg")`.
    Check {
        /// Base type.
        base: Box<TypeExpr>,
        /// Bound variable name.
        param: String,
        /// Predicate expression.
        cond: Box<Expr>,
        /// Custom validation message.
        message: String,
    },
    /// Union `A | B`.
    Union(Vec<TypeExpr>),
    /// Intersection `A & B`.
    Intersection(Vec<TypeExpr>),
}

/// Generic or unit argument inside `<...>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TypeArg {
    /// Nested type expression.
    Type(TypeExpr),
    /// Physical unit expression string (e.g. `"m/s^2"`).
    Unit(String),
    /// Integer value argument.
    Int(i64),
    /// Float value argument.
    Float(f64),
    /// Text value argument (e.g. `"EUR"`).
    Text(String),
}

/// Array axis size inside `T[dim, ...]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArrayDim {
    /// Fixed constant size.
    Fixed(usize),
    /// Symbolic or `_` runtime size.
    Named(String),
}

/// Limit bound inside `T(lo, hi)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LimitBound {
    /// Integer bound.
    Int(i64),
    /// Float bound.
    Float(f64),
    /// Symbolic constant name (e.g. generic value param `size`).
    Ident(String),
}

/// A literal type cannot contain an expression evaluated at runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LiteralType {
    /// Exact text.
    Text(String),
    /// Exact signed integer.
    Int(i64),
    /// Exact truth value.
    Bool(bool),
}

/// A text index signature. Its binder does not declare a field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextIndex {
    /// Restrict writes through a mapped view.
    #[serde(default)]
    pub readonly: bool,
    /// Local key name.
    pub binder: String,
    /// Bracketed key range.
    pub span: Span,
    /// First source line.
    pub line: usize,
    /// Permitted type of each present entry.
    pub value: TypeExpr,
}

/// Field declaration inside a record type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordFieldDecl {
    /// Whether a projected field is readonly. Ordinary fields carry no modifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected: Option<bool>,
    /// Original key range including any brackets.
    #[serde(default)]
    pub key_span: Span,
    /// First line of the field key.
    #[serde(default)]
    pub key_line: usize,
    /// Field name.
    pub name: String,
    /// Optional `?` marker.
    pub optional: bool,
    /// Declared type.
    pub ty: TypeExpr,
    /// Optional default expression.
    pub default: Option<Expr>,
}

/// Scalar shapes supported by structural record guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardScalar {
    /// An integer field.
    Int,
    /// A floating-point field.
    Float,
    /// A text field.
    Text,
    /// A Boolean field.
    Bool,
}

impl RecordFieldDecl {
    /// Classify a field for identical structural tests across execution engines.
    pub fn guard_scalar(&self) -> Option<GuardScalar> {
        let TypeExpr::Named { path, args } = &self.ty else {
            return None;
        };
        let [name] = path.as_slice() else { return None };
        if !args.is_empty() {
            return None;
        }
        match name.as_str() {
            "int" => Some(GuardScalar::Int),
            "float" => Some(GuardScalar::Float),
            "text" => Some(GuardScalar::Text),
            "bool" => Some(GuardScalar::Bool),
            _ => None,
        }
    }
}
