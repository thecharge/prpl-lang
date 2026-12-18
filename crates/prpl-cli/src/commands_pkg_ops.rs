//! Package, versioning, profiling, and shell completion subcommands:
//! `lock`, `version`, `profile`, and `completions`.

use crate::commands_core::{find_flag_value, find_positional, print_diags, read_and_parse};
use prpl_diag::cli_message;
use prpl_pkg::{
    ApiSurface, BumpKind, FetchOptions, LOCKFILE_VERSION, LockedPackage, LockedRoot, LockedSource,
    Lockfile, Manifest, VersionRequest, compute_version_plan, diff_api_surface, diff_lockfiles,
    extract_api_surface, fetch_dependency_with_options, load_manifest, load_package,
    load_workspace, verify_frozen_lockfile,
};
use prpl_vm::{SimulatedAllocator, VmConfig, run_program};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn cmd_lock(args: &[String]) -> u8 {
    let frozen = args.iter().any(|a| a == "--frozen" || a == "--check");
    let upgrade = args.iter().any(|a| a == "--upgrade");
    let offline = args.iter().any(|a| a == "--offline");
    let dir = Path::new(find_positional(args).unwrap_or("."));
    let lock_path = dir.join("prpl.lock");

    let manifest = match load_manifest(dir) {
        Ok(m) => m,
        Err(d) => {
            print_diags(&[*d], false);
            return 3;
        }
    };

    let (expected_lock, cached_paths) = match resolve_local_lockfile(dir, &manifest, offline) {
        Ok(ok) => ok,
        Err(d) => {
            print_diags(&[*d], false);
            return 3;
        }
    };

    if frozen {
        let Ok(raw) = std::fs::read_to_string(&lock_path) else {
            eprintln!(cli_message!(missing_lock), dir.display());
            return 3;
        };
        let lock = match Lockfile::from_toml(&raw, &lock_path.display().to_string()) {
            Ok(l) => l,
            Err(d) => {
                print_diags(&[*d], false);
                return 3;
            }
        };
        let cached_refs: BTreeMap<String, &Path> = cached_paths
            .iter()
            .map(|(k, v)| (k.clone(), v.as_path()))
            .collect();
        let diags = verify_frozen_lockfile(&lock, &expected_lock, &cached_refs, "prpl.lock");
        if !diags.is_empty() {
            print_diags(&diags, false);
            return 3;
        }
        println!(
            "prpl.lock verified ({} locked package(s)).",
            lock.package.len()
        );
        return 0;
    }

    let prev = std::fs::read_to_string(&lock_path)
        .ok()
        .and_then(|raw| Lockfile::from_toml(&raw, "prpl.lock").ok());
    let toml_out = match expected_lock.to_canonical_toml() {
        Ok(t) => t,
        Err(d) => {
            print_diags(&[*d], false);
            return 3;
        }
    };
    if let Err(e) = std::fs::write(&lock_path, &toml_out) {
        eprintln!(cli_message!(write_path), lock_path.display(), e);
        return 4;
    }
    if let Some(old) = prev {
        let diff = diff_lockfiles(&old, &expected_lock);
        println!(
            "Updated prpl.lock v{} ({} locked package(s): +{} added, -{} removed, {} upgraded{}).",
            expected_lock.lockfile_version,
            expected_lock.package.len(),
            diff.added.len(),
            diff.removed.len(),
            diff.upgraded.len(),
            if upgrade { ", upgrade mode" } else { "" }
        );
    } else {
        println!(
            "Generated prpl.lock v{} ({} locked package(s)).",
            expected_lock.lockfile_version,
            expected_lock.package.len()
        );
    }
    0
}

