//! Built-in read-only Model Context Protocol (`prpl mcp`) NDJSON stdio server (`Task 8.1`).
//!
//! Exposes workspace checking, cached testing, SMT proving, security auditing, API signatures,
//! `SQLite` hypergraph queries, and LSP queries under a canonicalized root jail with response
//! size and timeout caps.

pub mod jail;
pub mod protocol;
pub mod resources;
pub mod tools;

use prpl_lsp::LspServer;
use prpl_query::QueryDb;
use serde_json::Value;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

/// Maximum serialized JSON-RPC response size in bytes (256 KiB).
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;

/// Default per-tool timeout in milliseconds.
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// Configuration for [`McpServer`].
#[derive(Debug, Clone)]
pub struct McpConfig {
    /// Canonicalized workspace root directory. All file/dir inputs are jailed under this path.
    pub root: PathBuf,
    /// Per-call timeout budget in milliseconds.
    pub timeout_ms: u64,
    /// Maximum response payload size in bytes (defaults to [`MAX_RESPONSE_BYTES`]).
    pub max_response_bytes: usize,
}

impl McpConfig {
    /// Create a configuration rooted at `root`, canonicalizing it on disk.
    pub fn new(root: &std::path::Path, timeout_ms: u64) -> io::Result<Self> {
        let canonical = jail::canonicalize_root(root)?;
        Ok(Self {
            root: canonical,
            timeout_ms: timeout_ms.max(1),
            max_response_bytes: MAX_RESPONSE_BYTES,
        })
    }

    /// Return the configured timeout as a [`Duration`].
    pub const fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

/// Stateful read-only MCP server sharing a `QueryDb` and `LspServer` session.
pub struct McpServer {
    config: McpConfig,
    query_db: QueryDb,
    lsp: LspServer,
    initialized: bool,
}

impl McpServer {
    /// Create a new read-only MCP server bound to `config`.
    pub fn new(config: McpConfig) -> Self {
        let compiler = prpl_query::current_exe_sha256();
        Self {
            config,
            query_db: QueryDb::new(compiler),
            lsp: LspServer::default(),
            initialized: false,
        }
    }

    /// Return the canonicalized workspace root path.
    pub fn root(&self) -> &std::path::Path {
        &self.config.root
    }

    /// Handle a single NDJSON JSON-RPC 2.0 request line.
    ///
    /// Returns `None` for notifications (no `id`), or `Some(response)` capped to
    /// `config.max_response_bytes`.
    pub fn handle_line(&mut self, line: &str) -> Option<Value> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                return Some(protocol::error_response(
                    &Value::Null,
                    protocol::ERR_PARSE,
                    &format!("Parse error: {err}"),
                ));
            }
        };
        let resp = self.handle_message(&msg)?;
        Some(protocol::cap_response_size(
            resp,
            self.config.max_response_bytes,
        ))
    }

    /// Dispatch a parsed JSON-RPC 2.0 message.
    pub fn handle_message(&mut self, msg: &Value) -> Option<Value> {
        protocol::dispatch(self, msg)
    }
}

/// Run the NDJSON JSON-RPC 2.0 MCP server loop over `reader` and `writer`.
pub fn run_stdio_loop<R: BufRead, W: Write>(
    server: &mut McpServer,
    mut reader: R,
    mut writer: W,
) -> io::Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        if let Some(resp) = server.handle_line(&line) {
            let encoded = serde_json::to_string(&resp).map_err(io::Error::other)?;
            writer.write_all(encoded.as_bytes())?;
            writer.write_all(b"\n")?;
            writer.flush()?;
        }
    }
    Ok(())
}

/// Run the built-in MCP server on process stdin/stdout.
pub fn run_stdio_server(config: McpConfig) -> io::Result<()> {
    let mut server = McpServer::new(config);
    let stdin = io::stdin();
    let stdout = io::stdout();
    run_stdio_loop(&mut server, stdin.lock(), stdout.lock())
}
