//! Runtime error contracts use independent expectations for values and recovery instructions.
use prpl_diag::runtime::*;

#[test]
fn arithmetic_and_shape_errors_identify_the_bad_operands() {
    assert_eq!(division_error("F004"), "F004: division by zero");
    assert_eq!(division_error("F002"), "F002: whole-number overflow");
    assert_eq!(
        matrix_shape(2, 4, 3, 5),
        "matmul shape mismatch: (2, 4) vs (3, 5)"
    );
    assert_eq!(array_shape(2, 9), "array shape mismatch: 2 vs 9");
    assert_eq!(index_bounds(-4, 3), "index -4 out of bounds for length 3");
    assert_eq!(
        memory_full(123, 4096),
        "memory is full: 123 more bytes were needed, and the limit is 4096"
    );
}

#[test]
fn transport_and_file_errors_keep_the_resource_and_cause() {
    let cause = std::io::Error::other("closed");
    assert_eq!(http_down("local"), "down: local");
    assert_eq!(
        http_bind("localhost", &cause),
        "bind localhost failed: closed"
    );
    assert_eq!(http_accept(&cause), "accept failed: closed");
    assert_eq!(stage_down("classify"), "stage classify is down");
    assert_eq!(cannot_read("report.tsv"), "cannot read report.tsv");
    assert_eq!(test_process(&cause), "testing.run: closed");
}

#[test]
fn test_tier_errors_explain_how_to_run_the_operation() {
    for (message, action) in [
        (unit_filesystem("load"), "uses the file system"),
        (unit_temp("load"), "uses a temp folder"),
        (
            unit_http_get("load", "local"),
            "uses the network (http.get local) without testing.mock",
        ),
        (
            unit_http_serve("load"),
            "opens a network server (http.serve)",
        ),
        (unit_stdin("load"), "uses stdin"),
    ] {
        assert!(message.starts_with(&format!("E043: the unit test \"load\" {action}.")));
        assert!(message.contains("Mark it @integration or @e2e"));
    }
    assert_eq!(
        e2e_required("launch"),
        "E043: testing.run starts a program, so the test \"launch\" must be marked @e2e."
    );
}

#[test]
fn snapshots_and_kernel_errors_retain_the_correct_name_and_remedy() {
    assert_eq!(
        snapshot_missing("page"),
        "the snapshot \"page\" is missing. Run prpl test without --ci to write it."
    );
    assert_eq!(
        snapshot_changed("page", "+ok"),
        "the snapshot \"page\" changed. Run prpl test --update if the change is right.\n+ok"
    );
    assert_eq!(
        unknown_gpu_kernel("scale"),
        "gpu.run unknown kernel 'scale'"
    );
    assert_eq!(
        missing_gpu_annotation("scale"),
        "gpu.run needs a function marked @gpu (got 'scale')"
    );
}
