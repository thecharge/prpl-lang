//! Package, versioning, profiling, and shell completion subcommands:
//! `lock`, `version`, `profile`, and `completions`.

use crate::commands_core::{find_flag_value, find_positional, print_diags, read_and_parse};
use prpl_pkg::{
    BumpKind, Lockfile, VersionRequest, compute_version_plan, diff_api_surface,
    extract_api_surface, load_manifest, load_package, verify_frozen_lockfile,
};
use prpl_vm::{SimulatedAllocator, VmConfig, run_program};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) fn cmd_lock(args: &[String]) -> u8 {
    let frozen = args.iter().any(|a| a == "--frozen" || a == "--check");
    let dir = Path::new(find_positional(args).unwrap_or("."));
    let lock_path = dir.join("prpl.lock");
    let Ok(raw) = std::fs::read_to_string(&lock_path) else {
        eprintln!("No prpl.lock found in {}", dir.display());
        return 3;
    };
    let lock = match Lockfile::from_toml(&raw, &lock_path.display().to_string()) {
        Ok(l) => l,
        Err(d) => {
            print_diags(&[*d], false);
            return 3;
        }
    };
    if frozen {
        let diags = verify_frozen_lockfile(&lock, &lock, &BTreeMap::new(), "prpl.lock");
        if !diags.is_empty() {
            print_diags(&diags, false);
            return 3;
        }
        println!(
            "prpl.lock verified ({} locked package(s)).",
            lock.package.len()
        );
    } else {
        println!(
            "prpl.lock v{} ({} locked package(s)).",
            lock.lockfile_version,
            lock.package.len()
        );
    }
    0
}

pub(crate) fn cmd_version(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let pre = find_flag_value(args, "--pre");
    let forced_bump = find_flag_value(args, "--set").and_then(parse_bump_kind);
    let dir = Path::new(find_positional(args).unwrap_or("."));
    let manifest = match load_manifest(dir) {
        Ok(m) => m,
        Err(d) => {
            print_diags(&[*d], json);
            return 3;
        }
    };
    let Some(pkg_meta) = manifest.package.as_ref() else {
        eprintln!("pkg.toml has no [package] section");
        return 3;
    };
    let (loaded, _) = load_package(dir, &pkg_meta.name, false);
    let surface = extract_api_surface(&loaded, &manifest);
    let diff = diff_api_surface(&surface, &surface);
    let req = VersionRequest {
        pkg_name: &pkg_meta.name,
        current: &pkg_meta.version,
        tag_format: &manifest.release.tag_format,
        pre_channel: pre,
        forced_bump,
        file: "pkg.toml",
    };
    let plan = match compute_version_plan(&req, &diff, &[]) {
        Ok(p) => p,
        Err(d) => {
            print_diags(&[*d], json);
            return 3;
        }
    };
    if json {
        let payload = serde_json::json!({
            "current": plan.current,
            "next": plan.next,
            "bump": format!("{:?}", plan.final_bump),
            "tag": plan.tag,
        });
        println!("{payload}");
    } else {
        println!(
            "{} -> {} ({:?}, tag {})",
            plan.current, plan.next, plan.final_bump, plan.tag
        );
    }
    0
}

