use super::{MiddlewareEntry, infer_route_success_status, route_matches_middleware};
use prpl_syntax::parse;

#[test]
fn expands_post_delete_and_openapi_status_codes() {
    let src = r"use `std/http`
type Item = { name: text }
@post(`/items`)
fn create(body: Item): record {
    if body.name == `` { return http.json(400, { err: `empty` }) }
    return http.json(201, { ok: true })
}
@delete(`/items/{id}`)
fn remove(id: int): record { return http.text(204, ``) }
@get(`/page`)
fn page(flag: bool): record { if flag { return http.html(202, `<h1>ok</h1>`) } else { return http.response(203, `ok`) } }
fn else_only(flag: bool): record { if flag { return http.json(400, {}) } else { return http.response(203, `ok`) } }
fn elseif_only(flag: bool): record { if flag { return http.json(400, {}) } else if !flag { return http.html(202, `x`) } }
export fn exported_ok(): record { return http.json(201, {}) }
@get(`/fail`)
fn fail_route(): record { return http.json(500, { err: `boom` }) }
@openapi(`/openapi.json`, `Items`, `1.0`)
fn spec(): record { return {} }";
    let parsed = parse(src, "routes.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    for &(name, want) in &[
        ("create", 201),
        ("remove", 204),
        ("page", 202),
        ("else_only", 203),
        ("elseif_only", 202),
        ("exported_ok", 201),
        ("fail_route", 200),
        ("missing", 200),
    ] {
        assert_eq!(
            infer_route_success_status(&parsed.program, name),
            want,
            "{name}"
        );
    }
    let mw = |p: Option<&str>| {
        [MiddlewareEntry {
            fn_name: "m".into(),
            prefix: p.map(str::to_owned),
            line: 1,
        }]
    };
    assert!(route_matches_middleware("/api", &mw(Some("/api/"))));
    assert!(route_matches_middleware("/api/items", &mw(Some("/api/"))));
    assert!(!route_matches_middleware("/apiv2", &mw(Some("/api/"))));
    assert!(route_matches_middleware("/anything", &mw(None)));
    let expanded = crate::expand_decorators(
        &parsed.program,
        crate::DecoratorBudget::default(),
        "routes.prpl",
    );
    assert!(expanded.diags.is_empty(), "{:?}", expanded.diags);
}
