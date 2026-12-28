//! Shared-library C ABI + `.h` header build driver (`prpl build --shared`).

use prpl_pir::PirModule;
use prpl_syntax::ast::{Item, Program};
use std::path::{Path, PathBuf};

fn collect_exported_fn_names(prog: &Program) -> Vec<String> {
    let mut out = Vec::new();
    for item in &prog.items {
        if let Item::Export { item: inner, .. } = item
            && let Item::FnDecl(fd) = inner.as_ref()
        {
            out.push(fd.name.clone());
        }
    }
    out
}

fn default_shared_path(src: &Path) -> PathBuf {
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("prpl");
    let ext = if cfg!(target_os = "macos") {
        "dylib"
    } else if cfg!(target_os = "windows") {
        "dll"
    } else {
        "so"
    };
    PathBuf::from(format!("lib{stem}.{ext}"))
}

fn header_path_for(lib_path: &Path) -> PathBuf {
    let stem = lib_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("prpl");
    let clean = stem.strip_prefix("lib").unwrap_or(stem);
    lib_path.with_file_name(format!("{clean}.h"))
}

fn guard_name_for(header_path: &Path) -> String {
    let stem = header_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("prpl");
    let mut g = String::from("PRPL_");
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() {
            g.push(ch.to_ascii_uppercase());
        } else {
            g.push('_');
        }
    }
    g.push_str("_H");
    g
}

pub(crate) fn maybe_build_shared(
    prog: &Program,
    pir: &PirModule,
    src_path: &Path,
    args: &[String],
    out_path: Option<&PathBuf>,
) -> Option<u8> {
    args.iter()
        .any(|a| a == "--shared")
        .then(|| build_shared_target(prog, pir, src_path, out_path.cloned()))
}

pub(crate) fn build_shared_target(
    prog: &Program,
    pir: &PirModule,
    src_path: &Path,
    out_path: Option<PathBuf>,
) -> u8 {
    let lib_path = out_path.unwrap_or_else(|| default_shared_path(src_path));
    let hdr_path = header_path_for(&lib_path);
    let guard = guard_name_for(&hdr_path);
    let exports = collect_exported_fn_names(prog);
    let (c_src, hdr_src) =
        match prpl_backend_c11::shared_abi::emit_shared_c_and_header(pir, &exports, &guard) {
            Ok(emitted) => emitted,
            Err(err) => {
                eprintln!("{err}");
                return 3;
            }
        };
    if let Err(err) = install_shared(&c_src, &hdr_src, &lib_path, &hdr_path) {
        eprintln!("{err}");
        return 3;
    }
    println!("Built shared library: {}", lib_path.display());
    println!("Generated C header:   {}", hdr_path.display());
    0
}

