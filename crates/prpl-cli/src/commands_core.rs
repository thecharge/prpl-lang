//! Core compiler & execution subcommands: `run`, `build`, `check`, `fix`,
//! `fmt`, `ast`, `sec`, and `shake`.

use prpl_backend::BackendAdapter;
use prpl_backend_c11::{
    C11Backend, EmbeddedArch, build_rootless_container_bundle, compile_c11_to_binary,
    compile_embedded_object,
};
use prpl_check::{
    ast_metadata_to_json, check_compliance_and_security, check_level_gates, check_program,
};
use prpl_diag::{Diagnostic, apply_patches, to_json};
use prpl_expand::shake_program;
use prpl_pir::{PirModule, lower_program};
use prpl_pkg::ComplianceConfig;
use prpl_syntax::ast::Program;
use prpl_syntax::{format_source, is_canonical, parse};
use prpl_vm::{VmConfig, run_program};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn read_and_parse(path: &Path) -> Result<(String, Program), Vec<Diagnostic>> {
    let file = path.display().to_string();
    let src = std::fs::read_to_string(path).map_err(|e| {
        vec![Diagnostic::error(
            "E001",
            &file,
            1,
            format!("cannot read {file}"),
            format!("File error: {e}"),
            "Check that the file path exists.",
        )]
    })?;
    let parsed = parse(&src, &file);
    if parsed.diags.is_empty() {
        Ok((src, parsed.program))
    } else {
        Err(parsed.diags)
    }
}

pub(crate) fn parse_and_check(
    path: &Path,
) -> Result<(String, Program, PirModule), Vec<Diagnostic>> {
    let file = path.display().to_string();
    let (src, prog) = read_and_parse(path)?;
    let checked = check_program(&prog, &file);
    if !checked.diags.is_empty() {
        return Err(checked.diags);
    }
    let pir = lower_program(&prog, &checked);
    Ok((src, prog, pir))
}

pub(crate) fn print_diags(diags: &[Diagnostic], json: bool) {
    if json {
        if let Ok(rendered) = to_json(diags) {
            println!("{rendered}");
        }
    } else {
        for d in diags {
            eprintln!("{d}");
        }
    }
}

pub(crate) fn find_positional(args: &[String]) -> Option<&str> {
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(
            a.as_str(),
            "-o" | "--level" | "--pre" | "--set" | "--registry" | "--branch" | "--profile"
        ) {
            skip_next = true;
            continue;
        }
        if !a.starts_with('-') {
            return Some(a.as_str());
        }
    }
    None
}

pub(crate) fn find_flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let pos = args.iter().position(|a| a == flag)?;
    args.get(pos + 1).map(String::as_str)
}

pub(crate) fn cmd_check(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let level = find_flag_value(args, "--level")
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(3);
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl check [--json] [--level 1|2|3] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let (_, prog) = match read_and_parse(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, json);
            return 3;
        }
    };
    let mut diags = check_program(&prog, file).diags;
    diags.extend(check_level_gates(&prog, level, file));
    let (_, sec_diags) = check_compliance_and_security(&prog, &ComplianceConfig::default(), file);
    diags.extend(sec_diags);
    if diags.is_empty() {
        if json {
            println!("[]");
        }
        0
    } else {
        print_diags(&diags, json);
        3
    }
}

pub(crate) fn cmd_fix(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl fix <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let Ok(src) = std::fs::read_to_string(path) else {
        eprintln!("Cannot read {file}");
        return 3;
    };
    let Err(diags) = parse_and_check(path) else {
        println!("No fixes needed.");
        return 0;
    };
    let (patched, count) = apply_patches(&src, file, &diags);
    if count > 0 {
        if let Err(e) = std::fs::write(path, patched) {
            eprintln!("Cannot write {file}: {e}");
            return 3;
        }
        println!("Applied {count} fix(es) to {file}.");
    } else {
        println!("No automated patches available.");
    }
    0
}

pub(crate) fn cmd_fmt(args: &[String]) -> u8 {
    let check_only = args.iter().any(|a| a == "--check");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl fmt [--check] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let Ok(src) = std::fs::read_to_string(path) else {
        eprintln!("Cannot read {file}");
        return 3;
    };
    if check_only {
        if is_canonical(&src) {
            return 0;
        }
        eprintln!("{file} is not canonical. Run prpl fmt {file}.");
        return 1;
    }
    let formatted = format_source(&src);
    if let Err(e) = std::fs::write(path, formatted) {
        eprintln!("Cannot write {file}: {e}");
        return 3;
    }
    0
}