fn resolve_local_lockfile(
    dir: &Path,
    manifest: &Manifest,
    offline: bool,
) -> prpl_pkg::PkgResult<(Lockfile, BTreeMap<String, PathBuf>)> {
    let mut roots = Vec::new();
    let mut locked_pkgs: BTreeMap<String, LockedPackage> = BTreeMap::new();
    let mut cached_paths: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut visited = BTreeSet::new();
    let cache_dir = prpl_pkg::lockfile::dependency_cache(dir);
    let opts = FetchOptions {
        offline,
        mirrors: manifest.mirrors.clone(),
        auth: manifest.auth.clone(),
    };

    if manifest.workspace.is_some() {
        let ws = load_workspace(dir).map_err(|mut ds| {
            Box::new(
                ds.pop()
                    .unwrap_or_else(|| prpl_diag::workspace::unreadable_members("pkg.toml")),
            )
        })?;
        for member in ws.members.values() {
            if let Some(pkg) = &member.manifest.package {
                let (loaded, _) = load_package(&member.dir, &pkg.name, false);
                let surface = extract_api_surface(&loaded, &member.manifest);
                roots.push(LockedRoot {
                    name: pkg.name.clone(),
                    version: pkg.version.clone(),
                    api_sha256: surface.api_sha256(),
                });
            }
            collect_locked_deps(
                &member.dir,
                &member.manifest,
                &cache_dir,
                &opts,
                &mut visited,
                &mut locked_pkgs,
                &mut cached_paths,
            )?;
        }
    } else {
        if let Some(pkg) = &manifest.package {
            let (loaded, _) = load_package(dir, &pkg.name, false);
            let surface = extract_api_surface(&loaded, manifest);
            roots.push(LockedRoot {
                name: pkg.name.clone(),
                version: pkg.version.clone(),
                api_sha256: surface.api_sha256(),
            });
        }
        collect_locked_deps(
            dir,
            manifest,
            &cache_dir,
            &opts,
            &mut visited,
            &mut locked_pkgs,
            &mut cached_paths,
        )?;
    }

    let lock = Lockfile {
        lockfile_version: LOCKFILE_VERSION,
        prpl_toolchain: manifest
            .package
            .as_ref()
            .and_then(|p| p.prpl.clone())
            .unwrap_or_else(|| format!(">={}", env!("CARGO_PKG_VERSION"))),
        root: roots,
        package: locked_pkgs.into_values().collect(),
    };
    Ok((lock, cached_paths))
}

#[allow(clippy::too_many_arguments)]
fn collect_locked_deps(
    base_dir: &Path,
    manifest: &Manifest,
    cache_dir: &Path,
    opts: &FetchOptions,
    visited: &mut BTreeSet<PathBuf>,
    locked_pkgs: &mut BTreeMap<String, LockedPackage>,
    cached_paths: &mut BTreeMap<String, PathBuf>,
) -> prpl_pkg::PkgResult<()> {
    for (alias, dep) in &manifest.dependencies {
        let detailed = dep.detailed();
        let fetched = fetch_dependency_with_options(
            alias,
            &detailed,
            base_dir,
            &manifest.registries,
            cache_dir,
            opts,
        )?;
        let dep_dir = fetched.root_dir;
        let canon = std::fs::canonicalize(&dep_dir).unwrap_or_else(|_| dep_dir.clone());
        if !visited.insert(canon) {
            continue;
        }
        let dep_manifest = load_manifest(&dep_dir)?;
        let (name, version, owner, license) = dep_manifest.package.as_ref().map_or_else(
            || (alias.clone(), "0.0.0".to_owned(), None, None),
            |p| {
                (
                    p.name.clone(),
                    p.version.clone(),
                    p.owner.clone(),
                    p.license.clone(),
                )
            },
        );
        let major = version.split('.').next().unwrap_or("0");
        let identity = format!("{name}@{major}");
        let freeze_reason = manifest
            .freeze
            .iter()
            .find(|f| f.package == identity || f.package == name)
            .map(|f| f.reason.clone());
        let child_deps: Vec<String> = dep_manifest.dependencies.keys().cloned().collect();
        locked_pkgs.insert(
            identity.clone(),
            LockedPackage {
                identity: identity.clone(),
                version,
                owner,
                license,
                frozen: freeze_reason.is_some(),
                freeze_reason,
                source: LockedSource::from(&fetched.source),
                tree_sha256: fetched.tree_sha256,
                artifact_sha256: fetched.artifact_sha256,
                provenance: None,
                capabilities: dep_manifest.capabilities.clone(),
                memory_contract: dep_manifest.memory.clone(),
                deps: child_deps,
            },
        );
        cached_paths.insert(identity, dep_dir.clone());
        collect_locked_deps(
            &dep_dir,
            &dep_manifest,
            cache_dir,
            opts,
            visited,
            locked_pkgs,
            cached_paths,
        )?;
    }
    Ok(())
}

