//! Exercise the settings seen by manifest readers and legacy callers.
use prpl_config::cluster::ClusterConfig;
use prpl_config::compliance::ComplianceConfig;

#[test]
fn empty_cluster_tables_apply_the_documented_defaults() {
    let config: ClusterConfig =
        toml::from_str("[memory]\n[scheduler]\n[otel]\n[stages.worker]\n").unwrap();
    let memory = config.to_app_memory_config(vec!["demo".into()]);
    assert_eq!(memory.backend, "auto");
    assert_eq!(memory.spill, "disk");
    assert_eq!(memory.pointer_bits, 32);
    assert_eq!(memory.mem_limit_wrapped, ["demo"]);
    assert_eq!(config.scheduler.mode, "work_stealing");
    assert_eq!(config.otel.mode, "off");
    assert_eq!(config.stages["worker"].transport, "auto");
}

#[test]
fn compliance_defaults_and_legacy_overrides_follow_each_level() {
    let defaults: ComplianceConfig = toml::from_str("").unwrap();
    assert_eq!(defaults, ComplianceConfig::default());
    assert_eq!(defaults.format, "error");
    assert_eq!(defaults.taint, "error");
    assert_eq!(defaults.secrets, "error");
    assert_eq!(defaults.weak_crypto, "error");
    assert_eq!(
        (
            defaults.max_fn_lines,
            defaults.max_complexity,
            defaults.max_nesting
        ),
        (60, 12, 4)
    );
    assert_eq!(
        (
            defaults.max_file_lines,
            defaults.max_params,
            defaults.max_escape_hatches
        ),
        (1000, 7, 10)
    );
    let strict = defaults.legacy_at_level(3);
    assert_eq!(
        (
            strict.max_fn_lines,
            strict.max_complexity,
            strict.max_nesting,
            strict.max_escape_hatches
        ),
        (50, 10, 3, 3)
    );
    let relaxed = defaults.legacy_at_level(1);
    assert_eq!(relaxed.taint, "warn");
    assert_eq!(
        [
            relaxed.max_fn_lines,
            relaxed.max_complexity,
            relaxed.max_nesting,
            relaxed.max_file_lines,
            relaxed.max_params,
            relaxed.max_escape_hatches
        ],
        [usize::MAX; 6]
    );
    let custom = ComplianceConfig {
        max_fn_lines: 20,
        max_complexity: 8,
        max_nesting: 2,
        max_file_lines: 200,
        max_params: 3,
        max_escape_hatches: 1,
        taint: "off".into(),
        ..defaults
    };
    assert_eq!(custom.legacy_at_level(1), custom);
}

#[test]
fn language_guides_keep_the_executed_program_and_its_output() {
    use prpl_config::lessons::*;
    use std::path::Path;
    let path = LessonManifest::path(Path::new("lessons/calls.prpl"));
    assert_eq!(path, Path::new("lessons/calls.lessons.toml"));
    let recipe = "print(len([1, 2]))";
    let example = verified_example(recipe, "2\n", "lengths", "abc123");
    for expected in [recipe, "2", "lengths", "abc123"] {
        assert!(example.contains(expected));
    }
    assert!(syntax_reference(|_| None).is_err());
    let syntax = syntax_reference(|_| Some(example.clone())).unwrap();
    assert!(syntax.contains(&example));
    assert!(!syntax.contains("@lesson "));
    let builtin = builtin_example("len", "len(xs)", "Count items.", recipe, "2\n");
    let module = module_example("bits", "Combine bits.", "print(bits.or(2, 1))", "3\n");
    let guide = builtin_reference(&builtin, "Record types", "Module list", &module);
    for expected in [
        "len(xs)",
        "Count items.",
        recipe,
        "Record types",
        "Module list",
        "Combine bits.",
        "print(bits.or(2, 1))",
    ] {
        assert!(guide.contains(expected), "{expected}");
    }
}

#[test]
fn manifest_readers_reject_bad_levels_and_preserve_unrelated_versions() {
    use prpl_config::manifest::*;
    let initial = starter_manifest("new_project");
    assert_eq!(default_level(), 1);
    assert_eq!(package_level(&initial), Some(1));
    for level in [0, 1, 2, 3, 4] {
        assert_eq!(
            package_level(&format!("[package]\nlevel={level}")),
            (1..=3).contains(&level).then_some(level)
        );
    }
    assert_eq!(package_level("[package]"), None);
    let source = "[package]\nversion = \"0.1.0\" # release\n[dependencies]\nother = \"0.1.0\"\n";
    let next = update_package_version(source.to_owned(), "0.1.0", "0.2.0").unwrap();
    assert_eq!(next, source.replacen("0.1.0", "0.2.0", 1));
    assert_eq!(
        update_package_version(next.clone(), "0.1.0", "0.2.0"),
        Some(next)
    );
    assert!(update_package_version(source.to_owned(), "0.0.1", "0.2.0").is_none());
    let dep = DepSpec::Simple("1.2.3".into()).detailed();
    assert_eq!(dep.version.as_deref(), Some("1.2.3"));
    assert_eq!(DepSpec::Detailed(Box::new(dep.clone())).detailed(), dep);
}