pub(crate) fn cmd_ast(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl ast [--json] <file.prpl>");
        return 3;
    };
    let (_, prog) = match read_and_parse(Path::new(file)) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, json);
            return 3;
        }
    };
    let (meta, _) = check_compliance_and_security(&prog, &ComplianceConfig::default(), file);
    if json {
        println!("{}", ast_metadata_to_json(&meta));
    } else {
        println!(
            "AST {file}: {} item(s), {} fn(s), {} escape hatch(es)",
            prog.items.len(),
            meta.functions.len(),
            meta.escape_hatches.len()
        );
    }
    0
}

pub(crate) fn cmd_sec(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl sec [--json] <file.prpl>");
        return 3;
    };
    let (_, prog) = match read_and_parse(Path::new(file)) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, json);
            return 3;
        }
    };
    let (_, diags) = check_compliance_and_security(&prog, &ComplianceConfig::default(), file);
    if diags.is_empty() {
        println!("Security checks passed: 0 findings.");
        0
    } else {
        print_diags(&diags, json);
        3
    }
}

pub(crate) fn cmd_shake(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl shake <file.prpl>");
        return 3;
    };
    let (_, prog) = match read_and_parse(Path::new(file)) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let res = shake_program(&prog, false);
    println!(
        "shake {file}: kept {} reachable symbol(s), pruned {} unreachable symbol(s)",
        res.kept.len(),
        res.removed.len()
    );
    0
}

pub(crate) fn cmd_build(args: &[String]) -> u8 {
    let emit_c = args.iter().any(|a| a == "--emit-c");
    let container = args.iter().any(|a| a == "--container");
    let profile = find_flag_value(args, "--profile");
    let out_path = find_flag_value(args, "-o").map(PathBuf::from);
    let Some(file) = find_positional(args) else {
        eprintln!(
            "Usage: prpl build <file.prpl> [-o <out>] [--emit-c|--profile embedded|--container]"
        );
        return 3;
    };
    let path = Path::new(file);
    let pir = match parse_and_check(path) {
        Ok((_, _, pir)) => pir,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    if profile == Some("embedded") {
        let obj = out_path.unwrap_or_else(|| path.with_extension("o"));
        return match compile_embedded_object(&pir, EmbeddedArch::ArmCortexM4, 4096, &obj) {
            Ok(rep) => {
                println!(
                    "Built no_std embedded object {} ({} bytes, target={})",
                    obj.display(),
                    rep.object_bytes,
                    rep.target
                );
                0
            }
            Err(e) => {
                eprintln!("{e}");
                3
            }
        };
    }
    if container {
        let dir = out_path.unwrap_or_else(|| path.with_extension("oci"));
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
        return match build_rootless_container_bundle(&pir, name, &dir) {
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
        };
    }
    let c_src = match C11Backend.emit(&pir) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Backend error: {e}");
            return 3;
        }
    };
    if emit_c {
        print!("{c_src}");
        return 0;
    }
    let bin = out_path.unwrap_or_else(|| path.with_extension(""));
    if let Err(e) = compile_c11_to_binary(&c_src, &bin) {
        eprintln!("{e}");
        return 3;
    }
    0
}

pub(crate) fn cmd_run(args: &[String]) -> u8 {
    let use_vm = args.iter().any(|a| a == "--vm");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl run [--vm] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if use_vm {
        return run_on_vm(path, work_dir);
    }
    let pir = match parse_and_check(path) {
        Ok((_, _, pir)) => pir,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let c_src = match C11Backend.emit(&pir) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Backend error: {e}");
            return 3;
        }
    };
    let tmp_bin = temp_bin_path("run");
    if let Err(e) = compile_c11_to_binary(&c_src, &tmp_bin) {
        eprintln!("{e}");
        return 3;
    }
    let status = Command::new(&tmp_bin).current_dir(work_dir).status();
    let _ = std::fs::remove_file(&tmp_bin);
    match status {
        Ok(s) => u8::try_from(s.code().unwrap_or(1)).unwrap_or(1),
        Err(e) => {
            eprintln!("Run failed: {e}");
            2
        }
    }
}

fn run_on_vm(path: &Path, work_dir: &Path) -> u8 {
    let (_, prog) = match read_and_parse(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let out = run_program(
        &prog,
        &VmConfig {
            base_dir: work_dir.to_path_buf(),
            ..VmConfig::default()
        },
    );
    print!("{}", out.stdout);
    if let Some(f) = &out.fault {
        eprintln!("{}: {} (line {})", f.code, f.message, f.line);
    } else if let Some(msg) = &out.exit_message {
        eprintln!("{msg}");
    }
    u8::try_from(out.exit_code).unwrap_or(1)
}

pub(crate) fn temp_bin_path(tag: &str) -> PathBuf {
    let pid = std::process::id();
    std::env::temp_dir().join(format!("prpl_{tag}_{pid}"))
}
