#![forbid(unsafe_code)]

//! Focused mutation-killing integration tests for `crates/prpl-expand`:
//! HTTP route lowering, middleware matching, status code inference,
//! validated body JSON schema bounds, and `OpenAPI` 3.1 generation.

use prpl_expand::{DecoratorBudget, expand_decorators};
use prpl_syntax::ast::{Expr, Item, Program, Stmt, StrPart};
use prpl_syntax::parse;
use serde_json::Value;

fn expand_program(src: &str, file: &str) -> Program {
    let parsed = parse(src, file);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let expanded = expand_decorators(&parsed.program, DecoratorBudget::default(), file);
    assert!(
        expanded.diags.is_empty(),
        "expand diags: {:?}",
        expanded.diags
    );
    expanded.program
}

fn find_fn_return_expr<'a>(program: &'a Program, fn_name: &str) -> &'a Expr {
    for item in &program.items {
        let fd = match item {
            Item::FnDecl(fd) => Some(fd),
            Item::Export { item, .. } => match item.as_ref() {
                Item::FnDecl(fd) => Some(fd),
                _ => None,
            },
            _ => None,
        };
        if let Some(fd) = fd
            && fd.name == fn_name
            && let Some(Stmt::Return {
                value: Some(expr), ..
            }) = fd.body.stmts.last()
        {
            return expr;
        }
    }
    panic!("function `{fn_name}` with return expression not found");
}

fn extract_openapi_json(program: &Program, fn_name: &str) -> Value {
    let expr = find_fn_return_expr(program, fn_name);
    let Expr::Str { parts, .. } = expr else {
        panic!("expected rewritten http.openapi string literal, got {expr:?}");
    };
    let [StrPart::Literal(raw)] = parts.as_slice() else {
        panic!("expected single literal string part, got {parts:?}");
    };
    serde_json::from_str(raw).expect("valid OpenAPI JSON")
}

#[test]
fn rewrites_http_app_and_openapi_without_middleware() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/mutation_kill_expand_rewrites_http_app_and_openapi_without_middleware.prpl"
    ));
    let program = expand_program(src, "public_api.prpl");

    // Verify `rewrite_item_http_app` rewrote `http.app()` to `__prpl_http_app_dispatch`.
    let app_expr = find_fn_return_expr(&program, "app_entry");
    assert!(
        matches!(app_expr, Expr::Ident { name, .. } if name == "__prpl_http_app_dispatch"),
        "expected __prpl_http_app_dispatch, got {app_expr:?}"
    );

    // Verify no security/components and no 401 response when no middleware exists.
    let doc = extract_openapi_json(&program, "spec");
    assert_eq!(doc["openapi"], "3.1.0");
    assert_eq!(doc["info"]["title"], "Public API");
    assert_eq!(doc["info"]["version"], "1.2.3");
    assert!(doc.get("components").is_none());
    assert!(doc.get("security").is_none());

    let get_ping = &doc["paths"]["/ping"]["get"];
    assert_eq!(get_ping["operationId"], "ping");
    assert!(get_ping.get("security").is_none());
    assert!(get_ping["responses"].get("401").is_none());
}

#[test]
fn prefixed_middleware_sets_per_operation_security_and_components_only() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/mutation_kill_expand_prefixed_middleware_sets_per_operation_security_.prpl"
    ));
    let program = expand_program(src, "prefixed_mw.prpl");
    let doc = extract_openapi_json(&program, "spec");

    // Components present (any_middleware = true), top-level security absent (has_global_mw = false).
    assert!(doc["components"]["securitySchemes"]["BasicAuth"].is_object());
    assert!(doc["components"]["securitySchemes"]["BearerAuth"].is_object());
    assert!(doc.get("security").is_none());

    // `/api/users` matches `/api` (not `/admin`), so `any` -> `true`, `all` -> `false`.
    let protected = &doc["paths"]["/api/users"]["get"];
    assert!(protected["responses"].get("401").is_some());
    assert_eq!(
        protected["security"],
        serde_json::json!([{"BasicAuth": []}, {"BearerAuth": []}])
    );

    // `/public` matches neither middleware.
    let public = &doc["paths"]["/public"]["get"];
    assert!(public["responses"].get("401").is_none());
    assert!(public.get("security").is_none());
}