pub(crate) fn cmd_version(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let pre = find_flag_value(args, "--pre");
    let forced_bump = match find_flag_value(args, "--set") {
        Some(value) => {
            let Some(bump) = parse_bump_kind(value) else {
                eprintln!(cli_message!(option_value), "--set");
                return 3;
            };
            Some(bump)
        }
        None => None,
    };
    let baseline_flag = find_flag_value(args, "--baseline");
    let dir = Path::new(find_positional(args).unwrap_or("."));
    let manifest = match load_manifest(dir) {
        Ok(m) => m,
        Err(d) => {
            print_diags(&[*d], json);
            return 3;
        }
    };
    let Some(pkg_meta) = manifest.package.as_ref() else {
        eprintln!(cli_message!(missing_package_section));
        return 3;
    };
    let (loaded, _) = load_package(dir, &pkg_meta.name, false);
    let surface = extract_api_surface(&loaded, &manifest);
    let baseline_surface = load_baseline_api_surface(dir, &pkg_meta.name, baseline_flag)
        .unwrap_or_else(|| surface.clone());
    let diff = diff_api_surface(&baseline_surface, &surface);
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
        let mut payload = serde_json::json!({
            "current": plan.current,
            "next": plan.next,
            "bump": format!("{:?}", plan.final_bump),
            "tag": plan.tag,
        });
        if args.iter().any(|arg| arg == "--explain") {
            payload["reasons"] = serde_json::json!(plan.reasons);
        }
        println!("{payload}");
    } else {
        println!(
            "{} -> {} ({:?}, tag {})",
            plan.current, plan.next, plan.final_bump, plan.tag
        );
        if args.iter().any(|arg| arg == "--explain") {
            for reason in plan.reasons {
                println!(cli_message!(version_reason), reason);
            }
        }
    }
    0
}

fn load_baseline_api_surface(
    dir: &Path,
    pkg_name: &str,
    baseline_dir: Option<&str>,
) -> Option<ApiSurface> {
    if let Some(bdir) = baseline_dir {
        let bp = Path::new(bdir);
        let bmanifest = load_manifest(bp).ok()?;
        let (bloaded, _) = load_package(bp, pkg_name, false);
        return Some(extract_api_surface(&bloaded, &bmanifest));
    }
    let tag_out = Command::new("git")
        .args([
            "-C",
            &dir.display().to_string(),
            "describe",
            "--tags",
            "--abbrev=0",
        ])
        .output()
        .ok()?;
    if !tag_out.status.success() {
        return None;
    }
    let tag = String::from_utf8_lossy(&tag_out.stdout).trim().to_owned();
    if tag.is_empty() || tag.starts_with('-') {
        return None;
    }
    let tmp = tempfile::tempdir().ok()?;
    let archive_out = Command::new("git")
        .args([
            "-C",
            &dir.display().to_string(),
            "archive",
            "--format=tar",
            "--",
            &tag,
        ])
        .output()
        .ok()?;
    if !archive_out.status.success() {
        return None;
    }
    let mut untar = Command::new("tar")
        .args(["-x", "-C", &tmp.path().display().to_string()])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = untar.stdin.take() {
        use std::io::Write as _;
        let _ = stdin.write_all(&archive_out.stdout);
    }
    if !untar.wait().ok()?.success() {
        return None;
    }
    let bmanifest = load_manifest(tmp.path()).ok()?;
    let (bloaded, _) = load_package(tmp.path(), pkg_name, false);
    Some(extract_api_surface(&bloaded, &bmanifest))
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

fn emit_profile_mem_warnings(out: &prpl_vm::VmOutcome, cluster: &prpl_check::ClusterConfig) {
    for (pkg, hint) in &out.pkg_mem_hints {
        let actual = cluster
            .memory
            .packages
            .get(pkg)
            .map_or(cluster.memory.backend.as_str(), String::as_str);
        if actual != hint {
            eprintln!(cli_message!(backend_hint), pkg, hint, actual);
        }
    }
}

fn print_profile_report(
    out: &prpl_vm::VmOutcome,
    cluster: &prpl_check::ClusterConfig,
    has_cluster: bool,
    otel_mode: &str,
    otel_out: Option<&Path>,
) {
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
    if otel_mode != "off" {
        let dest = otel_out.map_or_else(|| "spans.jsonl".to_owned(), |p| p.display().to_string());
        println!(
            "  telemetry: {} spans to {dest}, 0 dropped",
            out.otel_spans.len().max(out.span_count)
        );
    }
    for (name, (calls, bytes)) in &out.fn_stats {
        let us = out.fn_timings_ns.get(name).copied().unwrap_or(0) / 1000;
        println!(
            "  fn {name}: {calls} calls, {}.{:03} ms, {bytes} bytes",
            us / 1000,
            us % 1000
        );
    }
}

fn print_profile_extras(out: &prpl_vm::VmOutcome, by_package: bool, show_slots: bool) {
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
}

fn read_current_rss_bytes() -> u64 {
    #[cfg(target_os = "linux")]
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmHWM:")
                && let Some(kb) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
            {
                return kb * 1024;
            }
        }
    }
    0
}

