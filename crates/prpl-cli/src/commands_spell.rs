//! Package-scoped spelling checks and safe corrections for source and documentation.

mod transaction;
use crate::commands_core::{find_flag_value, find_positional, print_diags};
use prpl_diag::cli_message;
use prpl_spell::{SpellChecker, SpellConfig, SpellIssue};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use transaction::Edit;

pub(crate) fn cmd_spell(args: &[String]) -> u8 {
    let fix_mode = args.iter().any(|a| a == "--fix");
    let json_mode = args.iter().any(|a| a == "--json");
    let target_str = find_positional(args).unwrap_or(".");
    let target = Path::new(target_str);
    if let Err(error) = fs::metadata(target) {
        eprintln!(cli_message!(spell_read), target.display(), error);
        return 3;
    }
    let base_dir = if target.is_dir() {
        target
    } else {
        target
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    };
    let base_dir = base_dir
        .canonicalize()
        .unwrap_or_else(|_| base_dir.to_owned());
    let owner = SpellConfig::package_root(&base_dir).unwrap_or_else(|| base_dir.clone());
    let cfg = match spell_config(args, &owner, &base_dir, json_mode) {
        Ok(cfg) => cfg,
        Err(code) => return code,
    };
    let max_depth = cfg.max_depth;
    let mut checkers = BTreeMap::from([(owner, SpellChecker::new(cfg))]);
    let mut files = Vec::new();
    if let Err(code) = collect_spell_files(target, 0, max_depth, &mut files) {
        return code;
    }
    files.sort();

    let mut report = SpellReport::default();
    for path in &files {
        let absolute = path.canonicalize().unwrap_or_else(|_| path.clone());
        let owner = absolute
            .parent()
            .and_then(SpellConfig::package_root)
            .unwrap_or_else(|| base_dir.clone());
        if !checkers.contains_key(&owner) {
            let loaded = match spell_config(args, &owner, &base_dir, json_mode) {
                Ok(cfg) => cfg,
                Err(code) => return code,
            };
            checkers.insert(owner.clone(), SpellChecker::new(loaded));
        }
        let checker = &checkers[&owner];
        let label = absolute
            .strip_prefix(&owner)
            .unwrap_or(&absolute)
            .to_string_lossy();
        let display = absolute.strip_prefix(&base_dir).unwrap_or(&absolute);
        if let Err(code) = report.inspect(path, &label, display, checker, fix_mode, json_mode) {
            return code;
        }
    }
    if !report.edits.is_empty() {
        if let Err(code) = verify_bindings(&report.edits, &base_dir, json_mode) {
            return code;
        }
        if let Err((path, error)) = transaction::commit(&report.edits) {
            eprintln!(cli_message!(cannot_write), path.display(), error);
            return 3;
        }
    }
    emit_spell_report(
        &report.issues,
        files.len(),
        fix_mode,
        report.fixed,
        json_mode,
    )
}

fn verify_bindings(edits: &[Edit], base: &Path, json: bool) -> Result<(), u8> {
    let source_file = |path: &Path| {
        path.extension().and_then(|ext| ext.to_str()) == Some(prpl_constants::PRPL_FILE_EXT)
    };
    let planned: BTreeMap<_, _> = edits
        .iter()
        .filter(|edit| source_file(&edit.path))
        .map(|edit| {
            (
                edit.path
                    .canonicalize()
                    .unwrap_or_else(|_| edit.path.clone()),
                edit.updated.as_str(),
            )
        })
        .collect();
    if planned.is_empty() {
        return Ok(());
    }
    let report = |diagnostic: Box<prpl_diag::Diagnostic>| {
        print_diags(&[*diagnostic], json);
        1
    };
    let root = prpl_pkg::manifest::lock_directory(base)
        .map_err(report)?
        .unwrap_or_else(|| base.to_owned());
    let mut files = Vec::new();
    collect_spell_files(&root, 0, 0, &mut files)?;
    files.sort();
    let mut bindings = prpl_spell::ModuleBindings::default();
    let mut sources = Vec::new();
    for path in files.into_iter().filter(|path| source_file(path)) {
        let text = fs::read_to_string(&path).map_err(|error| {
            eprintln!(cli_message!(file_read_error), path.display(), error);
            3
        })?;
        let edited = planned.get(&path).copied().unwrap_or(&text);
        bindings
            .register(
                path.parent().unwrap_or(base),
                &path.to_string_lossy(),
                &text,
                edited,
            )
            .map_err(report)?;
        sources.push((path, text));
    }
    for (path, text) in sources {
        let edited = planned.get(&path).copied().unwrap_or(&text);
        bindings
            .verify(
                path.parent().unwrap_or(base),
                &path.to_string_lossy(),
                &text,
                edited,
                prpl_pkg::bundle::local_import,
            )
            .map_err(report)?;
    }
    Ok(())
}

