//! External pluggable language indexer adapters (`adapters/*.toml`) with fail-closed execution.
//!
//! Disabled by default unless `--allow-adapters` is explicitly set. Rejects shell
//! interpreters and path traversal in `command`, strips sensitive environment variables,
//! enforces timeouts, and ingests validated NDJSON hyperedges directly into `HyperGraph`.

use crate::graph::HyperGraph;
pub use prpl_constants::graph::{
    DEFAULT_ADAPTER_DIR_NAME, DEFAULT_ADAPTER_TIMEOUT_MS, FORBIDDEN_SHELL_COMMANDS,
    MAX_ADAPTER_TIMEOUT_MS,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Maximum bytes drained from an external adapter's stdout or stderr pipe (16 MiB).
const MAX_ADAPTER_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

type PipeHandle = JoinHandle<io::Result<(Vec<u8>, bool)>>;

/// Exact environment variable names stripped before spawning any external adapter.
const STRIPPED_EXACT_ENV_VARS: &[&str] = &[
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "GH_TOKEN",
    prpl_constants::env::GITHUB_TOKEN,
    prpl_constants::env::REGISTRY_TOKEN,
    prpl_constants::env::GIT_TOKEN,
    prpl_constants::env::SIGNING_KEY,
    prpl_constants::env::CHECKPOINT_KEY,
];

/// Environment variable prefixes stripped before spawning any external adapter.
const STRIPPED_ENV_PREFIXES: &[&str] = &["AWS_", "OPENAI_", "ANTHROPIC_", "GITHUB_", "GH_"];

/// Whether an external adapter extends or replaces built-in per-file extraction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AdapterMode {
    /// Run both built-in extractors and the external adapter.
    #[default]
    Extend,
    /// Skip built-in metric/AST extraction for matching extensions and use the external adapter.
    Override,
}

/// Typed manifest for one `adapters/*.toml` language indexer adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterManifest {
    /// Unique adapter identifier.
    pub id: String,
    /// Optional human-readable adapter name.
    #[serde(default)]
    pub name: String,
    /// File extensions handled by this adapter (without leading `.`, lowercased on load).
    pub extensions: Vec<String>,
    /// Extraction mode (`extend` or `override`).
    #[serde(default)]
    pub mode: AdapterMode,
    /// Non-shell executable name to spawn (no path traversal or slashes).
    pub command: String,
    /// Optional static CLI arguments passed before `<rel_path> <abs_path>`.
    #[serde(default)]
    pub args: Vec<String>,
    /// Subprocess timeout in milliseconds (default 10,000; clamped to 60,000).
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

#[derive(Debug, Deserialize)]
struct AdapterManifestFile {
    adapter: AdapterManifest,
}

/// One validated hyperedge line emitted as NDJSON by an external adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterEdge {
    /// Edge kind node (e.g. `"idx:fn"`, `"idx:call"`).
    pub edge: String,
    /// Ordered incident node keys (e.g. `["file:src/main.go", "fn:src/main.go::main"]`).
    pub nodes: Vec<String>,
    /// Optional sample weight (defaults to 1).
    #[serde(default)]
    pub samples: Option<u64>,
    /// Optional duration/line metric (defaults to 0).
    #[serde(default)]
    pub total_ns: Option<u64>,
}

/// Loaded adapter set ready for an incremental indexing pass.
#[derive(Debug, Clone, Default)]
pub struct LoadedAdapters {
    /// Active validated adapter manifests (empty when disabled).
    pub manifests: Vec<AdapterManifest>,
    /// Number of manifest files discovered but skipped because `--allow-adapters` was false.
    pub skipped: usize,
}

impl LoadedAdapters {
    /// Collect all normalized file extensions claimed by active adapters.
    #[must_use]
    pub fn claimed_extensions(&self) -> BTreeSet<String> {
        self.manifests
            .iter()
            .flat_map(|m| m.extensions.iter().cloned())
            .collect()
    }

