//! Check runtime dependencies and guarded arena reuse in generated code.

use super::{emit_sync_val_module, lower};
use std::path::Path;

/// Check the default driver before comparing PRPL faults and exit codes without a sanitizer runtime.
pub(super) fn compile_uninstrumented(c: &str, binary: &Path) {
    let opts = crate::BuildOptions::default();
    let (_, flags) = crate::cross::driver_flags(Path::new("unit.prpl.c"), &opts).unwrap();
    for flag in &flags {
        assert!(
            !flag.starts_with("-fsanitize") && !flag.starts_with("-fno-sanitize"),
            "{flags:?}"
        );
    }
    crate::compile_c11_to_binary(c, binary).unwrap();
}

#[test]
fn runtime_dependencies_are_combined_once_for_shared_imports() {
    use super::super::{StdRuntimeFeatures as Flags, ValEmitter};
    let mut module = lower("");
    assert_eq!(ValEmitter::std_runtime_features(&module), Flags::default());
    for (name, expected) in [
        ("std/sort", Flags::SORT_SEARCH),
        ("std/search", Flags::SORT_SEARCH),
        ("std/grep", Flags::REGEX_FS | Flags::GREP),
        ("std/regex", Flags::REGEX_FS | Flags::GREP),
        (
            "std/http",
            Flags::DATA
                | Flags::HTTP
                | Flags::REGEX_FS
                | Flags::STAGE_RPC
                | Flags::PATH
                | Flags::REACTOR
                | Flags::SYSTEM,
        ),
        (
            "std/db",
            Flags::DATA | Flags::DB | Flags::REACTOR | Flags::SYSTEM,
        ),
        ("std/frame", Flags::DATA | Flags::FRAME),
        ("std/plot", Flags::DATA | Flags::PLOT),
        ("std/bpe", Flags::DATA | Flags::BPE),
        (
            "std/iso",
            Flags::DATA | Flags::REGISTRY | Flags::TIME | Flags::CRYPTO,
        ),
        ("std/integrate", Flags::DATA | Flags::INTEGRATE),
        ("std/optimize", Flags::DATA | Flags::OPTIMIZE),
        ("std/fs", Flags::REGEX_FS),
        ("std/bits", Flags::BITS),
        ("std/path", Flags::PATH),
        ("std/text", 0),
    ] {
        module.imports = vec![(name.to_owned(), String::new())];
        assert_eq!(
            ValEmitter::std_runtime_features(&module),
            Flags::from_bits(expected),
            "{name}"
        );
    }
    module.imports = ["std/sort", "std/search", "std/grep", "std/regex"]
        .map(|path| (path.into(), String::new()))
        .into();
    let expected = Flags::REGEX_FS | Flags::GREP | Flags::SORT_SEARCH;
    assert_eq!(
        ValEmitter::std_runtime_features(&module),
        Flags::from_bits(expected)
    );
}

#[test]
fn only_frame_and_plot_imports_need_frame_code() {
    let emit = |source: &str| emit_sync_val_module(&lower(source), None).unwrap();
    let data = emit(
        r"use `std/data`
let encoded = data.format(42, `json`) or exit `encode`
print(encoded)",
    );
    let sorted = emit(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/runtime_only_frame_and_plot_imports_need_frame_code.prpl"
    )));
    assert!(data.contains("static prpl_val_t pv_std_data("));
    assert!(data.contains("static prpl_val_t pv_std_bits("));
    assert!(sorted.contains("static prpl_val_t pv_std_sort("));
    for code in [&data, &sorted] {
        assert!(!code.contains("static prpl_val_t pv_std_time("));
        assert!(!code.contains("static prpl_val_t pv_std_iso("));
        assert!(!code.contains("pv_std_frame("));
        assert!(!code.contains("pv_frame_quartile("));
    }

    let frame = emit(
        r"use `std/frame` as df
let rows = df.group_fixed(`a;1.0`, `;`, 1)
print(rows.groups[0].key)",
    );
    let plot = emit(
        r"use `std/plot` as p
let figure = p.figure(8.0, 4.0, 100, `#ffffff`)",
    );
    for code in [&frame, &plot] {
        assert!(code.contains(crate::c_runtime_std::PRPL_VAL_RUNTIME_PART4A));
    }
    assert!(frame.contains("pv_std_frame(\"group_fixed\""));
    assert!(plot.contains("pv_std_plot(\"figure\""));
}

#[test]
fn queue_updates_allow_local_rewind_and_block_guarded_rewind() {
    use super::super::helpers::check_rewind;

    let module = lower(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/runtime_queue_updates_allow_local_rewind_and_block_guard.prpl"
    )));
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
    let program = lower(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/runtime_work.prpl"
    )));
    let code = emit_sync_val_module(&program, None).unwrap();
    assert!(
        code.lines()
            .any(|line| line.contains("prpl_arena_save(); (void)"))
    );
}

