//! Run newly linked binaries once the OS releases the executable for use.
use std::io::{ErrorKind, Result};
use std::process::{Command, Output};
use std::time::Duration;

pub(super) fn run_cmd_retry(cmd: &mut Command) -> Output {
    retry_busy(
        || cmd.output(),
        || std::thread::sleep(Duration::from_millis(20)),
    )
    .expect("run native binary")
}

pub(super) fn retry_busy<T>(
    mut start: impl FnMut() -> Result<T>,
    mut wait: impl FnMut(),
) -> Result<T> {
    for _ in 1..10 {
        match start() {
            Err(err) if err.kind() == ErrorKind::ExecutableFileBusy => wait(),
            result => return result,
        }
    }
    start()
}
