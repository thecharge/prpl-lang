//! Check ownership across streaming input windows and generator suspension.
use super::{emit_sync_val_module, lower, run_value_program};

#[test]
fn suspended_generators_keep_their_rows_across_consumer_rewinds() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/windows_suspended_generators_keep_their_rows_across_cons.prpl"
    ));
    let out = run_value_program(source);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\nb\nc\n");
}

#[test]
fn escaping_file_windows_keep_owned_text() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/windows_escaping_file_windows_keep_owned_text.prpl"
    ));
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(!code.contains("while (pv_next_window("));
    let copied = source.replace("last = chunk", "last = chunk.trim()");
    let code = emit_sync_val_module(&lower(&copied), None).unwrap();
    assert!(code.contains("while (pv_next_window("));
}

#[test]
fn fixed_groups_own_keys_but_saving_the_block_still_requires_a_copy() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/windows_fixed_groups_own_keys_but_saving_the_block_still.prpl"
    ));
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("while (pv_next_window("));
    let retained = source.replace("rows.groups[0].key", "chunk");
    let code = emit_sync_val_module(&lower(&retained), None).unwrap();
    assert!(!code.contains("while (pv_next_window("));
}
