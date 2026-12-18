//! Check cross-file reference identity independently of dictionary selection.
use prpl_spell::ModuleBindings;
use std::path::Path;

#[test]
fn separate_modules_may_have_the_same_name() {
    let mut bindings = ModuleBindings::default();
    let old = "export fn inpt(): int { return 1 }";
    let new = "export fn input(): int { return 1 }";
    let money = Path::new("money");
    let other = Path::new("other");
    bindings.register(money, "a.prpl", old, new).unwrap();
    bindings.register(other, "b.prpl", old, old).unwrap();
    let before = "use \"money\"\nuse \"other\"\nprint(money.inpt(), other.inpt())";
    let after = "use \"money\"\nuse \"other\"\nprint(money.input(), other.inpt())";
    let verify = |text| {
        bindings.verify(Path::new("app"), "main.prpl", before, text, |_, name| {
            Some(name.into())
        })
    };
    assert!(verify(before).is_err());
    verify(after).unwrap();
    assert!(verify(&after.replace("other.inpt", "other.input")).is_err());
}

#[test]
fn reject_edits_to_unknown_imports() {
    let before = "use \"remote\"\nprint(remote.inpt())";
    let after = "use \"remote\"\nprint(remote.input())";
    assert!(
        ModuleBindings::default()
            .verify(Path::new("app"), "main.prpl", before, after, |_, _| None)
            .is_err()
    );
}
