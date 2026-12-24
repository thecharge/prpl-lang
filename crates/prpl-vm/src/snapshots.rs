//! S-TST-9. Both engines compare observations here. Only the suite runner
//! publishes the resulting writes once all memory backends agree.
use crate::VmConfig;
use prpl_diag::{runtime, testing};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

type Entries = BTreeMap<String, String>;

fn snapshot_path(source: &Path) -> PathBuf {
    source
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("__snapshots__")
        .join(format!("{}.snap", basename(source)))
}

fn basename(source: &Path) -> &str {
    source
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("test.prpl")
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, testing::MALFORMED_SNAPSHOT)
}

fn parse(raw: &str) -> io::Result<Entries> {
    let mut entries = Entries::new();
    let mut current: Option<&str> = None;
    let mut lines = Vec::new();
    for line in raw.lines() {
        if let Some(key) = line.strip_prefix("== ") {
            if let Some(previous) = current.replace(key) {
                if lines.is_empty() {
                    return Err(invalid());
                }
                entries.insert(previous.to_owned(), lines.join("\n"));
                lines.clear();
            }
            if key.is_empty() || entries.contains_key(key) {
                return Err(invalid());
            }
        } else if let Some(value) = line
            .strip_prefix("| ")
            .or_else(|| (line == "|").then_some(""))
        {
            if current.is_none() {
                return Err(invalid());
            }
            lines.push(value);
        } else if !line.is_empty() && !line.starts_with('#') {
            return Err(invalid());
        }
    }
    if let Some(key) = current {
        if lines.is_empty() {
            return Err(invalid());
        }
        entries.insert(key.to_owned(), lines.join("\n"));
    }
    if entries.is_empty() {
        return Err(invalid());
    }
    Ok(entries)
}

fn load(path: &Path, virtual_files: &Entries) -> io::Result<Entries> {
    let key = path.to_string_lossy().replace('\\', "/");
    let relative = key.strip_prefix("./").unwrap_or(&key);
    if let Some(value) = virtual_files
        .get(&key)
        .or_else(|| virtual_files.get(relative))
    {
        return parse(value);
    }
    if cfg!(target_arch = "wasm32") {
        return Ok(Entries::new());
    }
    match std::fs::read_to_string(path) {
        Ok(raw) => parse(&raw),
        Err(e)
            if e.kind() == io::ErrorKind::NotFound
                && std::fs::symlink_metadata(path)
                    .is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            Ok(Entries::new())
        }
        Err(e) => Err(e),
    }
}

/// Compare one observation at the point of the call, before executing the
/// next statement. Return the failure to the executing engine immediately.
pub fn observe(
    cfg: &VmConfig,
    virtual_files: &Entries,
    writes: &mut Entries,
    count: usize,
    label: Option<&str>,
    got: String,
) -> Result<(), String> {
    let test = cfg.test_name.as_deref().unwrap_or("test");
    let key = label.map_or_else(|| format!("{test} #{count}"), |s| format!("{test} / {s}"));
    if key.contains(['\n', '\r']) {
        return Err(testing::MALFORMED_SNAPSHOT.to_owned());
    }
    let entries = cfg
        .source_file
        .as_ref()
        .map(|source| load(&snapshot_path(source), virtual_files))
        .transpose()
        .map_err(|error| testing::read_snapshot(&key, &error))?
        .unwrap_or_default();
    match entries.get(&key) {
        None if cfg.snapshot_ci => Err(runtime::snapshot_missing(&key)),
        Some(want) if *want == got => Ok(()),
        Some(want) if !cfg.snapshot_update => {
            let mut diff = String::new();
            for (sign, value) in [('-', want), ('+', &got)] {
                for line in value.split('\n') {
                    diff.push(sign);
                    diff.push_str(line);
                    diff.push('\n');
                }
            }
            Err(runtime::snapshot_changed(&key, &diff))
        }
        _ => {
            writes.insert(key, got);
            Ok(())
        }
    }
}

/// Replace the local file atomically, retaining unselected observations.
#[cfg(not(target_arch = "wasm32"))]
pub fn save(source: &Path, writes: &Entries) -> io::Result<()> {
    use std::io::Write;
    let path = snapshot_path(source);
    let mut entries = load(&path, &Entries::new())?;
    entries.extend(writes.clone());
    let dir = path.parent().ok_or_else(invalid)?;
    std::fs::create_dir_all(dir)?;
    let mut output = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(
        output,
        "# PRPL snapshots for {}. `prpl test --update` rewrites this file.",
        basename(source)
    )?;
    for (key, value) in entries {
        writeln!(output, "\n== {key}")?;
        for line in value.split('\n') {
            if line.is_empty() {
                writeln!(output, "|")?;
            } else {
                writeln!(output, "| {line}")?;
            }
        }
    }
    output.flush()?;
    output.persist(path)?;
    Ok(())
}

/// The browser host cannot publish snapshots to a local filesystem.
#[cfg(target_arch = "wasm32")]
pub fn save(_source: &Path, _writes: &Entries) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}
