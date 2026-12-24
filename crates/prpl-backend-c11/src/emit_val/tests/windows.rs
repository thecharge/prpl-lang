//! Check ownership across streaming input windows and generator suspension.
use super::{emit_sync_val_module, lower, run_value_program};

#[test]
fn suspended_generators_keep_their_rows_across_consumer_rewinds() {
    let source = r"
fn values(): yield text {
    let rows = `a,b,c`.split(`,`)
    for row in rows { yield row }
}
fn main() {
    for value in values() { print(value) }
}";
    let out = run_value_program(source);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"a\nb\nc\n");
}

#[test]
fn escaping_file_windows_keep_owned_text() {
    let source = r"
fn main() {
    let mut last = ``
    for chunk in read_chunks(`test`, 1024) or exit `read` {
        last = chunk
    }
    print(last)
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(!code.contains("while (pv_next_window("));
    let copied = source.replace("last = chunk", "last = chunk.trim()");
    let code = emit_sync_val_module(&lower(&copied), None).unwrap();
    assert!(code.contains("while (pv_next_window("));
}

#[test]
fn fixed_groups_own_keys_but_saving_the_block_still_requires_a_copy() {
    let source = r"
use `std/frame`
fn main() {
    let mut last = ``
    for chunk in read_chunks(`test`, 1024) or exit `read` {
        let rows = frame.group_fixed(chunk, `;`, 1)
        last = rows.groups[0].key
    }
    print(last)
}";
    let code = emit_sync_val_module(&lower(source), None).unwrap();
    assert!(code.contains("while (pv_next_window("));
    let retained = source.replace("rows.groups[0].key", "chunk");
    let code = emit_sync_val_module(&lower(&retained), None).unwrap();
    assert!(!code.contains("while (pv_next_window("));
}