#[derive(Default)]
struct SpellReport {
    issues: Vec<SpellIssue>,
    edits: Vec<Edit>,
    fixed: usize,
}

impl SpellReport {
    fn inspect(
        &mut self,
        path: &Path,
        label: &str,
        display: &Path,
        checker: &SpellChecker,
        fix: bool,
        json: bool,
    ) -> Result<(), u8> {
        let source = fs::read_to_string(path).map_err(|error| {
            eprintln!(cli_message!(file_read_error), path.display(), error);
            3
        })?;
        let markdown = path.extension().and_then(|ext| ext.to_str())
            == Some(prpl_constants::MARKDOWN_FILE_EXT);
        let check = |text: &str| {
            if markdown {
                checker.check_markdown(label, text)
            } else {
                checker.check_prpl(label, text)
            }
        };
        let mut issues = check(&source);
        if fix && !issues.is_empty() {
            let (updated, count) =
                checker
                    .checked_fixes(&source, &issues)
                    .map_err(|diagnostic| {
                        print_diags(&[*diagnostic], json);
                        1
                    })?;
            if count > 0 {
                issues = check(&updated);
                self.edits.push(Edit {
                    path: path.to_owned(),
                    original: source,
                    updated,
                });
                self.fixed += count;
            }
        }
        for issue in &mut issues {
            issue.file = display.to_string_lossy().into_owned();
        }
        self.issues.extend(issues);
        Ok(())
    }
}

fn spell_config(
    args: &[String],
    owner: &Path,
    base_dir: &Path,
    json: bool,
) -> Result<prpl_spell::SpellConfig, u8> {
    let manifest = owner.join(prpl_constants::MANIFEST_FILE);
    let mut cfg = if manifest.is_file() {
        let raw = fs::read_to_string(&manifest).map_err(|error| {
            eprintln!(cli_message!(spell_read), manifest.display(), error);
            3
        })?;
        let Some(mut parsed) = prpl_spell::SpellConfig::from_manifest(&raw) else {
            if let Err(diag) = prpl_pkg::load_manifest(owner) {
                print_diags(&[*diag], json);
            } else {
                eprintln!(cli_message!(option_value), "[spell]");
            }
            return Err(3);
        };
        parsed.load_dictionary_file(owner);
        parsed
    } else {
        prpl_spell::SpellConfig::default()
    };
    if let Some(dictionary) = find_flag_value(args, "--dict") {
        cfg.load_explicit_dictionary(&base_dir.join(dictionary));
    }
    if let Some(depth_str) = find_flag_value(args, "--max-depth")
        && let Ok(depth_val) = depth_str.parse::<usize>()
    {
        cfg.max_depth = depth_val;
    }
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--exclude"
            && let Some(pat) = args.get(i + 1)
        {
            cfg.exclude_paths.push(pat.clone());
            i += 2;
            continue;
        }
        i += 1;
    }
    Ok(cfg)
}

fn emit_spell_report(
    issues: &[SpellIssue],
    file_count: usize,
    fix_mode: bool,
    fixed_total: usize,
    json_mode: bool,
) -> u8 {
    if json_mode {
        let payload = serde_json::json!({
            "files_checked": file_count,
            "fixed": fixed_total,
            "issues": issues,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
        );
        return u8::from(!issues.is_empty());
    }
    if fix_mode {
        println!(cli_message!(spell_fixed), fixed_total, file_count);
        if issues.is_empty() {
            return 0;
        }
    }
    if issues.is_empty() {
        println!(cli_message!(spell_clean), file_count);
        return 0;
    }
    for issue in issues {
        let hint = issue.suggestions.join(", ");
        eprintln!(
            cli_message!(spell_hint),
            issue.file, issue.line, issue.column, issue.word, issue.kind, hint
        );
    }
    eprintln!(cli_message!(spell_issue_count), issues.len(), file_count);
    1
}

fn collect_spell_files(
    target: &Path,
    depth: usize,
    max_depth: usize,
    acc: &mut Vec<PathBuf>,
) -> Result<(), u8> {
    let report = |error: std::io::Error| {
        eprintln!(cli_message!(spell_read), target.display(), error);
        3
    };
    if target.is_file() {
        acc.push(target.to_path_buf());
        return Ok(());
    }
    if !target.is_dir() || (max_depth > 0 && depth >= max_depth) {
        return Ok(());
    }
    for entry in fs::read_dir(target).map_err(report)? {
        let entry = entry.map_err(report)?;
        let kind = entry.file_type().map_err(report)?;
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if prpl_constants::is_skipped_dir(name) {
            continue;
        }
        if kind.is_dir() {
            collect_spell_files(&path, depth + 1, max_depth, acc)?;
        } else if kind.is_file()
            && matches!(
                path.extension().and_then(|e| e.to_str()),
                Some(prpl_constants::PRPL_FILE_EXT | prpl_constants::MARKDOWN_FILE_EXT)
            )
        {
            acc.push(path);
        }
    }
    Ok(())
}