#[test]
fn release_and_memory_policy_use_explicit_safe_defaults() {
    use prpl_config::manifest::*;
    let release: ReleasePolicy = toml::from_str("").unwrap();
    assert_eq!(release.default_branch, "main");
    assert_eq!(release.release_branches, ["main"]);
    assert_eq!(release.channels, ["stable", "rc", "beta", "alpha"]);
    assert_eq!(release.tag_format, "v{version}");
    assert_eq!(release.auto_version, "compiler");
    assert_eq!(release.changelog, "CHANGELOG.md");
    let memory: MemoryContract = toml::from_str("").unwrap();
    assert_eq!(memory.supported, ["tree", "slab", "auto"]);
    assert!(memory.zero_storage_safe);
    assert_eq!(memory.isolation, "shared_owner_table");
    assert_eq!(memory.spill_policy, "allow");
    assert_eq!(memory.pointer_bits.normalized(), Ok(None));
}

#[test]
fn package_capabilities_default_to_denied() {
    use prpl_config::manifest::Capabilities;
    let caps: Capabilities = toml::from_str("").unwrap();
    assert_eq!(caps.fs, "none");
    assert!(!(caps.net || caps.exec || caps.env || caps.ffi || caps.gpu || caps.stage));
}

#[test]
fn capability_intersections_only_retain_common_operations() {
    use prpl_config::manifest::Capabilities;
    let flags = ["net", "exec", "env", "ffi", "gpu", "stage"];
    let levels = ["none", "read", "write"];
    for (i, left) in levels.iter().enumerate() {
        for (j, right) in levels.iter().enumerate() {
            for name in flags {
                let a: Capabilities =
                    toml::from_str(&format!("fs = \"{left}\"\n{name} = true")).unwrap();
                let b: Capabilities = toml::from_str(&format!("fs = \"{right}\"")).unwrap();
                let common = a.intersection(&b);
                assert_eq!(common.fs, levels[i.min(j)]);
                assert_eq!(common, b.intersection(&a));
                assert_eq!(a.intersection(&a), a);
                assert!(a.permits(name));
                assert!(flags.iter().all(|flag| !common.permits(flag)));
            }
        }
    }
}

#[test]
fn pointer_width_support_matches_numeric_and_text_modes() {
    use prpl_config::manifest::PointerBits;
    for bits in [0, 16, 32, 64, 128] {
        let expected = if matches!(bits, 32 | 64) {
            Ok(Some(bits))
        } else {
            Err(bits.to_string())
        };
        assert_eq!(PointerBits::Bits(bits).normalized(), expected);
        assert_eq!(PointerBits::Mode(bits.to_string()).normalized(), expected);
    }
}

#[test]
fn generated_starter_guides_retain_both_source_and_execution() {
    use prpl_config::readme::*;
    let first = first_project(
        "Hello from PRPL",
        "1 test passed",
        "fn greet() {}",
        "test `greeting` {}",
    );
    let skill = programming_skill(&first);
    let readme = page(&first, "Run the sample.", "Footprint summary.");
    for text in [
        "Hello from PRPL",
        "1 test passed",
        "fn greet() {}",
        "test `greeting` {}",
    ] {
        assert!(first.contains(text));
        assert!(skill.contains(text));
        assert!(readme.contains(text));
    }
    assert!(readme.contains("Run the sample."));
}

#[test]
fn editor_and_disk_dictionary_rules_agree_without_reading_parent_files() {
    use prpl_config::spell::SpellConfig;
    let package = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dictionary/app");
    let manifest = include_str!("dictionary/app/pkg.toml");
    let words = include_str!("dictionary/app/words.txt");
    assert_eq!(
        SpellConfig::package_root(&package.join("new/src")),
        Some(package.clone())
    );
    let disk = SpellConfig::for_package(&package);
    let mut editor = SpellConfig::from_manifest(manifest).unwrap();
    editor.add_dictionary_words(words);
    assert_eq!(disk, editor);
    assert_eq!(disk.extra_words, ["Rowan", "Riscv"]);
    for path in [
        "generated",
        "generated/a",
        "src/generated/b",
        "vendor/a",
        "src/vendor/c",
        "a.bin",
    ] {
        assert!(disk.is_path_excluded(path), "{path}");
    }
    for path in ["generatedfile", "vendor2/a", "app.bin.prpl", "src/app"] {
        assert!(!disk.is_path_excluded(path), "{path}");
    }
    editor.dictionary_file = Some("../words.txt".into());
    editor.load_dictionary_file(&package);
    assert_eq!(editor.extra_words, disk.extra_words);
}
