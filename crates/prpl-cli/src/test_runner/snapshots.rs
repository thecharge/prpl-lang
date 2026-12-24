//! Read one complete request at a time on a private channel. Normal output
//! (even binary text) never doubles as a command to the runner.

use crate::commands_build::fixture::TrialBuild;
use prpl_constants::env;
use prpl_test::runner::Trial;
use prpl_vm::VmConfig;
use std::io::{self, Write};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

pub(super) struct Channel {
    dir: tempfile::TempDir,
    count: usize,
    fixture: TrialBuild,
}

impl Channel {
    pub fn open(command: &mut Command) -> io::Result<Self> {
        let dir = tempfile::tempdir()?;
        command.env(env::TEST_HITS, dir.path().join("hits"));
        command.env(env::TEST_ENGINE, dir.path().join("engine"));
        command.env(env::TEST_FAULT, dir.path().join("fault"));
        command.env(env::TEST_REQUEST, dir.path().join("request"));
        command.env(env::TEST_STAGING, dir.path().join("staging"));
        Ok(Self {
            dir,
            count: 0,
            fixture: TrialBuild::default(),
        })
    }

    pub fn backend(&self) -> io::Result<String> {
        std::fs::read_to_string(self.dir.path().join("engine"))
    }

    pub fn fault(&self, trial: &mut Trial) -> io::Result<()> {
        let path = self.dir.path().join("fault");
        if !path.try_exists()? {
            return Ok(());
        }
        let invalid = io::ErrorKind::InvalidData;
        let record = std::fs::read_to_string(path)?;
        let mut parts = record.splitn(3, '\n');
        let code = parts.next().ok_or(invalid)?;
        trial.fault_line = Some(
            parts
                .next()
                .ok_or(invalid)?
                .parse::<usize>()
                .map_err(|_| invalid)?,
        );
        trial.fault_code = Some(code.to_owned());
        let message = parts.next().ok_or(invalid)?;
        // A rejected snapshot already has its diff from the host.
        if trial.error.is_none() {
            trial.error = Some(prpl_diag::testing::fault(code, message));
        }
        Ok(())
    }

    pub fn coverage(&self, trial: &mut Trial) -> io::Result<()> {
        let path = self.dir.path().join("hits");
        if !path.try_exists()? {
            return Ok(());
        }
        let bytes = std::fs::read(path)?;
        let mut data = bytes.as_slice();
        let invalid = io::ErrorKind::InvalidData;
        while !data.is_empty() {
            let (head, rest) = data.split_at_checked(16).ok_or(invalid)?;
            let word = |chunk: &[u8]| {
                usize::try_from(u64::from_ne_bytes(chunk.try_into().map_err(|_| invalid)?))
                    .map_err(|_| invalid)
            };
            let (name, rest) = rest.split_at_checked(word(&head[..8])?).ok_or(invalid)?;
            let file = std::str::from_utf8(name).map_err(|_| invalid)?.to_owned();
            trial.covered.insert((file, word(&head[8..])?));
            data = rest;
        }
        Ok(())
    }

    pub fn poll(
        &mut self,
        child: &mut Child,
        cfg: &VmConfig,
        trial: &mut Trial,
        start: Instant,
        limit: Duration,
    ) -> io::Result<()> {
        let path = self.dir.path().join("request");
        if !path.try_exists()? {
            return Ok(());
        }
        let data = std::fs::read(&path)?;
        std::fs::remove_file(path)?;
        let input = child.stdin.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        if let Some(request) = data.strip_prefix(&(u64::MAX - 1).to_ne_bytes()) {
            if cfg.test_tier != "e2e" {
                let name = cfg.test_name.as_deref().unwrap_or_default();
                trial.error = Some(prpl_diag::runtime::e2e_required(name));
                trial.fault_code = Some(prpl_diag::code::F007.to_owned());
                return input.write_all(b"0");
            }
            super::program::run(
                &mut self.fixture,
                request,
                cfg,
                self.dir.path(),
                start,
                limit,
            )?;
            return input.write_all(b"1");
        }
        let (label, value) = observation(&data)?;
        self.count += 1;
        let result = prpl_vm::snapshots::observe(
            cfg,
            &cfg.virtual_files,
            &mut trial.snapshots,
            self.count,
            label,
            value.to_owned(),
        );
        let answer = if let Err(message) = result {
            trial.error = Some(format!("{}: {message}", prpl_diag::code::F001));
            trial.fault_code = Some(prpl_diag::code::F001.to_owned());
            b"0"
        } else {
            b"1"
        };
        input.write_all(answer)
    }
}

fn observation(data: &[u8]) -> io::Result<(Option<&str>, &str)> {
    let invalid = io::ErrorKind::InvalidData;
    // The local C process and parent share byte order. The label is optional
    // and an empty label must be distinguished from an unlabelled observation.
    let (header, bytes) = data.split_at_checked(8).ok_or(invalid)?;
    let len = u64::from_ne_bytes(header.try_into().map_err(|_| invalid)?);
    let text = std::str::from_utf8(bytes).map_err(|_| invalid)?;
    if len == u64::MAX {
        return Ok((None, text));
    }
    let (label, got) = text
        .split_at_checked(usize::try_from(len).map_err(|_| invalid)?)
        .ok_or(invalid)?;
    Ok((Some(label), got))
}
