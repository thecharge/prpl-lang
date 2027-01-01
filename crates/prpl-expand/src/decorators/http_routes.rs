//! Compile-time expansion for HTTP route and middleware decorators:
//! `@get`, `@post`, `@put`, `@delete`, `@patch`, `@sse`, `@stream`, `@middleware`,
//! wired into `http.app()` with zero runtime closures (`S-DEC-5`, `S-DEC-7`).

use prpl_syntax::ast::{
    BinOp, Block, Decorator, ElseBranch, Expr, FnDecl, Item, LambdaBody, OrAction, Param, Pattern,
    Program, RecordFieldInit, RetType, Stmt, StrPart, TypeExpr,
};
use std::borrow::Cow;

mod body;
mod methods;

const DISPATCH_FN: &str = "__prpl_http_app_dispatch";
const ROUTER_VAR: &str = "__prpl_http_router";

#[derive(Clone, Copy, PartialEq, Eq)]
enum RouteKind {
    Normal,
    Sse,
    Stream,
}

struct RouteEntry {
    method: String,
    path: String,
    fn_name: String,
    kind: RouteKind,
    body_ty: Option<String>,
    params_ty: Option<String>,
    line: usize,
}

struct MiddlewareEntry {
    prefix: Option<String>,
    fn_name: String,
    line: usize,
}

/// Lower `@get`/`@post`/`@put`/`@delete`/`@patch`/`@sse`/`@stream`/`@middleware`
/// decorators into a static `http.Router` and `__prpl_http_app_dispatch(req)` handler.
pub fn lower_http_routes(program: &Program) -> Cow<'_, Program> {
    let mut routes = Vec::new();
    let mut middlewares = Vec::new();
    for item in &program.items {
        collect_item_decorators(item, &mut routes, &mut middlewares);
    }
    if routes.is_empty() && middlewares.is_empty() {
        return Cow::Borrowed(program);
    }
    let mut out = program.clone();
    let has_global_mw = middlewares.iter().any(|m| m.prefix.is_none());
    let openapi_routes: Vec<super::openapi::OpenApiRoute<'_>> = routes
        .iter()
        .map(|r| super::openapi::OpenApiRoute {
            method: &r.method,
            path: &r.path,
            operation_id: &r.fn_name,
            is_sse: r.kind == RouteKind::Sse,
            is_stream: r.kind == RouteKind::Stream,
            body_schema: r.body_ty.as_deref().map(|name| body::schema(program, name)),
            success_status: infer_route_success_status(program, &r.fn_name),
            has_middleware: route_matches_middleware(&r.path, &middlewares),
        })
        .collect();
    for item in &mut out.items {
        strip_and_instrument_http(item, &routes, &middlewares);
        rewrite_item_http_app(item, &openapi_routes, has_global_mw);
    }
    let anchor_line = routes
        .first()
        .map(|r| r.line)
        .or_else(|| middlewares.first().map(|m| m.line))
        .unwrap_or(1);
    if !routes.is_empty() {
        let insert_at = out
            .items
            .iter()
            .take_while(|it| matches!(it, Item::Use { .. }))
            .count();
        out.items
            .insert(insert_at, build_router_item(&routes, anchor_line));
    }
    out.items.push(Item::FnDecl(build_dispatch_fn(
        program,
        &routes,
        &middlewares,
        anchor_line,
    )));
    Cow::Owned(out)
}

fn is_http_decorator(name: &str) -> bool {
    matches!(
        name,
        "get"
            | "post"
            | "put"
            | "delete"
            | "patch"
            | "sse"
            | "stream"
            | "middleware"
            | "group"
            | "validate"
    )
}

fn ident_arg(args: &[Expr], idx: usize) -> Option<String> {
    let Expr::Ident { name, .. } = args.get(idx)? else {
        return None;
    };
    Some(name.clone())
}

