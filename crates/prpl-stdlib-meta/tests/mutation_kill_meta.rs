//! Mutation-killing tests for `prpl-stdlib-meta` (`catalog` and `modules`).

use prpl_constants::types::{BOOL, FLOAT, INT, LIST, RECORD, TEXT};
use prpl_stdlib_meta::{
    STD_MODULES, StdModuleSpec, TaintRole, TargetSupport, core_type_members, inference,
    lookup_std_module, std_module_members,
};

const CORE_TYPE_EXPECTATIONS: [(&str, &str); 6] = [
    (LIST, "len"),
    (TEXT, "len"),
    (INT, "abs"),
    (FLOAT, "abs"),
    (BOOL, "to_int"),
    (RECORD, "keys"),
];

const CUSTOM_MODULE_PATH: &str = "custom/fixed";
const UNKNOWN_TYPE_NAME: &str = "nonexistent_type";
const MISSING_MEMBER_NAME: &str = "definitely_missing_member";

#[test]
fn core_type_members_returns_non_empty_specs_for_all_core_types() {
    for (ty, expected_member) in CORE_TYPE_EXPECTATIONS {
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
    assert!(core_type_members(UNKNOWN_TYPE_NAME).is_empty());
}

#[test]
fn member_targets_rejects_non_std_prefix_and_preserves_embedded_flag() {
    let custom = StdModuleSpec {
        path: CUSTOM_MODULE_PATH,
        effectful: false,
        capability: None,
        targets: TargetSupport::ALL,
        taint: TaintRole::Neutral,
    };
    assert_eq!(custom.member_targets("add"), None);

    let embedded_spec = STD_MODULES
        .iter()
        .find(|spec| spec.targets.embedded && !spec.path.ends_with("/stats"))
        .expect("at least one embedded std module");
    let short = embedded_spec
        .path
        .strip_prefix("std/")
        .expect("std/ prefix");
    let members = std_module_members(short);
    assert!(!members.is_empty());
    let first_targets = embedded_spec
        .member_targets(members[0].name)
        .expect("embedded module member targets");
    assert!(first_targets.embedded);
    assert!(first_targets.native);
    assert!(first_targets.wasm);
    assert_eq!(embedded_spec.member_targets(MISSING_MEMBER_NAME), None);

    let stats_spec = STD_MODULES
        .iter()
        .find(|spec| spec.path.ends_with("/stats"))
        .and_then(|spec| lookup_std_module(spec.path))
        .expect("std/stats module");
    let stats_short = stats_spec.path.strip_prefix("std/").expect("std/ prefix");
    let hosted_only = std_module_members(stats_short)
        .iter()
        .find(|m| inference::arity(m.name).is_some())
        .expect("std/stats inference member");
    let hosted_targets = stats_spec
        .member_targets(hosted_only.name)
        .expect("inference member targets");
    assert!(!hosted_targets.embedded);
    assert!(hosted_targets.native);
}
