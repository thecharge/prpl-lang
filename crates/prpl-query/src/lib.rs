//! Pure-Rust 3-table `UUIDv7` hypergraph and red-green incremental query engine for PRPL.
//!
//! Reuses `prpl_stdlib::iso::uuid_v7` and works identically on native targets and `wasm32-unknown-unknown`.

pub mod graph;
pub mod pipeline;
pub mod red_green;

pub use graph::{HyperEdge, HyperGraph, QueryStore};
pub use pipeline::{PrplFileReport, index_prpl_source, strip_trivia};
pub use prpl_stdlib::iso::uuid_v7;
pub use red_green::{QueryDb, QueryStatus};

#[cfg(not(target_arch = "wasm32"))]
use sha2::{Digest, Sha256};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

/// Compute and memoize `sha256(std::env::current_exe())` on native targets.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn current_exe_sha256() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| {
        // A package upgrade can replace the pathname while the old process runs.
        #[cfg(target_os = "linux")]
        let file = std::fs::File::open("/proc/self/exe");
        #[cfg(not(target_os = "linux"))]
        let file = std::env::current_exe().and_then(std::fs::File::open);
        let mut h = Sha256::new();
        if file
            .and_then(|mut f| std::io::copy(&mut f, &mut h))
            .is_err()
        {
            // Never share entries between unreadable compilers of the same version.
            return uuid_v7();
        }
        format!("{:x}", h.finalize())
    })
}

/// Resolve `$XDG_CACHE_HOME/prpl/hypergraph.sqlite` (respecting `PRPL_NO_CACHE=1` and `PRPL_CACHE_DIR`).
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn default_hypergraph_path() -> Option<PathBuf> {
    if std::env::var(prpl_constants::env::NO_CACHE).ok().as_deref() == Some("1") {
        return None;
    }
    if let Ok(custom) = std::env::var(prpl_constants::CACHE_DIR_ENV)
        && !custom.is_empty()
    {
        return Some(PathBuf::from(custom).join("hypergraph.sqlite"));
    }
    if let Ok(xdg) = std::env::var(prpl_constants::env::XDG_CACHE_HOME)
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("prpl").join("hypergraph.sqlite"));
    }
    std::env::var(prpl_constants::env::HOME)
        .ok()
        .filter(|h| !h.is_empty())
        .map(|h| {
            PathBuf::from(h)
                .join(".cache")
                .join("prpl")
                .join("hypergraph.sqlite")
        })
}