    /// Return all active adapters matching `ext` (lowercased, without leading `.`).
    #[must_use]
    pub fn matching(&self, ext: &str) -> Vec<&AdapterManifest> {
        self.manifests
            .iter()
            .filter(|m| m.extensions.iter().any(|e| e == ext))
            .collect()
    }
}

const fn default_timeout_ms() -> u64 {
    DEFAULT_ADAPTER_TIMEOUT_MS
}

fn io_err(kind: io::ErrorKind, msg: String) -> io::Error {
    io::Error::new(kind, msg)
}

/// Resolve the active adapter directory from `--adapter-dir`, `PRPL_ADAPTER_DIR`, or `<root>/adapters`.
#[must_use]
pub fn resolve_adapter_dir(root: &Path, explicit_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = explicit_dir {
        return Some(dir.to_path_buf());
    }
    if let Ok(env_dir) = std::env::var(prpl_constants::env::ADAPTER_DIR)
        && !env_dir.trim().is_empty()
    {
        return Some(PathBuf::from(env_dir));
    }
    let default_dir = root.join(DEFAULT_ADAPTER_DIR_NAME);
    default_dir.is_dir().then_some(default_dir)
}

/// Prepare adapters for an indexing run, enforcing fail-closed `--allow-adapters` opt-in.
pub fn prepare_adapters(
    root: &Path,
    allow_adapters: bool,
    explicit_dir: Option<&Path>,
) -> io::Result<LoadedAdapters> {
    if explicit_dir.is_some() && !allow_adapters {
        let msg =
            "external adapters require explicit --allow-adapters opt-in when --adapter-dir is set"
                .to_owned();
        return Err(io_err(io::ErrorKind::PermissionDenied, msg));
    }
    let Some(dir) = resolve_adapter_dir(root, explicit_dir) else {
        return Ok(LoadedAdapters::default());
    };
    if !dir.is_dir() {
        return if explicit_dir.is_some() {
            let msg = format!("adapter directory '{}' does not exist", dir.display());
            Err(io_err(io::ErrorKind::NotFound, msg))
        } else {
            Ok(LoadedAdapters::default())
        };
    }
    let toml_files = collect_manifest_files(&dir)?;
    if !allow_adapters {
        return Ok(LoadedAdapters {
            manifests: Vec::new(),
            skipped: toml_files.len(),
        });
    }
    let manifests = load_manifests_from_files(&toml_files)?;
    Ok(LoadedAdapters {
        manifests,
        skipped: 0,
    })
}

/// Discover and validate all `*.toml` adapter manifests from `adapter_dir` in sorted order.
pub fn discover_adapters(adapter_dir: &Path) -> io::Result<Vec<AdapterManifest>> {
    if !adapter_dir.is_dir() {
        let msg = format!(
            "adapter directory '{}' does not exist",
            adapter_dir.display()
        );
        return Err(io_err(io::ErrorKind::NotFound, msg));
    }
    let files = collect_manifest_files(adapter_dir)?;
    load_manifests_from_files(&files)
}

fn collect_manifest_files(dir: &Path) -> io::Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("toml") {
            files.insert(path);
        }
    }
    Ok(files)
}

fn load_manifests_from_files(files: &BTreeSet<PathBuf>) -> io::Result<Vec<AdapterManifest>> {
    let mut out = Vec::with_capacity(files.len());
    for path in files {
        let raw = std::fs::read_to_string(path)?;
        let parsed: AdapterManifestFile = match toml::from_str(&raw) {
            Ok(p) => p,
            Err(e) => {
                let msg = format!("invalid adapter manifest '{}': {e}", path.display());
                return Err(io_err(io::ErrorKind::InvalidData, msg));
            }
        };
        let manifest = validate_manifest(parsed.adapter, path)?;
        out.push(manifest);
    }
    Ok(out)
}

