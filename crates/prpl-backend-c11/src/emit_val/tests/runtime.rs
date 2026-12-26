//! Check runtime dependencies and guarded arena reuse in generated code.

use super::{emit_sync_val_module, lower};

#[test]
fn runtime_dependencies_are_combined_once_for_shared_imports() {
    use super::super::{StdRuntimeFeatures as Flags, ValEmitter};
    let mut module = lower("");
    assert_eq!(ValEmitter::std_runtime_features(&module), Flags::default());
    for (name, flags) in [
        ("std/sort", Flags::SORT_SEARCH),
        ("std/search", Flags::SORT_SEARCH),
        ("std/grep", Flags::REGEX_FS | Flags::GREP),
        ("std/regex", Flags::REGEX_FS | Flags::GREP),
        ("std/http", Flags::HTTP | Flags::REGEX_FS | Flags::STAGE_RPC),
        ("std/db", Flags::DB),
        ("std/plot", Flags::PLOT),
        ("std/bpe", Flags::BPE),
        ("std/iso", Flags::REGISTRY),
        ("std/integrate", Flags::INTEGRATE),
        ("std/optimize", Flags::OPTIMIZE),
        ("std/fs", Flags::REGEX_FS),
        ("std/text", 0),
    ] {
        module.imports = vec![(name.to_owned(), String::new())];
        assert_eq!(
            ValEmitter::std_runtime_features(&module),
            Flags::from_bits(Flags::DATA | flags),
            "{name}"
        );
    }
    module.imports = ["std/sort", "std/search", "std/grep", "std/regex"]
        .map(|path| (path.into(), String::new()))
        .into();
    let expected = Flags::DATA | Flags::REGEX_FS | Flags::GREP | Flags::SORT_SEARCH;
    assert_eq!(
        ValEmitter::std_runtime_features(&module),
        Flags::from_bits(expected)
    );
}

#[test]
fn queue_updates_allow_local_rewind_and_block_guarded_rewind() {
    use super::super::helpers::check_rewind;

    let module = lower(
        r"use `std/queue`
fn work(r: Ring<int>) {
    queue.push(r, 4)
    queue.pop(r)
}",
    );
    let body = &module
        .functions
        .iter()
        .find(|f| f.name == "work")
        .unwrap()
        .body;
    assert_eq!(body.len(), 2);
    for update in body {
        let statements = std::slice::from_ref(update);
        assert!(check_rewind(&module, None, statements, false).is_some());
        assert!(check_rewind(&module, None, statements, true).is_none());
    }
    let program = lower(
        r"use `std/queue`
fn work(r: Ring<int>) {
    for i in 0..8 { queue.push(r, i) }
}",
    );
    let code = emit_sync_val_module(&program, None).unwrap();
    assert!(
        code.lines()
            .any(|line| line.contains("prpl_arena_save(); (void)"))
    );
}