fn join_group_path(group: Option<&str>, path: &str) -> String {
    let Some(prefix) = group else {
        return path.to_owned();
    };
    let clean_pre = prefix.trim_end_matches('/');
    if path == "/" {
        return if clean_pre.is_empty() {
            "/".to_owned()
        } else {
            clean_pre.to_owned()
        };
    }
    let clean_path = path.trim_start_matches('/');
    format!("{clean_pre}/{clean_path}")
}

fn string_arg(args: &[Expr], idx: usize) -> Option<String> {
    let Expr::Str { parts, .. } = args.get(idx)? else {
        return None;
    };
    let mut text = String::new();
    for part in parts {
        let StrPart::Literal(chunk) = part else {
            return None;
        };
        text.push_str(chunk);
    }
    Some(text)
}

fn collect_item_decorators(
    item: &Item,
    routes: &mut Vec<RouteEntry>,
    middlewares: &mut Vec<MiddlewareEntry>,
) {
    let (fd, outer): (&FnDecl, &[Decorator]) = match item {
        Item::FnDecl(fd) => (fd, &[]),
        Item::Export {
            decorators,
            item: inner,
            ..
        } => match inner.as_ref() {
            Item::FnDecl(fd) => (fd, decorators),
            _ => return,
        },
        _ => return,
    };
    let mut group: Option<String> = None;
    let mut body_ty: Option<String> = None;
    let mut params_ty: Option<String> = None;
    for dec in outer.iter().chain(&fd.decorators) {
        if dec.name == "group" {
            group = string_arg(&dec.args, 0);
        } else if dec.name == "validate" {
            body_ty = ident_arg(&dec.args, 0);
            params_ty = ident_arg(&dec.args, 1);
        }
    }
    let meta = RouteMeta {
        fn_name: &fd.name,
        group: group.as_deref(),
        body_ty: body_ty.as_deref(),
        params_ty: params_ty.as_deref(),
    };
    for dec in outer.iter().chain(&fd.decorators) {
        classify_decorator(dec, &meta, routes, middlewares);
    }
}

struct RouteMeta<'a> {
    fn_name: &'a str,
    group: Option<&'a str>,
    body_ty: Option<&'a str>,
    params_ty: Option<&'a str>,
}

fn classify_decorator(
    dec: &Decorator,
    meta: &RouteMeta<'_>,
    routes: &mut Vec<RouteEntry>,
    middlewares: &mut Vec<MiddlewareEntry>,
) {
    if dec.name == "middleware" {
        let raw_prefix = string_arg(&dec.args, 0);
        let prefix = match (meta.group, raw_prefix) {
            (Some(g), Some(p)) => Some(join_group_path(Some(g), &p)),
            (Some(g), None) => Some(g.to_owned()),
            (None, p) => p,
        };
        middlewares.push(MiddlewareEntry {
            prefix,
            fn_name: meta.fn_name.to_owned(),
            line: dec.line,
        });
        return;
    }
    let (method, path, kind) = match dec.name.as_str() {
        "get" => (
            "GET".to_owned(),
            string_arg(&dec.args, 0),
            RouteKind::Normal,
        ),
        "post" => (
            "POST".to_owned(),
            string_arg(&dec.args, 0),
            RouteKind::Normal,
        ),
        "put" => (
            "PUT".to_owned(),
            string_arg(&dec.args, 0),
            RouteKind::Normal,
        ),
        "delete" => (
            "DELETE".to_owned(),
            string_arg(&dec.args, 0),
            RouteKind::Normal,
        ),
        "patch" => (
            "PATCH".to_owned(),
            string_arg(&dec.args, 0),
            RouteKind::Normal,
        ),
        "sse" => ("GET".to_owned(), string_arg(&dec.args, 0), RouteKind::Sse),
        "stream" => {
            if dec.args.len() >= 2 {
                let m = string_arg(&dec.args, 0).unwrap_or_else(|| "GET".to_owned());
                (m, string_arg(&dec.args, 1), RouteKind::Stream)
            } else {
                (
                    "GET".to_owned(),
                    string_arg(&dec.args, 0),
                    RouteKind::Stream,
                )
            }
        }
        _ => return,
    };
    if let Some(path) = path {
        routes.push(RouteEntry {
            method,
            path: join_group_path(meta.group, &path),
            fn_name: meta.fn_name.to_owned(),
            kind,
            body_ty: meta.body_ty.map(str::to_owned),
            params_ty: meta.params_ty.map(str::to_owned),
            line: dec.line,
        });
    }
}

