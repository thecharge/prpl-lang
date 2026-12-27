//! Compare the text upper bound with a linear reference.
#[test]
fn text_upper_bound_matches_a_linear_count() {
    for words in [
        vec!["a", "b", "d", "f"],
        vec!["a", "a", "a", "b", "c", "d", "d", "é"],
        vec![],
    ] {
        let values: Vec<String> = words.iter().map(ToString::to_string).collect();
        for target in ["", "a", "b", "c", "d", "e", "f", "g", "é", "я"] {
            let expected = i64::try_from(words.iter().filter(|v| **v <= target).count()).unwrap();
            assert_eq!(
                prpl_stdlib::search::upper_bound_str(&values, target),
                expected,
                "{target} / {values:?}"
            );
        }
    }
}