fn validate_destinations(library: &Path, declarations: &Path) -> std::io::Result<()> {
    use std::{fs, io};

    let conflict = || io::Error::other(prpl_diag::error_text!(shared_output_conflict));
    if library == declarations {
        return Err(conflict());
    }
    for path in [library, declarations] {
        match fs::symlink_metadata(path) {
            Ok(meta) if !meta.is_file() => return Err(conflict()),
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
    }
    Ok(())
}

fn install_shared(
    c: &str,
    header: &str,
    library: &Path,
    declarations: &Path,
) -> std::io::Result<()> {
    use std::{fs, io};

    validate_destinations(library, declarations)?;
    let parent = prpl_backend_c11::cas_cache::output_directory(library);
    fs::create_dir_all(parent)?;
    let stage = tempfile::tempdir_in(parent)?;
    let binary = stage.path().join("library");
    let staged = stage.path().join("header");
    let backup = stage.path().join("old");
    fs::write(&staged, header)?;
    prpl_backend_c11::shared_abi::compile_c11_to_shared(c, &binary)
        .map_err(|err| io::Error::other(err.to_string()))?;
    if declarations.try_exists()? {
        fs::copy(declarations, &backup)?;
    }
    fs::rename(staged, declarations)?;
    if let Err(err) = fs::rename(binary, library) {
        if backup.try_exists()? {
            fs::rename(backup, declarations)?;
        } else {
            fs::remove_file(declarations)?;
        }
        return Err(err);
    }
    Ok(())
}

pub(crate) fn flush_build_otel_spans(
    tracer: &prpl_pir::PassTracer,
    mode: &str,
    out_path: Option<&Path>,
) {
    if mode == "off" || tracer.spans().is_empty() {
        return;
    }
    let mut buf = String::new();
    let trace_id = tracer.trace_id();
    for (idx, sp) in tracer.spans().iter().enumerate() {
        let dur_ns = sp.duration_us.saturating_mul(1000);
        let end = sp.end_time_unix_nano;
        let line = serde_json::json!({
            "trace_id": trace_id, "span_id": format!("{:016x}", idx + 1),
            "parent_span_id": "0000000000000000", "name": format!("build.{}", sp.name),
            "node_id": "compiler", "transport": "local", "duration_ns": dur_ns,
            "start_time_unix_nano": end.saturating_sub(dur_ns), "end_time_unix_nano": end,
            "status": sp.status,
        });
        buf.push_str(&line.to_string());
        buf.push('\n');
    }
    if mode == "stream" {
        eprint!("{buf}");
    } else if mode == "file" {
        let dest = out_path.unwrap_or_else(|| Path::new("spans.jsonl"));
        let _ = std::fs::write(dest, buf);
    }
}

/// Resolve `--profile-graph[=<path>]` destination when requested.
pub(crate) fn profile_graph_destination(args: &[String]) -> Option<PathBuf> {
    let explicit = args
        .iter()
        .find_map(|a| a.strip_prefix("--profile-graph=").map(PathBuf::from));
    let enabled = explicit.is_some() || args.iter().any(|a| a == "--profile-graph");
    if !enabled {
        return None;
    }
    explicit.or_else(prpl_query::default_hypergraph_path)
}

/// Record compiler pass timings into the 3-table `UUIDv7` `SQLite` hypergraph when `--profile-graph` is set.
pub(crate) fn flush_build_hypergraph(tracer: &prpl_pir::PassTracer, file: &str, args: &[String]) {
    let Some(dest) = profile_graph_destination(args) else {
        return;
    };
    if tracer.spans().is_empty() {
        return;
    }
    let mut graph = prpl_query::HyperGraph::new();
    if let Ok(src) = std::fs::read_to_string(file) {
        let _ = prpl_query::index_prpl_source(&mut graph, file, &src);
    }
    let comp = format!("compiler:{}", prpl_query::current_exe_sha256());
    let file_node = format!("file:{file}");
    for sp in tracer.spans() {
        let pass_node = format!("pass:{}", sp.name);
        let status_node = format!("status:{}", sp.status);
        let dur_ns = sp.duration_us.saturating_mul(1000);
        graph.add_edge(
            &[
                "surface:compile_pass",
                &pass_node,
                &file_node,
                &comp,
                &status_node,
            ],
            1,
            dur_ns,
        );
    }
    let _ = prpl_query::flush_to_sqlite(&graph, &dest);
}

/// Record a single CLI pass or test suite execution into the 3-table `UUIDv7` `SQLite` hypergraph.
pub(crate) fn flush_cli_hypergraph(
    surface: &str,
    subject: &str,
    file: &str,
    status: &str,
    samples: u64,
    elapsed_ns: u64,
    args: &[String],
) {
    let Some(dest) = profile_graph_destination(args) else {
        return;
    };
    let mut graph = prpl_query::HyperGraph::new();
    if let Ok(src) = std::fs::read_to_string(file) {
        let _ = prpl_query::index_prpl_source(&mut graph, file, &src);
    }
    let comp = format!("compiler:{}", prpl_query::current_exe_sha256());
    let file_node = format!("file:{file}");
    let status_node = format!("status:{status}");
    graph.add_edge(
        &[surface, subject, &file_node, &comp, &status_node],
        samples,
        elapsed_ns,
    );
    let _ = prpl_query::flush_to_sqlite(&graph, &dest);
}

/// Extract `--emit-pco <path>` / `--emit-pco=<path>` from `prpl build` arguments (`Task 9.6`).
pub(crate) fn extract_emit_pco(args: &[String]) -> (Option<PathBuf>, Vec<String>) {
    let mut pco_path = None;
    let mut rest = Vec::with_capacity(args.len());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if let Some(val) = arg.strip_prefix("--emit-pco=") {
            pco_path = Some(PathBuf::from(val));
        } else if arg == "--emit-pco" {
            if let Some(val) = iter.next() {
                pco_path = Some(PathBuf::from(val));
            }
        } else {
            rest.push(arg.clone());
        }
    }
    (pco_path, rest)
}

/// Write `PcoLedger` JSON receipt to `path` (`Task 9.6`).
pub(crate) fn write_pco_receipt(pir: &PirModule, path: &Path) -> Result<(), u8> {
    let ledger = prpl_opt::certify_module(pir);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        eprintln!(prpl_diag::cli_message!(cannot_write), path.display(), e);
        return Err(3);
    }
    if let Err(e) = std::fs::write(path, ledger.to_json()) {
        eprintln!(prpl_diag::cli_message!(cannot_write), path.display(), e);
        return Err(3);
    }
    Ok(())
}

/// Resolve the parent working directory for a source file path.
pub(crate) fn work_dir_for(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// Build a rootless OCI container bundle (`prpl build --container`).
pub(crate) fn build_container_target(
    pir: &PirModule,
    path: &Path,
    work_dir: &Path,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let dir = out_path.unwrap_or_else(|| path.with_extension("oci"));
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
    let manifest_opt = prpl_pkg::load_manifest(work_dir).ok();
    let allow_net = args.iter().any(|a| a == "--allow-net")
        || manifest_opt
            .as_ref()
            .is_some_and(|m| m.capabilities.net || m.capabilities.stage);
    let allow_fs_write = args.iter().any(|a| a == "--allow-fs-write")
        || manifest_opt
            .as_ref()
            .is_some_and(|m| m.capabilities.fs == "write");
    match prpl_backend_c11::build_rootless_container_bundle_with_caps(
        pir,
        name,
        &dir,
        allow_net,
        allow_fs_write,
    ) {
        Ok(rep) => {
            println!(
                "Built rootless MIT OCI bundle in {} (sha256={})",
                rep.bundle_dir.display(),
                &rep.binary_sha256[..12]
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

#[test]
fn empty_build_trace_never_creates_a_profile() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("main.prpl");
    let db = dir.path().join("profile.sqlite");
    std::fs::write(&src, "fn main() { print(42) }\n").unwrap();
    let args = [format!("--profile-graph={}", db.display())];
    let mut tracer = prpl_pir::PassTracer::default();
    flush_build_hypergraph(&tracer, src.to_str().unwrap(), &args);
    assert!(!db.exists());
    tracer.record("parse_check_lower", 3, true);
    flush_build_hypergraph(&tracer, src.to_str().unwrap(), &args);
    assert!(db.is_file());
}
