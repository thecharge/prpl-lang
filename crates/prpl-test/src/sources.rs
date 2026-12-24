//! The coverage denominator and mutation targets must include the same
//! package sources, including an entry point unreferenced by test helpers.
use prpl_diag::Diagnostic;
use prpl_syntax::{Program, parse};
use std::fs;
use std::path::Path;

pub(crate) struct Source {
    pub name: String,
    pub text: String,
    pub program: Program,
}

/// Errors must reach the caller before any test executes. A missing or
/// malformed input must never make either percentage look better.
pub(crate) fn package(dir: &Path) -> Result<Vec<Source>, Vec<Diagnostic>> {
    let manifest = dir.join("pkg.toml");
    match manifest.try_exists() {
        Ok(true) => {}
        Ok(false) => return Ok(Vec::new()),
        Err(e) if e.kind() == std::io::ErrorKind::Unsupported => return Ok(Vec::new()),
        Err(e) => return Err(read_error(&manifest, &e)),
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| read_error(dir, &e))? {
        let path = entry.map_err(|e| read_error(dir, &e))?.path();
        if path.extension().is_some_and(|s| s == "prpl")
            && !path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("_test.prpl"))
            && !path.is_dir()
        {
            files.push(path);
        }
    }
    files.sort();
    files.iter().map(|path| read(path)).collect()
}

fn read(path: &Path) -> Result<Source, Vec<Diagnostic>> {
    let text = fs::read_to_string(path).map_err(|e| read_error(path, &e))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| read_error(path, &std::io::ErrorKind::InvalidData.into()))?
        .to_owned();
    let parsed = parse(&text, &path.display().to_string());
    if !parsed.diags.is_empty() {
        return Err(parsed.diags);
    }
    Ok(Source {
        name,
        text,
        program: parsed.program,
    })
}

fn read_error(path: &Path, error: &std::io::Error) -> Vec<Diagnostic> {
    let file = path.display().to_string();
    vec![prpl_diag::driver::source_read(&file, 1, &file, error)]
}
