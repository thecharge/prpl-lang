//! Mutation-killing tests for `prpl-stdlib-meta` (`catalog` and `modules`).

use prpl_stdlib_meta::{
    StdModuleSpec, TaintRole, TargetSupport, core_type_members, inference, lookup_std_module,
    std_module_members,
};

#[test]
fn core_type_members_returns_non_empty_specs_for_all_core_types() {
    let expected = [
        ("list", "len"),
        ("text", "len"),
        ("int", "abs"),
        ("float", "abs"),
        ("bool", "to_int"),
        ("record", "keys"),
    ];
    for (ty, expected_member) in expected {
        let members = core_type_members(ty);
        assert!(
            !members.is_empty(),
            "core_type_members({ty:?}) must not be empty"
        );
        assert!(
            members.iter().any(|m| m.name == expected_member),
            "core_type_members({ty:?}) must contain {expected_member:?}"
        );
    }
    assert!(core_type_members("nonexistent_type").is_empty());
}

#[test]
fn member_targets_rejects_non_std_prefix_and_preserves_embedded_flag() {
    let custom = StdModuleSpec {
        path: "custom/fixed",
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    };
    assert_eq!(custom.member_targets("add"), None);

    let fixed = lookup_std_module("std/fixed").expect("std/fixed module");
    let fixed_members = std_module_members("fixed");
    assert!(!fixed_members.is_empty());
    let first_fixed = fixed
        .member_targets(fixed_members[0].name)
        .expect("std/fixed member targets");
    assert!(first_fixed.embedded);
    assert!(first_fixed.native);
    assert!(first_fixed.wasm);
    assert_eq!(fixed.member_targets("definitely_missing_member"), None);

    let stats = lookup_std_module("std/stats").expect("std/stats module");
    let stats_members = std_module_members("stats");
    let hosted_only = stats_members
        .iter()
        .find(|m| inference::arity(m.name).is_some())
        .expect("std/stats inference member");
    let hosted_targets = stats
        .member_targets(hosted_only.name)
        .expect("inference member targets");
    assert!(!hosted_targets.embedded);
    assert!(hosted_targets.native);
}
