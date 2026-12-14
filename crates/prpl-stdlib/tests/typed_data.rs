//! End-to-end checks for the typed document codecs.
use prpl_stdlib::data::{decode, encode};
use serde_json::json;

#[test]
fn quoted_table_cells_round_trip_without_guessing_their_types() {
    for (name, sep) in [("csv", ","), ("tsv", "\t"), ("psv", "|")] {
        let row = json!([{"id": "00042", "name": format!("north{sep}\"east\"\r\nwest")}]);
        let text = encode(&row, name).unwrap();
        assert_eq!(decode(&text, name).unwrap(), row);
        for bad in [
            format!("a{sep}a\nx{sep}y"),
            format!("a{sep}b\nx"),
            "a\n\"unterminated".to_owned(),
            "a\n\"x\"suffix".to_owned(),
        ] {
            assert!(decode(&bad, name).is_err(), "{bad}");
        }
        assert!(encode(&json!([{"x": []}]), name).is_err());
    }
}

#[test]
fn empty_lists_and_nested_documents_preserve_their_shapes() {
    for name in ["csv", "tsv", "psv", "jsonl", "json", "yaml"] {
        let empty = json!([]);
        assert_eq!(decode(&encode(&empty, name).unwrap(), name).unwrap(), empty);
    }
    let nested = json!([{"count": 9_007_199_254_740_993_i64, "items": [null, true, "001"]}]);
    for name in ["jsonl", "json", "yaml"] {
        assert_eq!(
            decode(&encode(&nested, name).unwrap(), name).unwrap(),
            nested
        );
    }
    assert!(decode("{}\n\n{}", "jsonl").is_err());
    assert!(decode("a: [", "yaml").is_err());
    assert!(decode("name: first\nname: second", "yaml").is_err());
    assert!(decode("[] {}", "json").is_err());
    assert!(encode(&nested, "unknown").is_err());
}

#[test]
fn table_headers_and_scalar_cells_follow_the_document_contract() {
    for format in ["csv", "psv", "tsv"] {
        for rows in [json!([{}]), json!([{"": 1}])] {
            assert_eq!(
                encode(&rows, format).unwrap_err(),
                "expected nonempty column names"
            );
        }
        let rows = json!([{"empty":null,"count":-7,"flag":true}]);
        let text = encode(&rows, format).unwrap();
        assert_eq!(
            decode(&text, format).unwrap(),
            json!([{"empty":"","count":"-7","flag":"true"}])
        );
    }
}

#[test]
fn data_module_exposes_both_fallible_codecs() {
    let members = prpl_stdlib::std_module_members("data");
    for (name, output) in [("parse", "Data"), ("format", "text")] {
        let member = members.iter().find(|member| member.name == name).unwrap();
        assert!(
            member
                .signature
                .ends_with(&format!(": {output} or ValidationError"))
        );
    }
}