fn validate_manifest(mut manifest: AdapterManifest, path: &Path) -> io::Result<AdapterManifest> {
    if manifest.id.trim().is_empty() {
        let msg = format!("adapter manifest '{}' has empty id", path.display());
        return Err(io_err(io::ErrorKind::InvalidData, msg));
    }
    if let Err(reason) = validate_adapter_command(&manifest.command) {
        let msg = format!("{}: {reason}", path.display());
        return Err(io_err(io::ErrorKind::PermissionDenied, msg));
    }
    manifest.extensions = manifest
        .extensions
        .into_iter()
        .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
        .collect();
    if manifest.extensions.is_empty() {
        let msg = format!(
            "adapter manifest '{}' must declare at least one extension",
            path.display()
        );
        return Err(io_err(io::ErrorKind::InvalidData, msg));
    }
    manifest.timeout_ms = manifest.timeout_ms.clamp(1, MAX_ADAPTER_TIMEOUT_MS);
    Ok(manifest)
}

/// Fail-closed validation for an adapter `command`: rejects path traversal and shell interpreters.
pub fn validate_adapter_command(cmd_name: &str) -> Result<(), String> {
    let trimmed = cmd_name.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        let msg = format!(
            "adapter command '{cmd_name}' rejected: path traversal or path separators forbidden"
        );
        return Err(msg);
    }
    let lower = trimmed.to_ascii_lowercase();
    if FORBIDDEN_SHELL_COMMANDS.contains(&lower.as_str()) {
        let msg = format!("adapter command '{cmd_name}' rejected: shell interpreters forbidden");
        return Err(msg);
    }
    Ok(())
}

/// Parse and validate NDJSON hyperedge lines emitted by an external adapter.
pub fn parse_adapter_ndjson(stdout: &str, adapter_id: &str) -> io::Result<Vec<AdapterEdge>> {
    let mut edges = Vec::new();
    for (line_no, raw_line) in stdout.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let item: AdapterEdge = match serde_json::from_str(trimmed) {
            Ok(edge) => edge,
            Err(e) => {
                let msg = format!(
                    "adapter '{adapter_id}' emitted malformed NDJSON at line {}: {e}",
                    line_no + 1
                );
                return Err(io_err(io::ErrorKind::InvalidData, msg));
            }
        };
        if item.edge.trim().is_empty()
            || item.nodes.is_empty()
            || item.nodes.iter().any(|n| n.trim().is_empty())
        {
            let msg = format!(
                "adapter '{adapter_id}' emitted empty edge or nodes at line {}",
                line_no + 1
            );
            return Err(io_err(io::ErrorKind::InvalidData, msg));
        }
        edges.push(item);
    }
    Ok(edges)
}

/// Spawn `manifest` for one source file, enforce timeout + env stripping, and ingest NDJSON edges.
pub fn run_adapter_for_file(
    manifest: &AdapterManifest,
    root: &Path,
    rel: &str,
    abs_path: &Path,
    batch: &mut HyperGraph,
) -> io::Result<usize> {
    if let Err(msg) = validate_adapter_command(&manifest.command) {
        return Err(io_err(io::ErrorKind::PermissionDenied, msg));
    }
    let abs_str = abs_path.to_string_lossy();
    let mut cmd = Command::new(&manifest.command);
    cmd.args(&manifest.args)
        .arg(rel)
        .arg(abs_str.as_ref())
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    strip_sensitive_env(&mut cmd);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let msg = format!(
                "failed to spawn adapter '{}' ('{}'): {e}",
                manifest.id, manifest.command
            );
            return Err(io_err(e.kind(), msg));
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let payload = serde_json::json!({ "rel_path": rel, "abs_path": abs_str.as_ref() });
        let _ = writeln!(stdin, "{payload}");
    }
    let stdout = wait_adapter_child(child, &manifest.id, manifest.timeout_ms)?;
    let edges = parse_adapter_ndjson(&stdout, &manifest.id)?;
    ingest_adapter_edges(&edges, batch);
    Ok(edges.len())
}