fn auto_span_name(
    fn_name: &str,
    routes: &[RouteEntry],
    middlewares: &[MiddlewareEntry],
) -> Option<String> {
    if let Some(r) = routes.iter().find(|r| r.fn_name == fn_name) {
        return Some(format!("http.{} {}", r.method, r.path));
    }
    middlewares
        .iter()
        .find(|m| m.fn_name == fn_name)
        .map(|m| format!("http.middleware.{}", m.fn_name))
}

fn strip_and_instrument_http(
    item: &mut Item,
    routes: &[RouteEntry],
    middlewares: &[MiddlewareEntry],
) {
    let fd = match item {
        Item::FnDecl(fd) => fd,
        Item::Export {
            decorators,
            item: inner,
            ..
        } => {
            decorators.retain(|d| !is_http_decorator(&d.name));
            let Item::FnDecl(fd) = inner.as_mut() else {
                return;
            };
            fd
        }
        _ => return,
    };
    let had_http = fd.decorators.iter().any(|d| is_http_decorator(&d.name));
    let has_span = fd.decorators.iter().any(|d| d.name == "span");
    fd.decorators.retain(|d| !is_http_decorator(&d.name));
    if had_http
        && !has_span
        && let Some(span_label) = auto_span_name(&fd.name, routes, middlewares)
    {
        fd.decorators.push(Decorator {
            name: "span".to_owned(),
            args: vec![str_lit(&span_label, fd.line)],
            line: fd.line,
        });
    }
}

fn ident(name: &str, line: usize) -> Expr {
    Expr::Ident {
        mut_arg: false,
        span: None,
        name: name.to_owned(),
        line,
    }
}

fn str_lit(value: &str, line: usize) -> Expr {
    Expr::Str {
        parts: vec![StrPart::Literal(value.to_owned())],
        multiline: false,
        line,
    }
}

fn field_access(base: Expr, field: &str, line: usize) -> Expr {
    Expr::Field {
        span: None,
        value: Box::new(base),
        field: field.to_owned(),
        line,
    }
}

fn call_expr(callee: Expr, args: Vec<Expr>, line: usize) -> Expr {
    Expr::Call {
        callee: Box::new(callee),
        args: args.into_iter().map(|a| (false, a)).collect(),
        line,
    }
}

fn build_router_item(routes: &[RouteEntry], line: usize) -> Item {
    let items = routes
        .iter()
        .map(|r| (false, str_lit(&format!("{} {}", r.method, r.path), r.line)))
        .collect();
    let init = call_expr(
        field_access(ident("http", line), "Router", line),
        vec![Expr::List { items, line }],
        line,
    );
    Item::Stmt(Stmt::Let {
        decorators: Vec::new(),
        is_mut: false,
        pat: Pattern::Ident(ROUTER_VAR.to_owned()),
        ty: None,
        value: init,
        line,
    })
}

