use super::*;

#[test]
fn unrelated_lessons_cannot_supply_a_missing_syntax_example() {
    let entry = DocEntry {
        target: "language/unrelated".to_owned(),
        test_name: "unrelated".to_owned(),
        prose: vec!["Print an integer.".to_owned()],
        recipe: "print(1)".to_owned(),
        stdout: "1".to_owned(),
        fingerprint: "abcdefabcdef".to_owned(),
    };
    assert!(render("lesson.prpl", std::slice::from_ref(&entry), false, true).is_err());
    let pages = render("lesson.prpl", &[entry], false, false).unwrap();
    assert!(!pages.contains_key(&PathBuf::from("docs/internals/index.md")));
}

#[test]
fn render_stdlib_catalog_summary_groups_known_and_extra_modules() {
    let (count_one, md_one) = render_stdlib_catalog_summary_for(&["json"]);
    assert_eq!(count_one, 1);
    assert_eq!(md_one, "- **Data & codecs**: `std/json`.\n");

    let (count_two, md_two) = render_stdlib_catalog_summary_for(&["json", "custom_mod"]);
    assert_eq!(count_two, 2);
    assert_eq!(
        md_two,
        "- **Data & codecs**: `std/json`.\n- **More**: `std/custom_mod`.\n"
    );

    let (live_count, live_md) = render_stdlib_catalog_summary();
    assert!(live_count > 10);
    for heading in [
        "- **Data & codecs**:",
        "- **Collections & sync**:",
        "- **System & I/O**:",
        "- **Math & scientific**:",
    ] {
        assert!(
            live_md.contains(heading),
            "missing {heading} in:\n{live_md}"
        );
    }
}

#[test]
fn render_readme_emits_skills_domain_skills_and_stdlib_catalog() {
    let entry = DocEntry {
        target: "00-readme/01-intro".to_owned(),
        test_name: "intro".to_owned(),
        prose: vec!["Run a simple program.".to_owned()],
        recipe: "print(42)".to_owned(),
        stdout: "42".to_owned(),
        fingerprint: "0123456789ab".to_owned(),
    };
    let pages = render("readme.prpl", &[entry], true, false).unwrap();

    for key in [
        "README.md",
        prpl_config::readme::PROGRAMMING_SKILL,
        prpl_config::readme::AGENT_AUTHORING_SKILL,
        prpl_config::readme::AGENT_VERIFY_LOOP_SKILL,
        prpl_config::readme::STDLIB_SKILL,
        "docs/llms.txt",
        prpl_config::readme::FIRST_PROJECT_PATH,
    ] {
        let content = pages
            .get(&PathBuf::from(key))
            .unwrap_or_else(|| panic!("missing rendered file {key}"));
        assert!(!content.trim().is_empty(), "empty rendered file {key}");
    }

    for (path, _) in prpl_config::readme::DOMAIN_SKILLS {
        let content = pages
            .get(&PathBuf::from(path))
            .unwrap_or_else(|| panic!("missing domain skill {path}"));
        assert!(!content.trim().is_empty(), "empty domain skill {path}");
    }

    let stdlib_skill = &pages[&PathBuf::from(prpl_config::readme::STDLIB_SKILL)];
    assert!(stdlib_skill.contains("- **Data & codecs**:"));
    assert!(stdlib_skill.contains("- **Math & scientific**:"));
}
