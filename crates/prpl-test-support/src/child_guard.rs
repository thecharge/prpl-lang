//! RAII guard that terminates and reaps a spawned child process on drop.

use std::io;
use std::process::{Child, Command, Output, Stdio};

/// RAII wrapper around [`Child`] that kills and reaps the process on [`Drop`].
///
/// Prevents orphaned background servers or inherited stdio pipes from hanging
/// test runners or mutation harnesses when a test panics before cleanup.
#[derive(Debug)]
pub struct ChildGuard {
    child: Option<Child>,
}

impl ChildGuard {
    /// Wrap an already-spawned [`Child`] process.
    #[must_use]
    pub const fn new(child: Child) -> Self {
        Self { child: Some(child) }
    }

    /// Redirect stdin, stdout, and stderr to [`Stdio::null()`] and spawn `cmd`.
    pub fn spawn_null(cmd: &mut Command) -> io::Result<Self> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Self::new)
    }

    /// Redirect stdin to [`Stdio::null()`], pipe stdout and stderr, and spawn `cmd`.
    pub fn spawn_piped(cmd: &mut Command) -> io::Result<Self> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(Self::new)
    }

    /// Pipe stdin, stdout, and stderr and spawn `cmd`.
    pub fn spawn_with_stdin(cmd: &mut Command) -> io::Result<Self> {
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(Self::new)
    }

    /// Borrow the child's piped stdin handle, if available.
    pub fn stdin_mut(&mut self) -> Option<&mut std::process::ChildStdin> {
        self.child.as_mut().and_then(|child| child.stdin.as_mut())
    }

    /// Take ownership of the child's piped stdin handle, if available.
    pub fn take_stdin(&mut self) -> Option<std::process::ChildStdin> {
        self.child.as_mut().and_then(|child| child.stdin.take())
    }

    /// Take ownership of the child's piped stdout handle, if available.
    pub fn take_stdout(&mut self) -> Option<std::process::ChildStdout> {
        self.child.as_mut().and_then(|child| child.stdout.take())
    }

    /// Take ownership of the child's piped stderr handle, if available.
    pub fn take_stderr(&mut self) -> Option<std::process::ChildStderr> {
        self.child.as_mut().and_then(|child| child.stderr.take())
    }

    /// Return the OS-assigned process identifier if the child is still managed.
    #[must_use]
    pub fn id(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// Non-blocking check for whether the child has exited, clearing the guard once reaped.
    pub fn try_wait(&mut self) -> io::Result<Option<std::process::ExitStatus>> {
        let Some(child) = self.child.as_mut() else {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        };
        let status = child.try_wait()?;
        if status.is_some() {
            self.child = None;
        }
        Ok(status)
    }

    /// Consume the guard and wait for the child to exit.
    pub fn wait(mut self) -> io::Result<std::process::ExitStatus> {
        let mut child = self
            .child
            .take()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        child.wait()
    }

    /// Consume the guard and wait for the child to exit, collecting its output.
    pub fn wait_with_output(mut self) -> io::Result<Output> {
        let child = self
            .child
            .take()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        child.wait_with_output()
    }

    /// Explicitly terminate and reap the child process if still running.
    pub fn kill_and_wait(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::ChildGuard;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn pid_alive(pid: u32) -> bool {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    #[test]
    fn kills_and_reaps_sleeping_child_on_panic() {
        let pid_slot = AtomicU32::new(0);
        let panicked = std::panic::catch_unwind(|| {
            let mut cmd = Command::new("sleep");
            cmd.arg("60");
            let guard = ChildGuard::spawn_null(&mut cmd).expect("spawn sleep");
            let pid = guard.id().expect("child pid");
            pid_slot.store(pid, Ordering::SeqCst);
            assert!(pid_alive(pid), "sleeping child {pid} should be alive");
            panic!("simulated test failure");
        });
        assert!(panicked.is_err());
        let pid = pid_slot.load(Ordering::SeqCst);
        assert_ne!(pid, 0);
        assert!(!pid_alive(pid), "child {pid} must be reaped after panic");
    }

    #[test]
    fn wait_with_output_collects_piped_stdout() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "printf 'ok'"]);
        let guard = ChildGuard::spawn_piped(&mut cmd).expect("spawn sh");
        let out = guard.wait_with_output().expect("wait_with_output");
        assert!(out.status.success());
        assert_eq!(out.stdout, b"ok");
    }
}