fn build_folded_flamegraph(out: &prpl_vm::VmOutcome) -> String {
    use std::fmt::Write as _;
    let mut folded = String::new();
    for (pkg, bytes) in &out.pkg_bytes {
        let _ = writeln!(folded, "{pkg};alloc {bytes}");
    }
    for (name, (calls, bytes)) in &out.fn_stats {
        let us = out.fn_timings_ns.get(name).copied().unwrap_or(0) / 1000;
        let weight = us
            .max(*bytes)
            .max(u64::try_from(*calls).unwrap_or(u64::MAX));
        let _ = writeln!(folded, "main;{name} {weight}");
    }
    folded
}

fn run_native_profile(path: &Path, args: &[String], work_dir: &Path) -> u8 {
    let json_mode = args.iter().any(|a| a == "--json");
    let quiet = args.iter().any(|a| a == "--quiet");
    let tmp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(e) => {
            eprintln!(cli_message!(profile_directory), e);
            return 4;
        }
    };
    let bin = tmp.path().join("prpl_prof_bin");
    let spans_path = tmp.path().join("spans.jsonl");
    let mut build_args = vec![
        path.display().to_string(),
        "-o".to_owned(),
        bin.display().to_string(),
    ];
    if let Some(lvl) = find_flag_value(args, "--level") {
        build_args.push("--level".to_owned());
        build_args.push(lvl.to_owned());
    }
    let bcode = crate::commands_core::cmd_build(&build_args);
    if bcode != 0 {
        return bcode;
    }
    let t0 = std::time::Instant::now();
    let run = Command::new(&bin)
        .current_dir(work_dir)
        .env(prpl_constants::env::OTEL_MODE, "file")
        .env(prpl_constants::env::OTEL_OUT, &spans_path)
        .output();
    let wall_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
    let Ok(out) = run else {
        eprintln!(cli_message!(profile_execution));
        return 4;
    };
    if !quiet && !out.stdout.is_empty() {
        print!("{}", String::from_utf8_lossy(&out.stdout));
    }
    let mut peak_rss = 0u64;
    let mut arena_resets = 0u64;
    let mut span_count = 0usize;
    if let Ok(raw) = std::fs::read_to_string(&spans_path) {
        for line in raw.lines().filter(|l| !l.trim().is_empty()) {
            span_count += 1;
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                if let Some(r) = v.get("rss_peak_bytes").and_then(serde_json::Value::as_u64) {
                    peak_rss = peak_rss.max(r);
                }
                if let Some(a) = v.get("arena_resets").and_then(serde_json::Value::as_u64) {
                    arena_resets = arena_resets.max(a);
                }
            }
        }
    }
    if json_mode {
        let payload = serde_json::json!({
            "mode": "native",
            "wall_us": wall_us,
            "os_rss_peak_bytes": peak_rss,
            "arena_resets": arena_resets,
            "otel_spans": span_count,
            "exit_code": out.status.code().unwrap_or(1),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
        );
    } else {
        println!("profile (native):");
        println!("  wall time: {}.{:03} ms", wall_us / 1000, wall_us % 1000);
        println!(
            "  os rss peak: {peak_rss} bytes, arena resets: {arena_resets}, spans: {span_count}"
        );
    }
    u8::try_from(out.status.code().unwrap_or(1)).unwrap_or(1)
}