#[test]
fn file_handles_require_the_data_runtime_without_imports_or_loops() {
    use super::super::{StdRuntimeFeatures as Flags, ValEmitter};
    let read = lower(
        "fn main() {\nlet handle = open(`input.txt`) or exit `cannot open`\nclose(handle)\n}",
    );
    assert!(read.imports.is_empty());
    assert!(ValEmitter::module_needs_data_runtime(&read));
    assert_eq!(
        ValEmitter::std_runtime_features(&read),
        Flags::from_bits(Flags::DATA)
    );
    let scalar = lower("fn main() { print(7) }");
    assert!(!ValEmitter::module_needs_data_runtime(&scalar));
}

#[test]
fn rewind_distinguishes_indexed_addition_from_retaining_a_list() {
    use super::super::{
        PirExpr, PirStmt, Ty,
        helpers::{CarryKind, check_rewind},
    };
    use prpl_syntax::ast::AssignOp;
    let module = lower("");
    let add = PirStmt::Assign {
        name: "sum".into(),
        op: AssignOp::Add,
        line: 9,
        ty: Ty::Int,
        value: PirExpr::Index {
            base: Box::new(PirExpr::Var("values".into(), Ty::List(Box::new(Ty::Int)))),
            index: Box::new(PirExpr::Int(0)),
            ty: Ty::Int,
            line: 9,
        },
    };
    let plan = check_rewind(&module, None, &[add], false).expect("scalar update");
    assert!(plan.carried.is_empty() && !plan.scoped);
    // The rewind decision must preserve the declared carrier even for a null sentinel.
    let list = Ty::List(Box::new(Ty::Int));
    let reset = PirStmt::Assign {
        name: "values".into(),
        op: AssignOp::Set,
        line: 11,
        value: PirExpr::Null,
        ty: list,
    };
    let plan = check_rewind(&module, None, &[reset], false).expect("outer value");
    assert_eq!(plan.carried.get("values"), Some(&(CarryKind::Value, 11)));
}

#[test]
fn queue_names_distinguish_local_transfers_from_retained_writes() {
    use super::super::{PirExpr, PirStmt, Ty, helpers::can_rewind_loop};
    let module = lower("");
    // Unknown operations on a receiver with this name must still be checked for stores.
    for (method, safe) in [
        ("push", true),
        ("pop", true),
        ("set", false),
        ("delete", false),
    ] {
        let call = PirExpr::MethodCall {
            receiver: Box::new(PirExpr::Var("queue".into(), Ty::Unknown)),
            method: method.into(),
            args: vec![],
            ret_ty: Ty::Void,
            line: 1,
        };
        assert_eq!(
            can_rewind_loop(&module, None, &[PirStmt::Expr(call)]),
            safe,
            "{method}"
        );
    }
}

#[test]
fn independent_workers_can_sort_local_integer_samples() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/runtime_independent_workers_can_sort_local_integer_sampl.prpl"
    ));
    let emit = |src: &str| emit_sync_val_module(&lower(src), None).unwrap();
    let code = emit(source);
    assert!(code.contains("prpl_cap_submit(&_capw"));
    assert!(!code.contains("#pragma message(PRPL_MSG_CAP_ORDERED)"));
    for rejected in [
        source.replace("sort.radix(", "sort.radix_parallel("),
        source.replace("return [sorted", "print(k)\n    return [sorted"),
    ] {
        assert!(emit(&rejected).contains("#pragma message(PRPL_MSG_CAP_ORDERED)"));
    }
    assert_eq!(emit(source), code);
}

#[test]
fn emit_preamble_and_decls_gates_board_macro_by_imports() {
    let board_macro = "#define PRPL_MODULE_HAS_BOARDS 1";
    let empty = lower("");
    let empty_c = emit_sync_val_module(&empty, None).expect("empty emit");
    assert!(!empty_c.contains(board_macro));

    let mut other = lower("");
    other.imports.push(("std/math".into(), "math".into()));
    let other_c = emit_sync_val_module(&other, None).expect("math emit");
    assert!(!other_c.contains(board_macro));

    let mut board = lower("");
    board.imports.push(("std/board".into(), "board".into()));
    let board_c = emit_sync_val_module(&board, None).expect("board emit");
    assert!(board_c.contains(board_macro));
}

#[test]
fn independent_workers_validate_plain_records_and_preserve_effect_order() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/runtime_independent_workers_validate_plain_records_and_p.prpl"
    ));
    let emit = |src: &str| emit_sync_val_module(&lower(src), None).unwrap();
    let code = emit(source);
    assert!(code.contains("prpl_cap_submit(&_capw"));
    for rejected in [
        source.replace("let row =", "print(k)\n    let row ="),
        source.replace("value: int", "value: int, nested: Total"),
    ] {
        assert!(emit(&rejected).contains("#pragma message(PRPL_MSG_CAP_ORDERED)"));
    }
}
