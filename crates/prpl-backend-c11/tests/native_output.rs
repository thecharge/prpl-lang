//! Bound process execution and capture both output channels.
#![cfg(target_os = "linux")]

mod common;
use std::process::Command;

#[test]
fn excessive_output_fails_without_truncating_the_next_result() {
    let error = common::bounded_output(&mut Command::new("yes"), std::time::Duration::from_secs(5))
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::FileTooLarge);
    let output = common::run_cmd_retry(Command::new("printf").arg("complete"));
    assert_eq!(output.stdout, b"complete");
}

#[test]
fn looping_program_is_reaped_before_the_next_execution() {
    let mut looping = Command::new("sh");
    looping.args(["-c", "while :; do :; done"]);
    let error =
        common::bounded_output(&mut looping, std::time::Duration::from_millis(50)).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    let output = common::run_cmd_retry(Command::new("sh").args(["-c", "echo ok; echo detail >&2"]));
    assert!(output.status.success());
    assert_eq!(output.stdout, b"ok\n");
    assert_eq!(output.stderr, b"detail\n");
}
