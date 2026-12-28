use super::{MiddlewareEntry, infer_route_success_status, route_matches_middleware};
use prpl_syntax::parse;

#[test]
fn expands_post_delete_and_openapi_status_codes() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-expand/tests_expands_post_delete_and_openapi_status_codes.prpl"
    ));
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
