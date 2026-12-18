//! Run newly linked binaries once the OS releases the executable for use.
use std::io::{ErrorKind, Read, Result};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const NATIVE_LIMIT: Duration = Duration::from_secs(30);
const MAX_CHANNEL_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn run_cmd_retry(cmd: &mut Command) -> Output {
    bounded_output(cmd, NATIVE_LIMIT).expect("run native binary")
}

fn capture(stream: impl Read) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    if stream
        .take(MAX_CHANNEL_BYTES + 1)
        .read_to_end(&mut buffer)?
        > usize::try_from(MAX_CHANNEL_BYTES).unwrap()
    {
        return Err(ErrorKind::FileTooLarge.into());
    }
    Ok(buffer)
}

pub(super) fn bounded_output(cmd: &mut Command, limit: Duration) -> Result<Output> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = retry_busy(
        || cmd.spawn(),
        || std::thread::sleep(Duration::from_millis(20)),
    )?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let started = Instant::now();
    std::thread::scope(|scope| {
        let out = scope.spawn(|| capture(stdout));
        let err = scope.spawn(|| capture(stderr));
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return Ok(Output {
                        status,
                        stdout: out.join().unwrap()?,
                        stderr: err.join().unwrap()?,
                    });
                }
                Ok(None) if started.elapsed() < limit => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                result => {
                    let _ = child.kill();
                    child.wait()?;
                    return Err(result.err().unwrap_or_else(|| ErrorKind::TimedOut.into()));
                }
            }
        }
    })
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
