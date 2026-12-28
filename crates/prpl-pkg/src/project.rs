//! Package-local source selection for editors and inspection commands.
//! Never resolve dependencies or fetch code during an editor query.

use prpl_constants::MANIFEST_FILE;
use prpl_syntax::parser::ParseOutput;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// True for a non-test library source beside the entry point.
pub fn sibling(entry: &Path, path: &Path) -> bool {
    entry.parent() == path.parent()
        && entry != path
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| {
                path.extension()
                    .is_some_and(|ext| ext == prpl_constants::PRPL_FILE_EXT)
                    && !name.ends_with("_test.prpl")
                    && name != "main.prpl"
            })
}

/// Read regular package files only. Do not follow sibling symlinks.
pub fn disk_sources(entry: &Path) -> std::io::Result<BTreeMap<PathBuf, String>> {
    let mut files = BTreeMap::new();
    let dir = entry.parent().unwrap_or(Path::new(""));
    if !dir.join(MANIFEST_FILE).is_file() {
        return Ok(files);
    }
    let root = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    for child in std::fs::read_dir(root)? {
        let child = child?;
        let path = dir.join(child.file_name());
        if sibling(entry, &path) && child.file_type()?.is_file() {
            files.insert(path.clone(), std::fs::read_to_string(path)?);
        }
    }
    Ok(files)
}

/// Keep every file's original line numbers and the entry's binding offsets.
pub fn prepend<'a>(parsed: &mut ParseOutput, sources: impl Iterator<Item = (&'a Path, &'a str)>) {
    let mut items = Vec::new();
    for (path, text) in sources {
        let label = path.display().to_string();
        let mut other = prpl_syntax::parse(text, &label);
        prpl_syntax::link::scope_imports(&mut other.program.items);
        prpl_syntax::link::scope_file_locals(&label, &mut other.program.items);
        parsed.diags.extend(other.diags);
        items.extend(other.program.items);
    }
    items.append(&mut parsed.program.items);
    parsed.program.items = items;
}
