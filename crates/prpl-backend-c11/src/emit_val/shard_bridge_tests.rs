use super::*;

#[test]
fn std_bridge_formatting_and_declarations() {
    assert!(is_std_module_bridged("json"));
    assert!(!is_std_module_bridged("unknown_mod"));
    assert_eq!(
        std_method_bridge_name("json", "parse"),
        "prpl_std_json__parse"
    );

    let mut recorded = BTreeSet::new();
    assert_eq!(
        format_std_call(false, &mut recorded, "json", "parse", "1", "av", ", 7"),
        "pv_std_json(\"parse\", 1, av, 7)"
    );
    assert!(recorded.is_empty());
    assert_eq!(
        format_std_call(true, &mut recorded, "custom", "run", "1", "av", ""),
        "pv_std_custom(\"run\", 1, av)"
    );
    assert_eq!(
        format_std_call(true, &mut recorded, "json", "parse", "1", "av", ", 7"),
        "prpl_std_json__parse(1, av, 7)"
    );
    assert_eq!(
        format_std_call(true, &mut recorded, "text", "trim", "1", "av", ""),
        "prpl_std_text__trim(1, av)"
    );
    assert!(recorded.contains(&("json".into(), "parse".into(), true)));
    assert!(recorded.contains(&("text".into(), "trim".into(), false)));
}

#[test]
fn std_bridge_declarations_and_entry_wrappers() {
    let mut recorded = BTreeSet::new();
    recorded.insert(("json".into(), "parse".into(), true));
    recorded.insert(("text".into(), "trim".into(), false));

    let mut decls = String::new();
    emit_shard_std_decls(
        &mut decls,
        &["prpl_std_json__parse(1, av, 7); x_prpl_std_();"],
        &recorded,
    );
    assert!(decls.contains(
        "extern prpl_val_t prpl_std_json__parse(int argc, const prpl_val_t *argv, int line);"
    ));
    assert!(!decls.contains("prpl_std_text__trim"));

    let mut decls_noline = String::new();
    emit_shard_std_decls(
        &mut decls_noline,
        &["prpl_std_text__trim(1, av);"],
        &recorded,
    );
    assert!(
        decls_noline
            .contains("extern prpl_val_t prpl_std_text__trim(int argc, const prpl_val_t *argv);")
    );

    let mut entry = String::new();
    emit_entry_std_bridges(&mut entry, &recorded);
    assert!(entry.contains(
        "prpl_val_t prpl_std_json__parse(int argc, const prpl_val_t *argv, int line) { return pv_std_json(\"parse\", argc, argv, line); }"
    ));
    assert!(entry.contains(
        "prpl_val_t prpl_std_text__trim(int argc, const prpl_val_t *argv) { return pv_std_text(\"trim\", argc, argv); }"
    ));
}

#[test]
fn user_ident_scanner_and_eligibility_matrix() {
    let prefixes = [
        "prpl_v_x",
        "prpl_p_x",
        "prpl_fn_x",
        "prpl_ufn_x",
        "prpl_uv_x",
        "prpl_lam_x",
        "prpl_rec_x",
        "prpl_first_x",
        "prpl_last_x",
        "prpl_member_x",
        "prpl_std_x",
    ];
    for ident in prefixes {
        assert!(is_user_generated_ident(ident), "{ident}");
        let suffix_only = format!("foo_{ident}");
        assert!(!is_user_generated_ident(&suffix_only), "{suffix_only}");
    }
    assert!(!is_user_generated_ident("prpl_other"));

    let mut seen = Vec::new();
    let completed = scan_c_idents(
        "int _a1 = \"pv_bad \\\"str\\\"\" + '\\'' + pv_add(x);",
        |id| {
            seen.push(id.to_owned());
            true
        },
    );
    assert!(completed);
    assert_eq!(seen, vec!["int", "_a1", "pv_add", "x"]);
    assert!(!scan_c_idents("foo bar baz", |id| id != "bar"));

    let cases = [
        (
            "pv_add(prpl_v_a, pv_null()); x_pv_(); x_prpl_(); x_g_prpl_();",
            true,
        ),
        ("pv_unknown_sym(1);", false),
        ("prpl_unknown_sym(1);", false),
        ("g_prpl_unknown_sym;", false),
        ("const char *s = \"pv_unknown_sym\";", true),
    ];
    for (src, expected) in cases {
        assert_eq!(is_shard_eligible(src), expected, "{src}");
    }
}

#[test]
fn bridge_emission_and_fnv_shard_index() {
    let mut used = BTreeSet::new();
    referenced_bridge_syms("prpl_arena_rewind(m); pv_add(a, b, 1); foo();", &mut used);
    assert_eq!(used, BTreeSet::from(["prpl_arena_rewind", "pv_add"]));

    let mut decls = String::new();
    emit_shard_bridge_decls(&mut decls, &used);
    assert!(decls.contains("extern void prpl_rt_prpl_arena_rewind(prpl_arena_mark_t mark);"));
    assert!(decls.contains("#define pv_add prpl_rt_pv_add"));
    assert!(!decls.contains("pv_sub"));

    let mut entry = String::new();
    emit_entry_bridges(&mut entry, &used);
    assert!(entry.contains(
        "void prpl_rt_prpl_arena_rewind(prpl_arena_mark_t mark) { prpl_arena_rewind(mark); }"
    ));
    assert!(entry.contains(
        "prpl_val_t prpl_rt_pv_add(prpl_val_t a, prpl_val_t b, int line) { return pv_add(a, b, line); }"
    ));
    assert!(!entry.contains("pv_sub"));

    assert_eq!(shard_index("alpha", 1024), 43);
    assert_ne!(shard_index("beta", 1024), 43);
}