#[test]
fn global_and_prefixed_middleware_sets_top_level_security_only() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/mutation_kill_expand_global_and_prefixed_middleware_sets_top_level_se.prpl"
    ));
    let program = expand_program(src, "global_mw.prpl");
    let doc = extract_openapi_json(&program, "spec");

    // `has_global_mw` uses `any` (true here even though `/admin` has a prefix).
    assert!(doc["components"]["securitySchemes"]["BasicAuth"].is_object());
    assert_eq!(
        doc["security"],
        serde_json::json!([{"BasicAuth": []}, {"BearerAuth": []}])
    );

    // Individual operations inherit global security: 401 present, per-op security omitted.
    let status_op = &doc["paths"]["/status"]["get"];
    assert!(status_op["responses"].get("401").is_some());
    assert!(status_op.get("security").is_none());
}

#[test]
fn root_slash_middleware_matches_non_leading_slash_route() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/mutation_kill_expand_root_slash_middleware_matches_non_leading_slash_.prpl"
    ));
    let program = expand_program(src, "root_mw.prpl");
    let doc = extract_openapi_json(&program, "spec");

    // `prefix = "/"` trims to empty `norm`, so `norm.is_empty()` must return true even for `health`.
    let op = &doc["paths"]["health"]["get"];
    assert!(op["responses"].get("401").is_some());
    assert!(op.get("security").is_some());
}

#[test]
fn status_code_inference_rejects_non_http_non_response_and_300() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/mutation_kill_expand_status_code_inference_rejects_non_http_non_respo.prpl"
    ));
    let program = expand_program(src, "status.prpl");
    let doc = extract_openapi_json(&program, "spec");

    // Non-`http` receiver falls back to 200.
    let non_http_resps = &doc["paths"]["/non_http"]["post"]["responses"];
    assert!(non_http_resps.get("200").is_some());
    assert!(non_http_resps.get("201").is_none());

    // Non-response `http.*` method falls back to 200.
    let non_resp_resps = &doc["paths"]["/non_resp"]["post"]["responses"];
    assert!(non_resp_resps.get("200").is_some());
    assert!(non_resp_resps.get("201").is_none());

    // Status 300 is outside `200..300` and falls back to 200.
    let code_300_resps = &doc["paths"]["/code_300"]["get"]["responses"];
    assert!(code_300_resps.get("200").is_some());
    assert!(code_300_resps.get("300").is_none());

    // Valid `http.json(201, ...)` is inferred as 201.
    let code_201_resps = &doc["paths"]["/code_201"]["post"]["responses"];
    assert!(code_201_resps.get("201").is_some());
}

fn extract_validated_properties(src: &str, file: &str) -> Value {
    let program = expand_program(src, file);
    let doc = extract_openapi_json(&program, "spec");
    doc["paths"]["/items"]["post"]["requestBody"]["content"]["application/json"]["schema"]
        ["properties"]
        .clone()
}

#[test]
fn validated_body_schema_emits_numeric_limits() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/mutation_kill_expand_validated_body_schema_emits_numeric_limits.prpl"
    ));
    let props = extract_validated_properties(src, "body_numeric.prpl");
    assert_eq!(
        props["age"],
        serde_json::json!({"type": "integer", "minimum": 1, "maximum": 120})
    );
    assert_eq!(
        props["score"],
        serde_json::json!({"type": "number", "minimum": 0.5, "maximum": 9.5})
    );
}

#[test]
fn validated_body_schema_emits_string_limits_and_skips_bool_limits() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/mutation_kill_expand_validated_body_schema_emits_string_limits_and_sk.prpl"
    ));
    let props = extract_validated_properties(src, "body_str_bool.prpl");
    assert_eq!(
        props["name"],
        serde_json::json!({"type": "string", "minLength": 2, "maxLength": 32})
    );
    assert_eq!(props["flag"], serde_json::json!({"type": "boolean"}));
}