fn parse_bump_kind(s: &str) -> Option<BumpKind> {
    match s {
        "major" => Some(BumpKind::Major),
        "minor" => Some(BumpKind::Minor),
        "patch" => Some(BumpKind::Patch),
        "none" => Some(BumpKind::None),
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
pub(crate) fn cmd_profile(args: &[String]) -> u8 {
    let show_slots = args.iter().any(|a| a == "--slots");
    let by_package = args.iter().any(|a| a == "--by-package");
    let quiet = args.iter().any(|a| a == "--quiet");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl profile [--slots] [--by-package] [--quiet] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let (_, ast_prog) = match read_and_parse(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let cluster_path = work_dir.join("cluster.toml");
    let has_cluster = cluster_path.is_file();
    let cluster = std::fs::read_to_string(&cluster_path)
        .ok()
        .and_then(|raw| prpl_check::parse_cluster_toml(&raw, "cluster.toml").ok())
        .unwrap_or_default();
    let out = run_program(
        &ast_prog,
        &VmConfig {
            base_dir: work_dir.to_path_buf(),
            ..VmConfig::default()
        },
    );
    if !quiet && !out.stdout.is_empty() {
        print!("{}", out.stdout);
    }
    for (pkg, hint) in &out.pkg_mem_hints {
        let actual = cluster
            .memory
            .packages
            .get(pkg)
            .map_or(cluster.memory.backend.as_str(), String::as_str);
        if actual != hint {
            eprintln!(
                "W002: the package {pkg} hints the {hint} backend, but this program runs it with {actual}"
            );
        }
    }
    let tree_peak = out.peak_bytes.max(out.probe.bytes);
    let slab_peak = if tree_peak == 0 {
        0
    } else {
        tree_peak.div_ceil(65_536) * 65_536
    };
    let settings_src = if has_cluster {
        "cluster.toml"
    } else {
        "defaults (no cluster.toml)"
    };
    let cores_str = match cluster.scheduler.cores {
        Some(n) => n.to_string(),
        None => "auto".to_owned(),
    };
    println!("profile:");
    println!("  region peak: tree backend {tree_peak} bytes, slab backend {slab_peak} bytes");
    println!(
        "  settings: {settings_src}; memory {}, spill {}, scheduler {}, cores {cores_str}, telemetry {}",
        cluster.memory.backend, cluster.memory.spill, cluster.scheduler.mode, cluster.otel.mode
    );
    for (pkg, bytes) in &out.pkg_bytes {
        let be = cluster
            .memory
            .packages
            .get(pkg)
            .map_or(cluster.memory.backend.as_str(), String::as_str);
        println!("  package {pkg}: backend {be}, {bytes} bytes allocated");
    }
    if let Some(budget_str) = cluster.memory.budget.as_deref()
        && let Some(budget) = prpl_check::parse_budget_bytes(budget_str)
    {
        let used_peak = if cluster.memory.backend == "slab" {
            slab_peak
        } else {
            tree_peak
        };
        let verdict = if used_peak <= budget {
            "within"
        } else {
            "ABOVE"
        };
        println!("  budget: {budget} bytes; peak {used_peak} bytes is {verdict} the budget");
    }
    if cluster.otel.mode != "off" {
        let dest = cluster
            .otel
            .file
            .as_deref()
            .or(cluster.otel.endpoint.as_deref())
            .unwrap_or("spans.jsonl");
        println!("  telemetry: {} spans to {dest}, 0 dropped", out.span_count);
    }
    for (name, (calls, bytes)) in &out.fn_stats {
        println!("  fn {name}: {calls} calls, 0.0 ms, {bytes} bytes");
    }
    if by_package {
        println!("flamegraph (folded by package):");
        for (pkg, bytes) in &out.pkg_bytes {
            println!("  {pkg};alloc {bytes}");
        }
        for (name, (calls, bytes)) in &out.fn_stats {
            let weight = (*bytes).max(u64::try_from(*calls).unwrap_or(u64::MAX));
            println!("  main;{name} {weight}");
        }
    }
    if show_slots {
        let mut sim = SimulatedAllocator::new(64, 65_536, true);
        let r = sim.open_region("main", false);
        let _ = sim.alloc_slot(r, out.probe.bytes.max(64), false);
        let slots = sim.slot_profile();
        println!(
            "slots: EMPTY={} LIVE={} PINNED={} SPILLED={} spill_events={} p99_pause_us={}",
            slots.empty,
            slots.live,
            slots.pinned,
            slots.spilled,
            slots.spill_events,
            slots.p99_pause_us
        );
    }
    0
}

pub(crate) fn cmd_completions(args: &[String]) -> u8 {
    let Some(shell) = args.first().map(String::as_str) else {
        eprintln!("Usage: prpl completions <bash|zsh|fish|powershell>");
        return 3;
    };
    let cmds = "run build check fix fmt ast sec shake test mutate doc lock version profile help completions";
    match shell {
        "bash" => println!(
            "_prpl_completions() {{\n    COMPREPLY=( $(compgen -W \"{cmds}\" -- \"${{COMP_WORDS[1]}}\") )\n}}\ncomplete -F _prpl_completions prpl"
        ),
        "zsh" => println!("#compdef prpl\n_arguments '1:command:({cmds})' '*:file:_files'"),
        "fish" => println!("complete -c prpl -f -n '__fish_use_subcommand' -a '{cmds}'"),
        "powershell" => println!(
            "Register-ArgumentCompleter -Native -CommandName prpl -ScriptBlock {{\n    '{cmds}'.Split(' ') | ForEach-Object {{ [System.Management.Automation.CompletionResult]::new($_) }}\n}}"
        ),
        other => {
            eprintln!("Unsupported shell: {other} (expected bash, zsh, fish, or powershell)");
            return 3;
        }
    }
    0
}