fn build_middleware_stmt(mw: &MiddlewareEntry) -> Stmt {
    let line = mw.line;
    let call_mw = call_expr(ident(&mw.fn_name, line), vec![ident("req", line)], line);
    let check_block = vec![
        Stmt::Let {
            decorators: Vec::new(),
            is_mut: false,
            pat: Pattern::Ident("__mw".to_owned()),
            ty: None,
            value: call_mw,
            line,
        },
        Stmt::If {
            cond: Expr::Binary {
                op: BinOp::Ne,
                left: Box::new(ident("__mw", line)),
                right: Box::new(Expr::Null { line }),
                line,
            },
            then_block: Block {
                stmts: vec![Stmt::Return {
                    value: Some(ident("__mw", line)),
                    line,
                }],
                line,
                end_line: line,
            },
            else_branch: None,
            line,
        },
    ];
    let Some(prefix) = &mw.prefix else {
        return Stmt::If {
            cond: Expr::Bool { value: true, line },
            then_block: Block {
                stmts: check_block,
                line,
                end_line: line,
            },
            else_branch: None,
            line,
        };
    };
    let clean = prefix.trim_end_matches("/**").trim_end_matches('/');
    let starts = call_expr(
        field_access(
            field_access(ident("req", line), "path", line),
            "starts_with",
            line,
        ),
        vec![str_lit(&format!("{clean}/"), line)],
        line,
    );
    Stmt::If {
        cond: Expr::Binary {
            op: BinOp::Or,
            left: Box::new(Expr::Binary {
                op: BinOp::Eq,
                left: Box::new(field_access(ident("req", line), "path", line)),
                right: Box::new(str_lit(clean, line)),
                line,
            }),
            right: Box::new(starts),
            line,
        },
        then_block: Block {
            stmts: check_block,
            line,
            end_line: line,
        },
        else_branch: None,
        line,
    }
}

fn make_validate_stmt(
    req_var: &str,
    field: &str,
    ty_name: &str,
    err_msg: &str,
    line: usize,
) -> Stmt {
    let target = Expr::As {
        expr: Box::new(field_access(ident(req_var, line), field, line)),
        ty: TypeExpr::Named {
            path: vec![ty_name.to_owned()],
            args: Vec::new(),
        },
        line,
    };
    let bad_req = call_expr(
        field_access(ident("http", line), "json", line),
        vec![
            Expr::Int {
                unsigned_pattern: false,
                value: 400,
                unit: None,
                line,
            },
            Expr::Record {
                fields: vec![RecordFieldInit::Field {
                    name: "error".to_owned(),
                    value: str_lit(err_msg, line),
                }],
                line,
            },
        ],
        line,
    );
    Stmt::Let {
        decorators: Vec::new(),
        is_mut: false,
        pat: Pattern::Ident(format!("__v_{field}")),
        ty: None,
        value: Expr::Or {
            boundary: None,
            left: Box::new(target),
            action: OrAction::Return(Some(Box::new(bad_req))),
            line,
        },
        line,
    }
}

fn push_validated_field(
    stmts: &mut Vec<Stmt>,
    cur_arg: &str,
    field: &str,
    ty: &str,
    err_msg: &str,
    line: usize,
) -> String {
    let out_name = format!("__arg_{field}");
    let val_var = format!("__v_{field}");
    stmts.push(make_validate_stmt(cur_arg, field, ty, err_msg, line));
    stmts.push(Stmt::Let {
        decorators: Vec::new(),
        is_mut: false,
        pat: Pattern::Ident(out_name.clone()),
        ty: None,
        value: Expr::Record {
            fields: vec![
                RecordFieldInit::Spread(ident(cur_arg, line)),
                RecordFieldInit::Field {
                    name: field.to_owned(),
                    value: ident(&val_var, line),
                },
            ],
            line,
        },
        line,
    });
    out_name
}

