//! Registry completions must cover exactly the current runtime domains.
use prpl_lsp::complete::build_completions_at;
use prpl_stdlib::iso::registry::{COUNTRIES, CURRENCIES};
use std::collections::BTreeMap;

fn labels(access: &str) -> Vec<String> {
    let uri = "file:///test.prpl";
    let source = format!("use `std/iso` as codes\n{access}");
    let docs = BTreeMap::from([(uri.to_string(), source)]);
    build_completions_at(&docs, uri, 1, access.len())
        .into_iter()
        .map(|row| row["label"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn completions_match_registry_in_source_order() {
    let members = labels("codes.");
    assert!(members.iter().any(|key| key == "CountryCode"));
    assert!(members.iter().any(|key| key == "CurrencyCode"));
    assert_eq!(
        labels("codes.CountryCode."),
        COUNTRIES
            .iter()
            .map(|r| r.code.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        labels("codes.CurrencyCode."),
        CURRENCIES
            .iter()
            .map(|r| r.code.as_str())
            .collect::<Vec<_>>()
    );
    assert!(!labels("local.CountryCode.").iter().any(|key| key == "BG"));
}
