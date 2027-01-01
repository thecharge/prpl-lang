//! Guard lookup order against missing catalog entries.
use super::{MODULE_MEMBERS, std_module_has_member};

#[test]
fn module_names_are_sorted_and_unique_for_binary_search() {
    for (name, _) in MODULE_MEMBERS {
        assert!(
            crate::STD_MODULES
                .iter()
                .any(|m| m.path.strip_prefix("std/") == Some(name))
        );
    }
    for pair in MODULE_MEMBERS.windows(2) {
        assert!(
            pair[0].0 < pair[1].0,
            "{:?} before {:?}",
            pair[0].0,
            pair[1].0
        );
    }
    for (module, names) in [
        ("array", crate::array::NAMES),
        ("fft", crate::fft::NAMES),
        ("frame", crate::frame::NAMES),
        ("interpolate", crate::interpolate::NAMES),
        ("sparse", crate::sparse::NAMES),
        ("spatial", crate::spatial::NAMES),
        ("ndimage", crate::ndimage::NAMES),
        ("integrate", crate::integrate::NAMES),
        ("optimize", crate::optimize::NAMES),
        ("plot", crate::plot::NAMES),
        ("linalg", crate::linalg::NAMES),
        ("signal", crate::signal::NAMES),
        ("stats", crate::inference::NAMES),
    ] {
        for member in names {
            assert!(std_module_has_member(module, member), "{module}.{member}");
        }
        assert!(!std_module_has_member(module, "typo"));
    }
}

#[test]
fn import_and_operation_profiles_are_distinct() {
    let stats = crate::lookup_std_module("std/stats").unwrap();
    assert!(stats.targets.embedded);
    assert!(!stats.member_targets("normal_cdf").unwrap().embedded);
    assert!(stats.member_targets("normal_cdf").unwrap().wasm);
    assert_eq!(stats.member_targets("unknown"), None);
    assert!(stats.member_targets("median").unwrap().embedded);
}

#[test]
fn callable_metadata_covers_the_entire_catalog() {
    let mut types = Vec::new();
    for (module, members) in MODULE_MEMBERS {
        for member in *members {
            if member.arity.is_none() {
                types.push((*module, member.name));
            }
        }
    }
    types.sort_unstable();
    assert_eq!(
        types,
        [
            ("board", "Board"),
            ("db", "DbError"),
            ("http", "HttpError"),
            ("http", "Response"),
            ("mem", "MemoryError"),
            ("net", "NetError"),
            ("queue", "Ring"),
            ("ui", "UiNode"),
        ]
    );
    for ty in ["list", "text", "int", "float", "bool", "record"] {
        for member in super::core_type_members(ty) {
            assert_eq!(
                member.is_method,
                member.arity.is_some(),
                "{ty}.{}",
                member.name
            );
        }
    }
    for (module, name, min, max) in [
        ("crypto", "sha256", 1, 1),
        ("mem", "limit", 2, 2),
        ("bits", "add_carry", 2, 3),
        ("board", "open", 0, 1),
    ] {
        let arity = super::std_module_members(module)
            .iter()
            .find(|m| m.name == name)
            .unwrap()
            .arity
            .unwrap();
        for n in 0..=4 {
            assert_eq!(
                arity.accepts(n),
                (min..=max).contains(&n),
                "{module}.{name}/{n}"
            );
        }
    }
}