fn strip_sensitive_env(cmd: &mut Command) {
    for key in STRIPPED_EXACT_ENV_VARS {
        cmd.env_remove(key);
    }
    for (key, _) in std::env::vars() {
        let upper = key.to_ascii_uppercase();
        if STRIPPED_ENV_PREFIXES.iter().any(|p| upper.starts_with(p)) {
            cmd.env_remove(&key);
        }
    }
}

fn spawn_pipe_reader<R: Read + Send + 'static>(
    pipe: Option<R>,
    max_bytes: usize,
) -> Option<PipeHandle> {
    let reader = pipe?;
    Some(std::thread::spawn(move || {
        let limit = u64::try_from(max_bytes)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        let mut buf = Vec::new();
        reader.take(limit).read_to_end(&mut buf)?;
        let truncated = buf.len() > max_bytes;
        if truncated {
            buf.truncate(max_bytes);
        }
        Ok((buf, truncated))
    }))
}

fn join_pipe_reader(handle: Option<PipeHandle>) -> io::Result<(Vec<u8>, bool)> {
    let Some(h) = handle else {
        return Ok((Vec::new(), false));
    };
    match h.join() {
        Ok(res) => res,
        Err(_) => Err(io_err(
            io::ErrorKind::Other,
            "adapter output reader thread panicked".to_owned(),
        )),
    }
}

fn wait_adapter_child(
    mut child: std::process::Child,
    adapter_id: &str,
    timeout_ms: u64,
) -> io::Result<String> {
    let stdout_handle = spawn_pipe_reader(child.stdout.take(), MAX_ADAPTER_OUTPUT_BYTES);
    let stderr_handle = spawn_pipe_reader(child.stderr.take(), MAX_ADAPTER_OUTPUT_BYTES);
    let deadline =
        Instant::now() + Duration::from_millis(timeout_ms.clamp(1, MAX_ADAPTER_TIMEOUT_MS));
    let status = poll_child_until_exit(&mut child, adapter_id, timeout_ms, deadline);
    let stdout_res = join_pipe_reader(stdout_handle);
    let stderr_res = join_pipe_reader(stderr_handle);
    let status = status?;
    let (stdout_bytes, stdout_truncated) = stdout_res?;
    let (stderr_bytes, _) = stderr_res?;
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr_bytes);
        let msg = format!(
            "adapter '{adapter_id}' exited with {status}: {}",
            stderr.trim()
        );
        return Err(io_err(io::ErrorKind::Other, msg));
    }
    if stdout_truncated {
        let msg =
            format!("adapter '{adapter_id}' stdout exceeded {MAX_ADAPTER_OUTPUT_BYTES} byte limit");
        return Err(io_err(io::ErrorKind::InvalidData, msg));
    }
    Ok(String::from_utf8_lossy(&stdout_bytes).into_owned())
}

fn poll_child_until_exit(
    child: &mut std::process::Child,
    adapter_id: &str,
    timeout_ms: u64,
    deadline: Instant,
) -> io::Result<std::process::ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let msg = format!("adapter '{adapter_id}' timed out after {timeout_ms}ms");
                return Err(io_err(io::ErrorKind::TimedOut, msg));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(err);
            }
        }
    }
}

fn ingest_adapter_edges(edges: &[AdapterEdge], batch: &mut HyperGraph) {
    for item in edges {
        let mut refs: Vec<&str> = Vec::with_capacity(item.nodes.len() + 1);
        refs.push(item.edge.as_str());
        refs.extend(item.nodes.iter().map(String::as_str));
        batch.add_edge(&refs, item.samples.unwrap_or(1), item.total_ns.unwrap_or(0));
    }
}

#[cfg(test)]
#[path = "adapters_tests.rs"]
mod tests;
