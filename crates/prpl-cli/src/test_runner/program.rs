//! Native end-to-end trials return both output streams and the exit status.
//! File-backed output avoids blocking a worker on a full stdout or stderr pipe.
use crate::commands_build::fixture;
use prpl_constants::env;
use prpl_vm::VmConfig;
use serde_json::{Value, json};
use std::io::{self, Read, Seek};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) fn run(
    trial: &mut fixture::TrialBuild,
    request: &[u8],
    cfg: &VmConfig,
    dir: &Path,
    start: Instant,
    limit: Duration,
) -> io::Result<()> {
    let invalid = io::ErrorKind::InvalidData;
    let input: Value = serde_json::from_slice(request)?;
    let path = cfg.base_dir.join(input[0].as_str().ok_or(invalid)?);
    let engine = &cfg.env_vars[env::MEMORY_BACKEND];
    let trace = cfg.statement_coverage
        && path.parent().and_then(|p| p.canonicalize().ok()) == cfg.base_dir.canonicalize().ok();
    let result = match fixture::build(trial, &path, engine, trace) {
        Ok(mut cmd) => {
            if let Some(args) = input[1]["args"].as_array() {
                cmd.args(args.iter().map(display));
            }
            if let Some(vars) = input[1]["env"].as_object() {
                cmd.envs(vars.iter().map(|(key, value)| (key, display(value))));
            }
            cmd.env(env::MEMORY_BACKEND, engine);
            if trace {
                cmd.env(env::TEST_HITS, dir.join("hits"));
            }
            capture(cmd, start, limit)?
        }
        Err(message) => json!({"exit": 3, "stdout": "", "stderr": message}),
    };
    std::fs::write(dir.join("staging"), serde_json::to_vec(&result)?)
}

fn display(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn capture(mut cmd: Command, start: Instant, limit: Duration) -> io::Result<Value> {
    if start.elapsed() >= limit {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    cmd.stdin(Stdio::null())
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn()?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= limit {
            super::native::terminate(&mut child)?;
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let stream = |file: &mut std::fs::File| -> io::Result<String> {
        file.rewind()?;
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        Ok(text)
    };
    Ok(json!({
        "exit": status.code().unwrap_or(1),
        "stdout": stream(&mut stdout)?,
        "stderr": stream(&mut stderr)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_that_exhausts_the_trial_deadline_cannot_start_the_program() {
        let project = tempfile::tempdir().unwrap();
        let cmd = Command::new(project.path().join("absent"));
        let err = capture(cmd, Instant::now(), Duration::ZERO).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }
}