fn build_route_branch(program: &Program, idx: usize, route: &RouteEntry) -> Stmt {
    let line = route.line;
    let has_params = route.path.contains(':') || route.path.contains("**");
    let req_expr = if has_params {
        call_expr(
            field_access(ident("http", line), "with_params", line),
            vec![ident("req", line), str_lit(&route.path, line)],
            line,
        )
    } else {
        ident("req", line)
    };
    let mut branch_stmts = vec![Stmt::Let {
        decorators: Vec::new(),
        is_mut: false,
        pat: Pattern::Ident("__arg".to_owned()),
        ty: None,
        value: req_expr,
        line,
    }];
    let mut cur_arg = "__arg".to_owned();
    if let Some(bt) = &route.body_ty {
        body::guard_fields(program, bt, line, &mut branch_stmts);
        let msg = prpl_diag::runtime::INVALID_HTTP_BODY;
        cur_arg = push_validated_field(&mut branch_stmts, &cur_arg, "body", bt, msg, line);
    }
    if let Some(pt) = &route.params_ty {
        cur_arg = push_validated_field(
            &mut branch_stmts,
            &cur_arg,
            "params",
            pt,
            "invalid route params",
            line,
        );
    }
    let raw_res = call_expr(
        ident(&route.fn_name, line),
        vec![ident(&cur_arg, line)],
        line,
    );
    let final_res = match route.kind {
        RouteKind::Normal => raw_res,
        RouteKind::Sse => call_expr(
            field_access(ident("http", line), "sse", line),
            vec![raw_res],
            line,
        ),
        RouteKind::Stream => call_expr(
            field_access(ident("http", line), "stream", line),
            vec![raw_res],
            line,
        ),
    };
    branch_stmts.push(Stmt::Return {
        value: Some(final_res),
        line,
    });
    Stmt::If {
        cond: Expr::Binary {
            op: BinOp::Eq,
            left: Box::new(ident("__idx", line)),
            right: Box::new(Expr::Int {
                unsigned_pattern: false,
                value: i64::try_from(idx).unwrap_or(i64::MAX),
                unit: None,
                line,
            }),
            line,
        },
        then_block: Block {
            stmts: branch_stmts,
            line,
            end_line: line,
        },
        else_branch: None,
        line,
    }
}

fn build_dispatch_fn(
    program: &Program,
    routes: &[RouteEntry],
    middlewares: &[MiddlewareEntry],
    line: usize,
) -> FnDecl {
    let mut stmts = Vec::new();
    for mw in middlewares {
        stmts.push(build_middleware_stmt(mw));
    }
    if !routes.is_empty() {
        let lookup = call_expr(
            field_access(ident("http", line), "route", line),
            vec![
                ident(ROUTER_VAR, line),
                field_access(ident("req", line), "method", line),
                field_access(ident("req", line), "path", line),
            ],
            line,
        );
        stmts.push(Stmt::Let {
            decorators: Vec::new(),
            is_mut: false,
            pat: Pattern::Ident("__idx".to_owned()),
            ty: None,
            value: lookup,
            line,
        });
        for (idx, route) in routes.iter().enumerate() {
            stmts.push(build_route_branch(program, idx, route));
        }
        methods::append_mismatch(&mut stmts, routes, line);
    }
    stmts.push(Stmt::Return {
        value: Some(not_found_response(line)),
        line,
    });
    let record_ty = TypeExpr::Named {
        path: vec!["record".to_owned()],
        args: Vec::new(),
    };
    FnDecl {
        doc: Vec::new(),
        decorators: Vec::new(),
        name: DISPATCH_FN.to_owned(),
        tparams: Vec::new(),
        params: vec![Param {
            is_rest: false,
            is_mut: false,
            pat: Pattern::Ident("req".to_owned()),
            optional: false,
            ty: record_ty.clone(),
            default: None,
            line,
        }],
        ret: Some(RetType {
            is_yield: false,
            ok_ty: record_ty,
            err_ty: None,
        }),
        body: Block {
            stmts,
            line,
            end_line: line,
        },
        line,
        end_line: line,
    }
}

fn not_found_response(line: usize) -> Expr {
    call_expr(
        field_access(ident("http", line), "json", line),
        vec![
            Expr::Int {
                unsigned_pattern: false,
                value: 404,
                unit: None,
                line,
            },
            Expr::Record {
                fields: vec![RecordFieldInit::Field {
                    name: "error".to_owned(),
                    value: str_lit("not found", line),
                }],
                line,
            },
        ],
        line,
    )
}

