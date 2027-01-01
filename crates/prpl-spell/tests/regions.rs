//! Test each public spelling scope and the source ranges sent to editors.
use prpl_spell::{SpellChecker, SpellConfig, SpellScope};

#[test]
fn path_exclusions_match_directory_components_and_normalize_windows_separators() {
    let cfg = SpellConfig {
        exclude_paths: [" ", "./generated", "vendor/"].map(String::from).to_vec(),
        ..SpellConfig::default()
    };
    let checker = SpellChecker::new(cfg);
    for path in [
        "generated",
        "generated/a.prpl",
        r"lib\generated\a.prpl",
        "lib/vendor/a.prpl",
    ] {
        assert!(checker.check_prpl(path, "// teh").is_empty(), "{path}");
    }
    for path in [
        "src/a.prpl",
        "ungenerated/a.prpl",
        "lib/generated-files/a.prpl",
    ] {
        assert_eq!(checker.check_prpl(path, "// teh").len(), 1, "{path}");
    }
}

#[test]
fn disabling_one_source_region_preserves_the_other_two() {
    let source = "// performace\n/// performace\nlet performace = 1\n";
    let regions = [("comment", 1, 4), ("doc", 2, 5), ("identifier", 3, 5)];
    for disabled in [Some("comment"), Some("doc"), Some("identifier"), None] {
        let checker = SpellChecker::new(SpellConfig {
            scope: SpellScope {
                check_comments: disabled != Some("comment"),
                check_docs: disabled != Some("doc"),
                check_identifiers: disabled != Some("identifier"),
            },
            ..SpellConfig::default()
        });
        let issues = checker.check_prpl("main.prpl", source);
        let actual: Vec<_> = issues
            .iter()
            .map(|issue| {
                assert_eq!(&source[issue.start..issue.end], "performace");
                assert_eq!(issue.to_diagnostic().code, "W010");
                (issue.kind.as_str(), issue.line, issue.column)
            })
            .collect();
        let expected: Vec<_> = regions
            .into_iter()
            .filter(|(kind, _, _)| Some(*kind) != disabled)
            .collect();
        assert_eq!(actual, expected);
    }
}

#[test]
fn fixing_guide_prose_preserves_inline_code_and_clears_the_issue() {
    let checker = SpellChecker::new(SpellConfig::default());
    let source = "# Guide\n\nCheck performace. Keep `performace`.\n";
    let issues = checker.check_markdown("guide.md", source);
    assert_eq!(issues.len(), 1);
    let issue = &issues[0];
    assert_eq!((issue.line, issue.column), (3, 7));
    assert_eq!(&source[issue.start..issue.end], "performace");
    assert_eq!(issue.suggestions, ["performance"]);
    let (fixed, count) = checker.apply_fixes(source, &issues);
    assert_eq!(count, 1);
    assert_eq!(fixed, "# Guide\n\nCheck performance. Keep `performace`.\n");
    assert!(checker.check_markdown("guide.md", &fixed).is_empty());
}

#[test]
fn respects_exclude_paths_inline_ignores_and_dictionary_file() {
    let mut cfg = SpellConfig {
        exclude_paths: vec!["generated/".to_owned(), "*.gen.prpl".to_owned()],
        ..SpellConfig::default()
    };
    let workspace = prpl_test_support::TempWorkspace::new("spell-dictionary");
    workspace.write_file("project.dict", "# custom words\nkubernetsx\n");
    cfg.dictionary_file = Some("project.dict".to_owned());
    cfg.load_dictionary_file(workspace.path());

    let checker = SpellChecker::new(cfg);
    assert!(
        checker
            .check_prpl("generated/api.prpl", "// teh broken")
            .is_empty()
    );
    assert!(
        checker
            .check_prpl("src/types.gen.prpl", "// teh broken")
            .is_empty()
    );
    let inline = "// prpl-spell:ignore teh\n// teh kubernetsx works\n";
    assert!(checker.check_prpl("src/main.prpl", inline).is_empty());
}

#[test]
fn rejects_shadowing_and_updates_references_inside_interpolations() {
    let checker = SpellChecker::new(SpellConfig::default());
    let conflict = "let performance = 2\nfn score(): int {\n    let performace = 1\n    return performace\n}\n";
    let issues = checker.check_prpl("main.prpl", conflict);
    let error = checker.checked_fixes(conflict, &issues).unwrap_err();
    assert_eq!(error.code, "W010");
    assert!(error.message.contains("performance"));
    assert!(prpl_spell::editor_corrections(conflict, &issues).is_empty());
    assert_eq!(
        checker.apply_fixes(conflict, &issues),
        (conflict.to_owned(), 0)
    );

    let source = "let performace = 2\nprint(performace)\nprint(`performace {performace}`)\n";
    let issues = checker.check_prpl("main.prpl", source);
    let (fixed, count) = checker.checked_fixes(source, &issues).unwrap();
    assert_eq!(count, 3);
    assert_eq!(
        fixed,
        "let performance = 2\nprint(performance)\nprint(`performace {performance}`)\n"
    );
    let actions = prpl_spell::editor_corrections(source, &issues);
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].len(), 3);
}

#[test]
fn accepts_domain_and_english_example_vocabulary_while_catching_typos() {
    let checker = SpellChecker::new(SpellConfig::default());
    for valid in [
        "swing",
        "tilt",
        "luminance",
        "abs",
        "ripple",
        "pounds",
        "neighbour",
        "harbour",
        "colour",
        "argsort",
        "trough",
        "checkbox",
        "kitchen",
        "ctor",
        "denom",
        "readlink",
        "clz",
        "sku",
    ] {
        assert_eq!(checker.check_word(valid), None, "should accept {valid}");
    }
    for typo in [
        "performace",
        "luminnce",
        "swiing",
        "kitchne",
        "desciptor",
        "recieve",
    ] {
        assert!(
            checker.check_word(typo).is_some(),
            "should flag typo {typo}"
        );
    }
}
