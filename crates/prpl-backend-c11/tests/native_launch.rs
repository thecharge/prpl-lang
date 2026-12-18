//! Keep the writable executable descriptor isolated from concurrent test forks.
#![cfg(target_os = "linux")]

mod common;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn busy_native_image_starts_after_writer_closes_and_preserves_exit_code() {
    let dir = tempdir().unwrap();
    let image = dir.path().join("busy");
    std::fs::copy("/bin/sh", &image).unwrap();
    let mut writer = Some(
        std::fs::OpenOptions::new()
            .write(true)
            .open(&image)
            .unwrap(),
    );
    let mut attempts = 0;
    let output = common::retry_busy(
        || {
            attempts += 1;
            Command::new(&image).args(["-c", "exit 7"]).output()
        },
        || drop(writer.take().expect("only one busy start")),
    )
    .unwrap();
    assert_eq!(attempts, 2);
    assert_eq!(output.status.code(), Some(7));
    let unlocked = common::run_cmd_retry(Command::new(image).args(["-c", "exit 9"]));
    assert_eq!(unlocked.status.code(), Some(9));
}
