//! Module bindings must have the same meaning in the checker and both runtimes.
mod support;
use prpl_test_support::{ManifestBuilder, TempWorkspace};

#[test]
fn sibling_files_can_choose_the_same_local_name() {
    let workspace = TempWorkspace::new("alias-files");
    workspace.write_manifest(
        &ManifestBuilder::new("client", "1.0.0")
            .level(2)
            .dep_path("west", "deps/west")
            .dep_path("east", "deps/east"),
    );
    for (name, value) in [("west", 11), ("east", 17)] {
        workspace.write_file(
            &format!("deps/{name}/pkg.toml"),
            &ManifestBuilder::new(name, "1.0.0").level(2).build_toml(),
        );
        workspace.write_prpl(&format!("deps/{name}/lib.prpl"),
            &format!("export type Row = {{ amount: int }}\nexport fn count(row: Row): int {{ return row.amount + {value} }}\n"));
        workspace.write_prpl(&format!("{name}.prpl"), &format!("use `{name}` as source\nfn {name}(): int {{\n    let row: source.Row = {{ amount: 1 }}\n    return source.count(row)\n}}\n"));
    }
    support::check_execution(&workspace, "print(west(), east())\n", 0, "12 18\n", "");
    let (_, diagnostics) = prpl_pkg::load_package(workspace.path(), "client", false);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn standard_aliases_keep_members_and_parameter_shadowing_separate() {
    let workspace = TempWorkspace::new("standard-aliases");
    workspace.write_manifest(&ManifestBuilder::new("client", "1.0.0").level(2));
    let source = r"use `std/bits` as flags
use `std/text` as labels
type Row = { value: int }
fn read_value(flags: Row): int { return flags.value }
print(flags.xor(7, 3), labels.trim(` valid `), read_value({ value: 9 }))
";
    support::check_execution(&workspace, source, 0, "4 valid 9\n", "");
}

#[test]
fn aliases_share_initialization_and_keep_distinct_package_types() {
    let workspace = TempWorkspace::new("alias-initialization");
    workspace.write_manifest(
        &ManifestBuilder::new("client", "1.0.0")
            .level(2)
            .dep_path("west", "deps/west")
            .dep_path("east", "deps/east"),
    );
    for (name, value) in [("west", 11), ("east", 17)] {
        workspace.write_file(
            &format!("deps/{name}/pkg.toml"),
            &ManifestBuilder::new(name, "1.0.0").level(2).build_toml(),
        );
        workspace.write_prpl(
            &format!("deps/{name}/lib.prpl"),
            &format!(
                r"
use `std/bits` as masks
export type Row = {{ amount: int }}
fn init(): int {{
    print(`init {name}`)
    return masks.or({value}, 0)
}}
export let base = init()
export fn count(row: Row): int {{ return row.amount + base }}
"
            ),
        );
    }
    let source = r"use `west` as a
use `west` as again
use `east` as b
let first: a.Row = { amount: 2 }
let second: b.Row = { amount: 4 }
print(a.count(first), again.base, b.count(second))
";
    support::check_execution(
        &workspace,
        source,
        0,
        "init west\ninit east\n13 11 21\n",
        "",
    );
}

#[test]
fn ternary_conditions_and_both_branches_use_the_declaring_package() {
    let workspace = TempWorkspace::new("ternary-package");
    workspace.write_manifest(
        &ManifestBuilder::new("client", "1.0.0")
            .level(2)
            .dep_path("rules", "deps/rules"),
    );
    workspace.write_file(
        "deps/rules/pkg.toml",
        &ManifestBuilder::new("rules", "1.0.0").level(2).build_toml(),
    );
    workspace.write_prpl(
        "deps/rules/lib.prpl",
        r"
fn positive(x: int): bool { return x > 0 }
fn high(): int { return 7 }
fn low(): int { return 8 }
export fn choose(x: int): int { return positive(x) ? high() : low() }
",
    );
    let source = r"
use `rules`
fn positive(x: int): bool { return x < 0 }
fn high(): int { return 70 }
fn low(): int { return 80 }
print(rules.choose(1))
print(rules.choose(0))
print(positive(-1) ? high() : low())
";
    support::check_execution(&workspace, source, 0, "7\n8\n70\n", "");
}

#[test]
fn function_reads_a_preceding_record() {
    let workspace = TempWorkspace::new("module-record");
    let source = r"type Person = { name: text }
let p: Person = { name: `Ada` }
fn show(): text { return p.name }
print(show())
";
    support::check_execution(&workspace, source, 0, "Ada\n", "");
}

#[test]
fn parameter_shadows_module_record_without_changing_it() {
    let workspace = TempWorkspace::new("shadowed-module-record");
    let source = r"type Person = { name: text }
let p: Person = { name: `Ada` }
fn show(p: Person): text { return p.name }
fn original(): text { return p.name }
print(show({ name: `Grace` }))
print(original())
";
    support::check_execution(&workspace, source, 0, "Grace\nAda\n", "");
}