pub(crate) fn cmd_profile(args: &[String]) -> u8 {
    let show_slots = args.iter().any(|a| a == "--slots");
    let by_package = args.iter().any(|a| a == "--by-package");
    let quiet = args.iter().any(|a| a == "--quiet");
    let json_mode = args.iter().any(|a| a == "--json");
    let native_mode = args.iter().any(|a| a == "--native");
    let flamegraph_out = find_flag_value(args, "--flamegraph");
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(profile_usage));
        return 3;
    };
    let path = Path::new(file);
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if native_mode && flamegraph_out.is_some() {
        eprintln!(cli_message!(native_flamegraph));
        return 3;
    }
    if native_mode {
        return run_native_profile(path, args, work_dir);
    }
    let (_, ast_prog) = match read_and_parse(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, json_mode);
            return 3;
        }
    };
    let cluster_path = work_dir.join("cluster.toml");
    let has_cluster = cluster_path.is_file();
    let cluster = std::fs::read_to_string(&cluster_path)
        .ok()
        .and_then(|raw| prpl_check::parse_cluster_toml(&raw, "cluster.toml").ok())
        .unwrap_or_default();
    let (otel_mode, otel_out) =
        crate::commands_core::resolve_otel_settings(args, &cluster, work_dir);
    let t0 = std::time::Instant::now();
    let out = run_program(
        &ast_prog,
        &VmConfig {
            base_dir: work_dir.to_path_buf(),
            telemetry_stream: otel_mode == "stream",
            otel_mode: otel_mode.clone(),
            otel_out: otel_out.clone(),
            ..VmConfig::default()
        },
    );
    let wall_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
    let os_rss = read_current_rss_bytes();
    if !quiet && !json_mode && !out.stdout.is_empty() {
        print!("{}", out.stdout);
    }
    if let Some(fg_path) = flamegraph_out {
        let folded = build_folded_flamegraph(&out);
        if let Err(e) = std::fs::write(fg_path, folded) {
            eprintln!(cli_message!(flamegraph_write), fg_path, e);
            return 4;
        }
    }
    if json_mode {
        emit_vm_profile_json(&out, wall_us, os_rss);
        return 0;
    }
    emit_profile_mem_warnings(&out, &cluster);
    println!(
        "  wall time: {}.{:03} ms, os rss peak: {os_rss} bytes",
        wall_us / 1000,
        wall_us % 1000
    );
    print_profile_report(&out, &cluster, has_cluster, &otel_mode, otel_out.as_deref());
    print_profile_extras(&out, by_package, show_slots);
    0
}

fn emit_vm_profile_json(out: &prpl_vm::VmOutcome, wall_us: u64, os_rss: u64) {
    let payload = serde_json::json!({
        "mode": "vm",
        "wall_us": wall_us,
        "os_rss_peak_bytes": os_rss,
        "vm_peak_bytes": out.peak_bytes.max(out.probe.bytes),
        "steps": out.probe.steps,
        "functions": out.fn_stats.iter().map(|(n, (c, b))| serde_json::json!({
            "name": n,
            "calls": c,
            "alloc_bytes": b,
            "inclusive_ns": out.fn_timings_ns.get(n).copied().unwrap_or(0),
        })).collect::<Vec<_>>(),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
    );
}

pub(crate) fn cmd_completions(args: &[String]) -> u8 {
    let Some(shell) = args.first().map(String::as_str) else {
        eprintln!(cli_message!(completions_usage));
        return 3;
    };
    let cmds = crate::cli_spec::completion_command_list();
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
            eprintln!(cli_message!(unsupported_shell), other);
            return 3;
        }
    }
    0
}
