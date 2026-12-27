//! Each complete row belongs to the partition containing its first byte.

use prpl_vm::{VmConfig, run_program};

fn check_partition(config: &VmConfig, part: i64, parts: i64, expected: &str) {
    let source = format!(
        "let rows = read_lines(`data.txt`, {part}, {parts}) or exit `read failed`\n\
         for row in rows {{ print(row) }}\n"
    );
    let parsed = prpl_syntax::parse(&source, "partition.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let result = run_program(&parsed.program, config);
    assert_eq!(result.exit_code, 0, "{:?}", result.fault);
    assert_eq!(result.stdout, expected, "part {part} of {parts}");
}

#[test]
fn disk_and_virtual_shards_keep_complete_lines_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_owned();
    // A boundary inside a row must advance. The VM step budget does not run
    // while the host scans bytes, so also bound a stalled host operation.
    let (done, signal) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        compare_files(&path);
        done.send(()).unwrap();
    });
    if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
        signal.recv_timeout(std::time::Duration::from_secs(3))
    {
        panic!("line partition scan did not finish");
    }
    worker.join().unwrap();
}

fn compare_files(path: &std::path::Path) {
    let disk = VmConfig {
        base_dir: path.to_owned(),
        ..VmConfig::default()
    };
    for (input, total, expected) in [
        ("a\nb\nc\nd\n", 2, &["a\nb\n", "c\nd\n"][..]),
        (
            "α\r\n\n1234567\nfinal",
            6,
            &["α\n", "\n1234567\n", "", "", "final\n", ""],
        ),
        ("α\nz", 4, &["α\n", "", "", "z\n"]),
        ("x", 3, &["", "", "x\n"]),
        ("", 1, &[""]),
    ] {
        std::fs::write(path.join("data.txt"), input).unwrap();
        let mut memory = VmConfig::default();
        memory.virtual_files.insert("data.txt".into(), input.into());
        for config in [&disk, &memory] {
            for (part, count) in [(0, 0), (1, 0), (2, 2), (3, 2), (-1, 2), (0, -1)] {
                check_partition(config, part, count, "");
            }
            assert_eq!(expected.len(), usize::try_from(total).unwrap());
            for (part, rows) in expected.iter().enumerate() {
                check_partition(config, i64::try_from(part).unwrap(), total, rows);
            }
        }
    }
}