/// Persist `graph` into a real `SQLite` 3-table `UUIDv7` database with fail-closed corruption recovery.
#[cfg(not(target_arch = "wasm32"))]
pub fn flush_to_sqlite(graph: &HyperGraph, db_path: &Path) -> std::io::Result<()> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let sql = graph.to_sqlite_sql();
    match exec_sqlite_script(&sql, db_path) {
        Ok(()) => Ok(()),
        Err(err)
            if err.kind() == std::io::ErrorKind::InvalidData
                && db_path.symlink_metadata()?.is_file() =>
        {
            // Preserve the damaged file. Lock contention, missing tools and schema
            // errors must never replace a database that another writer may own.
            let backup = db_path.with_extension(format!("{}.corrupt", uuid_v7()));
            std::fs::rename(db_path, backup)?;
            exec_sqlite_script(&sql, db_path)
        }
        Err(err) => Err(err),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn sqlite_result(
    write: std::io::Result<()>,
    response: std::io::Result<std::process::Output>,
) -> std::io::Result<()> {
    let out = response?;
    if out.status.success() {
        return write;
    }
    let message = String::from_utf8_lossy(&out.stderr).into_owned();
    let kind = if message.contains("file is not a database")
        || message.contains("database disk image is malformed")
    {
        std::io::ErrorKind::InvalidData
    } else {
        std::io::ErrorKind::Other
    };
    Err(std::io::Error::new(kind, message))
}

#[cfg(not(target_arch = "wasm32"))]
fn exec_sqlite_script(sql: &str, db_path: &Path) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    let run = |mut cmd: Command| -> std::io::Result<()> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        // A driver can reject the database before consuming a large batch.
        // Reap the child even on a broken pipe and preserve its diagnostic.
        let write = child.stdin.take().map_or_else(
            || Err(std::io::ErrorKind::BrokenPipe.into()),
            |mut stdin| stdin.write_all(sql.as_bytes()),
        );
        sqlite_result(write, child.wait_with_output())
    };
    let mut cli = Command::new("sqlite3");
    cli.arg("-bail").arg(db_path);
    match run(cli) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let mut py = Command::new("python3");
            py.args([
                "-B",
                "-c",
                "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.executescript(sys.stdin.read()); c.close()",
            ])
            .arg(db_path);
            run(py)
        }
        Err(err) => Err(err),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod driver_tests {
    use super::sqlite_result;
    use std::io::ErrorKind;

    #[test]
    fn wait_error_takes_priority_over_a_failed_write() {
        let result = sqlite_result(
            Err(ErrorKind::BrokenPipe.into()),
            Err(ErrorKind::InvalidInput.into()),
        );
        assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidInput);
    }

    #[cfg(unix)]
    #[test]
    fn sqlite_failure_diagnostics_survive_a_broken_pipe() {
        use std::os::unix::process::ExitStatusExt;
        use std::process::{ExitStatus, Output};
        let finish = |status, message: &str| {
            let response = Output {
                status: ExitStatus::from_raw(status),
                stdout: Vec::new(),
                stderr: message.as_bytes().to_vec(),
            };
            sqlite_result(Err(ErrorKind::BrokenPipe.into()), Ok(response)).unwrap_err()
        };
        assert_eq!(finish(0, "").kind(), ErrorKind::BrokenPipe);
        for (message, kind) in [
            ("database is locked", ErrorKind::Other),
            ("file is not a database", ErrorKind::InvalidData),
            ("database disk image is malformed", ErrorKind::InvalidData),
        ] {
            let error = finish(1 << 8, message);
            assert_eq!(error.kind(), kind);
            assert_eq!(error.to_string(), message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intern_uses_stdlib_uuid_v7_and_reuses_id_per_key() {
        let mut g = HyperGraph::new();
        let a = g.intern("file:examples/hello.prpl");
        let b = g.intern("file:examples/hello.prpl");
        assert_eq!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "7");
        let e = g.add_edge(&["pass:parse", "file:examples/hello.prpl"], 1, 42);
        assert_eq!(&e[14..15], "7");
    }

    #[test]
    fn red_green_early_cutoff_keeps_unchanged_outputs_green() {
        let mut db = QueryDb::new("compiler-sha-1");
        let (v1, s1) = db.eval("check", "fn:calc", "body-v1", 1_000, || {
            b"sig:int->int".to_vec()
        });
        assert_eq!(s1, QueryStatus::RedChanged);
        assert_eq!(v1, b"sig:int->int");

        // Identical input -> GreenHit (zero recomputation).
        let (_, s2) = db.eval("check", "fn:calc", "body-v1", 500, || unreachable!());
        assert_eq!(s2, QueryStatus::GreenHit);

        // Body edited, but signature output identical -> GreenCutoff (callers stay green!).
        let (_, s3) = db.eval("check", "fn:calc", "body-v2", 800, || {
            b"sig:int->int".to_vec()
        });
        assert_eq!(s3, QueryStatus::GreenCutoff);

        // Signature changed -> RedChanged.
        let (_, s4) = db.eval("check", "fn:calc", "body-v3", 900, || {
            b"sig:int->float".to_vec()
        });
        assert_eq!(s4, QueryStatus::RedChanged);

        assert!(db.graph().edge_count() >= 2);
        assert!(db.graph().to_sqlite_sql().contains("incidence_by_node"));
    }

    #[test]
    fn compiler_digest_change_invalidates_cached_memos() {
        let mut db1 = QueryDb::new("compiler-a");
        let (_, s1) = db1.eval("pir", "fn:f", "in1", 10, || b"pir-1".to_vec());
        assert_eq!(s1, QueryStatus::RedChanged);
        let mut db2 = QueryDb::new("compiler-b");
        let (_, s2) = db2.eval("pir", "fn:f", "in1", 10, || b"pir-1".to_vec());
        assert_eq!(s2, QueryStatus::RedChanged);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn corrupt_sqlite_file_recovers_fail_closed() {
        let dir = std::env::temp_dir().join(format!("prpl-query-corrupt-{}", uuid_v7()));
        let db_path = dir.join("hypergraph.sqlite");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&db_path, b"NOT A VALID SQLITE DATABASE BYTES!!!").unwrap();
        let mut g = HyperGraph::new();
        g.add_edge(
            &["pass:check", "file:corrupt_test.prpl", "status:ok"],
            1,
            77,
        );
        flush_to_sqlite(&g, &db_path).expect("must recover from corrupt sqlite file");
        let header = std::fs::read(&db_path).unwrap();
        assert!(header.starts_with(b"SQLite format 3\0"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