fn rewrite_item_http_app(
    item: &mut Item,
    routes: &[super::openapi::OpenApiRoute<'_>],
    has_mw: bool,
) {
    match item {
        Item::FnDecl(fd) => rewrite_block(&mut fd.body, routes, has_mw),
        Item::Export { item: inner, .. } => rewrite_item_http_app(inner, routes, has_mw),
        Item::TestDecl(td) => rewrite_block(&mut td.body, routes, has_mw),
        Item::Stmt(stmt) => rewrite_stmt(stmt, routes, has_mw),
        _ => {}
    }
}

fn rewrite_block(block: &mut Block, routes: &[super::openapi::OpenApiRoute<'_>], has_mw: bool) {
    for stmt in &mut block.stmts {
        rewrite_stmt(stmt, routes, has_mw);
    }
}

fn rewrite_stmt(stmt: &mut Stmt, routes: &[super::openapi::OpenApiRoute<'_>], has_mw: bool) {
    match stmt {
        Stmt::Let { value, .. } => rewrite_expr(value, routes, has_mw),
        Stmt::Assign { target, value, .. } => {
            rewrite_expr(target, routes, has_mw);
            rewrite_expr(value, routes, has_mw);
        }
        Stmt::Return { value: Some(v), .. } | Stmt::Yield { value: v, .. } => {
            rewrite_expr(v, routes, has_mw);
        }
        Stmt::Expr { expr, .. } | Stmt::Defer { expr, .. } => rewrite_expr(expr, routes, has_mw),
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            rewrite_expr(cond, routes, has_mw);
            rewrite_block(then_block, routes, has_mw);
            if let Some(eb) = else_branch {
                match eb {
                    ElseBranch::ElseIf(s) => rewrite_stmt(s, routes, has_mw),
                    ElseBranch::Block(b) => rewrite_block(b, routes, has_mw),
                }
            }
        }
        Stmt::Return { value: None, .. }
        | Stmt::Exit { .. }
        | Stmt::Skip { .. }
        | Stmt::Stop { .. } => {}
    }
}

fn is_http_app_call(expr: &Expr) -> Option<usize> {
    let Expr::Call { callee, args, line } = expr else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let Expr::Field { value, field, .. } = callee.as_ref() else {
        return None;
    };
    if field != "app" {
        return None;
    }
    let Expr::Ident { name, .. } = value.as_ref() else {
        return None;
    };
    (name == "http").then_some(*line)
}

fn is_http_openapi_call(expr: &Expr) -> Option<(usize, String, String)> {
    let Expr::Call { callee, args, line } = expr else {
        return None;
    };
    let Expr::Field { value, field, .. } = callee.as_ref() else {
        return None;
    };
    if field != "openapi" {
        return None;
    }
    let Expr::Ident { name, .. } = value.as_ref() else {
        return None;
    };
    if name != "http" {
        return None;
    }
    let title = args
        .first()
        .and_then(|(_, e)| string_arg(std::slice::from_ref(e), 0))
        .unwrap_or_else(|| "PRPL HTTP API".to_owned());
    let version = args
        .get(1)
        .and_then(|(_, e)| string_arg(std::slice::from_ref(e), 0))
        .unwrap_or_else(|| "1.0.0".to_owned());
    Some((*line, title, version))
}

fn rewrite_expr(expr: &mut Expr, routes: &[super::openapi::OpenApiRoute<'_>], has_mw: bool) {
    if let Some(line) = is_http_app_call(expr) {
        *expr = ident(DISPATCH_FN, line);
        return;
    }
    if let Some((line, title, version)) = is_http_openapi_call(expr) {
        let spec = super::openapi::generate_openapi_json(&title, &version, routes, has_mw);
        *expr = Expr::Str {
            parts: vec![StrPart::Literal(spec)],
            multiline: false,
            line,
        };
        return;
    }
    match expr {
        Expr::Call { callee, args, .. } => {
            rewrite_expr(callee, routes, has_mw);
            for (_, arg) in args {
                rewrite_expr(arg, routes, has_mw);
            }
        }
        Expr::Or { left, .. } => rewrite_expr(left, routes, has_mw),
        Expr::Binary { left, right, .. } => {
            rewrite_expr(left, routes, has_mw);
            rewrite_expr(right, routes, has_mw);
        }
        Expr::Field { value, .. } | Expr::Unary { expr: value, .. } => {
            rewrite_expr(value, routes, has_mw);
        }
        Expr::List { items, .. } => {
            for (_, item) in items {
                rewrite_expr(item, routes, has_mw);
            }
        }
        Expr::Record { fields, .. } => {
            for field in fields {
                match field {
                    RecordFieldInit::Spread(e) | RecordFieldInit::Field { value: e, .. } => {
                        rewrite_expr(e, routes, has_mw);
                    }
                }
            }
        }
        Expr::Lambda { body, .. } => match body {
            LambdaBody::Expr(e) => rewrite_expr(e, routes, has_mw),
            LambdaBody::Block(b) => rewrite_block(b, routes, has_mw),
        },
        Expr::For { body, .. } => rewrite_block(body, routes, has_mw),
        Expr::Int { .. }
        | Expr::WideInt { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Str { .. }
        | Expr::Ident { .. }
        | Expr::Ternary { .. }
        | Expr::Range { .. }
        | Expr::As { .. }
        | Expr::Is { .. }
        | Expr::Pipe { .. }
        | Expr::Index { .. } => {}
    }
}

fn route_matches_middleware(route_path: &str, middlewares: &[MiddlewareEntry]) -> bool {
    middlewares.iter().any(|mw| {
        let Some(prefix) = mw.prefix.as_deref() else {
            return true;
        };
        let norm = prefix.trim_end_matches('/');
        if norm.is_empty() {
            return true;
        }
        route_path == norm
            || route_path
                .strip_prefix(norm)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

fn infer_route_success_status(program: &Program, fn_name: &str) -> u16 {
    for item in &program.items {
        let fd = match item {
            Item::FnDecl(f) => Some(f),
            Item::Export { item, .. } => match item.as_ref() {
                Item::FnDecl(f) => Some(f),
                _ => None,
            },
            _ => None,
        };
        if let Some(f) = fd
            && f.name == fn_name
            && let Some(code) = find_success_status_in_block(&f.body)
        {
            return code;
        }
    }
    200
}

fn find_success_status_in_block(block: &Block) -> Option<u16> {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Return { value: Some(e), .. } | Stmt::Expr { expr: e, .. } => {
                if let Some(c) = extract_http_status_code(e) {
                    return Some(c);
                }
            }
            Stmt::If {
                then_block,
                else_branch,
                ..
            } => {
                if let Some(c) = find_success_status_in_block(then_block) {
                    return Some(c);
                }
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => {
                            if let Some(c) = find_success_status_in_block(b) {
                                return Some(c);
                            }
                        }
                        ElseBranch::ElseIf(s) => {
                            if let Stmt::If { then_block: tb, .. } = s.as_ref()
                                && let Some(c) = find_success_status_in_block(tb)
                            {
                                return Some(c);
                            }
                        }
                    }
                }
            }
            Stmt::Let { .. }
            | Stmt::Assign { .. }
            | Stmt::Return { value: None, .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }
    None
}

fn extract_http_status_code(expr: &Expr) -> Option<u16> {
    let Expr::Call { callee, args, .. } = expr else {
        return None;
    };
    let Expr::Field { value, field, .. } = callee.as_ref() else {
        return None;
    };
    if !matches!(value.as_ref(), Expr::Ident { name, .. } if name == "http") {
        return None;
    }
    if !matches!(field.as_str(), "json" | "text" | "html" | "response") {
        return None;
    }
    let Some((_, Expr::Int { value: code, .. })) = args.first() else {
        return None;
    };
    u16::try_from(*code)
        .ok()
        .filter(|&c| (200..300).contains(&c))
}

#[cfg(test)]
mod tests;
