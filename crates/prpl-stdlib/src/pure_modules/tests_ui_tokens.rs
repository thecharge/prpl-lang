//! Unit tests for `ui_tokens.rs` edge cases and error paths.

use super::ui_tokens::{DesignTokens, ansi_style, strip_ansi};

#[test]
fn dtcg_errors_arrays_objects_and_ansi_edges() {
    for bad in [
        "not json",
        "123",
        r#"{"$value": 1}"#,
        r#"{"a":{"$value":"{missing}"}}"#,
    ] {
        assert!(DesignTokens::from_json(bad).is_err());
    }

    let doc = r#"{
        "$meta": "ignored",
        "n": { "$value": 42 },
        "arr": { "$value": ["{n}", "{bad{brace}", "{}"] },
        "obj": { "$value": { "k": "{n}" } },
        "raw_non_obj": 99
    }"#;
    let dt = DesignTokens::from_json(doc).expect("valid dtcg");
    assert_eq!(dt.keys(), vec!["arr", "n", "obj"]);
    assert_eq!(dt.resolve_str("n").as_deref(), Some("42"));
    assert_eq!(dt.resolve_str("missing"), None);
    assert!(dt.to_css_vars().contains("--n: 42;"));
    assert_eq!(
        dt.get("obj").expect("obj").value["k"],
        serde_json::json!(42)
    );
    assert_eq!(dt.get("arr").expect("arr").value[0], serde_json::json!(42));
    assert_eq!(
        dt.get("arr").expect("arr").value[1],
        serde_json::json!("{bad{brace}")
    );

    assert_eq!(ansi_style("x", "bg:#010203"), "\x1b[48;2;1;2;3mx\x1b[0m");
    assert_eq!(ansi_style("x", "#123 unknown bg:#zzzzzz"), "x");
    assert_eq!(strip_ansi("\x1b]0;title\x1b\\ok\x1b[31"), "ok");
}
