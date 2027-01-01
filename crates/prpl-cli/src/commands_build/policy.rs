//! Resolve package-owned settings before native code generation and caching.
use crate::commands_core::{find_flag_value, load_dir_cluster_and_compliance};
use prpl_backend_c11::linux_sandbox_constructor_c;
use prpl_backend_c11::rt_precompile::{RtEngine, host_triple, precompile_rt_sysroot};
use prpl_pkg::manifest::load_runtime_settings;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub(super) fn resolve_mem_engine(work_dir: &Path, args: &[String]) -> String {
    if let Some(cli) = find_flag_value(args, "--mem-engine") {
        return cli.to_owned();
    }
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut Vec::new());
    let settings = load_runtime_settings(work_dir).unwrap_or_default();
    let assigned = settings.assigned(&cluster);
    if assigned.is_empty() {
        return settings
            .memory
            .preferred
            .unwrap_or_else(|| prpl_constants::memory::TREE.to_owned());
    }
    assigned.to_owned()
}

/// Map the resolved memory engine name to a precompiled `libprpl_rt_<engine>.a` variant.
pub(super) fn resolve_rt_engine(work_dir: &Path, args: &[String]) -> Option<RtEngine> {
    match resolve_mem_engine(work_dir, args).as_str() {
        prpl_constants::memory::TREE => Some(RtEngine::Tree),
        prpl_constants::memory::SLAB => Some(RtEngine::Slab),
        "heap" => Some(RtEngine::Heap),
        _ => None,
    }
}

/// Return `true` when CLI flags, `pkg.toml`, or cluster policy require C11-only hardening.
pub(super) fn has_c11_only_hardening(work_dir: &Path, args: &[String]) -> bool {
    if args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--sandbox"
                | "--allow-net"
                | "--allow-fs-write"
                | "--fips"
                | "--slots"
                | "--sanitize"
                | "--shared"
                | "--emit-c"
                | "--container"
                | "--tls"
                | "--mcu"
                | "--profile"
        )
    }) {
        return true;
    }
    if work_dir.join("pkg.toml").is_file() {
        return true;
    }
    if let Ok(m) = load_runtime_settings(work_dir)
        && (m.ntp.is_some() || m.memory.spill_policy == "forbid")
    {
        return true;
    }
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut Vec::new());
    cluster.memory.budget.is_some() || cluster.otel.mode != "off" || cluster.otel.file.is_some()
}

/// Resolve or build the cached precompiled `libprpl_rt_<engine>.a` archive for the host.
pub(super) fn resolve_precompiled_rt_archive(
    work_dir: &Path,
    args: &[String],
) -> Result<PathBuf, String> {
    if let Some(engine) = resolve_rt_engine(work_dir, args)
        && let Ok(sysroot) = precompile_rt_sysroot(None, &host_triple(), engine)
    {
        return Ok(sysroot.archive_path);
    }
    prpl_backend_c11::rt_archive::ensure_rt_archive()
}

pub(crate) fn check_engine_flag(args: &[String], dir: &Path, vm: bool) -> Result<(), u8> {
    let Some(index) = args.iter().position(|a| a == "--mem-engine") else {
        return Ok(());
    };
    let name = args.get(index + 1).map_or("", String::as_str);
    if !vm && name == "heap" {
        return Ok(());
    }
    if !prpl_constants::VALID_BACKENDS.contains(&name) {
        eprintln!(prpl_diag::cli_message!(unsupported_engine), name);
        return Err(3);
    }
    if let Ok(settings) = load_runtime_settings(dir)
        && let Some(owner) = settings.package.and_then(|m| m.name)
        && !settings.memory.supported.iter().any(|b| b == name)
    {
        let error = prpl_diag::contracts::unavailable_backend(
            prpl_constants::MANIFEST_FILE,
            name,
            &owner,
            &settings.memory.supported.join(", "),
        );
        crate::commands_core::print_diags(&[error], args.iter().any(|a| a == "--json"));
        return Err(3);
    }
    Ok(())
}

pub(crate) fn apply_vm_engine(memory: &mut prpl_vm::eval::MemoryPlan, args: &[String]) {
    if let Some(engine) = find_flag_value(args, "--mem-engine") {
        memory
            .overrides
            .insert(memory.root.clone(), engine.to_owned());
    }
}

pub(super) fn bind_memory(
    pir: &mut prpl_pir::PirModule,
    mut plan: prpl_vm::eval::MemoryPlan,
    path: &Path,
    args: &[String],
) {
    if plan.owners.is_empty()
        || find_flag_value(args, "--target").is_some_and(|target| target.starts_with("wasm"))
        || find_flag_value(args, "--backend") == Some("wasm-lite")
        || find_flag_value(args, "--profile") == Some("embedded")
        || find_flag_value(args, "--mcu").is_some()
    {
        return;
    }
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    plan.overrides
        .insert(plan.root.clone(), resolve_mem_engine(dir, args));
    let engine = |name: &String| match plan.overrides.get(name).unwrap_or(&plan.backend).as_str() {
        prpl_constants::memory::SLAB => prpl_constants::memory::SLAB,
        "fixed_slab" => "fixed_slab",
        "heap" => "heap",
        _ => prpl_constants::memory::TREE,
    };
    let root = engine(&plan.root);
    if plan.owners.values().all(|owner| engine(owner) == root) {
        return;
    }
    let mut packages = vec![(plan.root.clone(), root.to_owned())];
    let mut indices = std::collections::BTreeMap::from([(plan.root.clone(), 0)]);
    let mut functions = std::collections::BTreeMap::new();
    for (linked, name) in &plan.owners {
        let index = indices.entry(name.clone()).or_insert_with(|| {
            packages.push((name.clone(), engine(name).to_owned()));
            packages.len() - 1
        });
        functions.insert(linked.clone(), *index);
    }
    let (cluster, _) = load_dir_cluster_and_compliance(dir, &mut Vec::new());
    let budget = cluster
        .memory
        .budget
        .as_deref()
        .and_then(prpl_check::parse_budget_bytes)
        .map(|value| value.min(i64::MAX.unsigned_abs()));
    pir.build_meta.memory = Some(prpl_pir::PirMemory {
        packages,
        functions,
        budget,
    });
}

fn memory_header(work_dir: &Path, args: &[String]) -> String {
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut Vec::new());
    let budget = cluster
        .memory
        .budget
        .as_deref()
        .and_then(prpl_check::parse_budget_bytes)
        .map(|n| n.min(i64::MAX.unsigned_abs()));
    let engine = resolve_mem_engine(work_dir, args);
    let mut source = match engine.as_str() {
        "slab" | "fixed_slab" => "#define PRPL_MEM_ENGINE_SLAB 1\n",
        "heap" => "#define PRPL_MEM_ENGINE_HEAP 1\n",
        _ => "#define PRPL_MEM_ENGINE_TREE 1\n",
    }
    .to_owned();
    if find_flag_value(args, "--profile") == Some("native") {
        source.push_str("#define PRPL_PROFILE_STREAM 1\n");
    }
    if super::compiler_flag(args, "--slots") {
        source.push_str("#define PRPL_PROFILE_SLOTS 1\n");
    }
    if let Some(bytes) = budget {
        let _ = writeln!(source, "#define PRPL_PACKAGE_BUDGET {bytes}LL");
    }
    if cluster.otel.mode != "off" {
        let _ = writeln!(
            source,
            "#define PRPL_DEFAULT_OTEL_MODE \"{}\"",
            cluster.otel.mode
        );
    }
    if let Some(file) = cluster.otel.file.as_deref() {
        let escaped = file.replace('\\', "\\\\").replace('"', "\\\"");
        let _ = writeln!(source, "#define PRPL_DEFAULT_OTEL_OUT \"{escaped}\"");
    }
    if engine == "fixed_slab" {
        let cap = budget.unwrap_or(prpl_constants::memory::DEFAULT_BUDGET);
        let _ = writeln!(
            source,
            "#define PRPL_FIXED_SLAB 1\n#define PRPL_SLAB_BYTES {cap}ULL"
        );
    }
    source
}

pub(crate) fn apply_manifest_c11_hardening(
    mut c_src: String,
    work_dir: &Path,
    args: &[String],
    include_sandbox: bool,
) -> String {
    c_src.insert_str(0, &memory_header(work_dir, args));
    if super::tls::fips_mode_enabled(args) {
        c_src.insert_str(0, "#define PRPL_FIPS 1\n");
    }
    if find_flag_value(args, "--profile") == Some("safety-c11") {
        c_src.insert_str(0, "#define PRPL_SAFETY_C11 1\n");
    }
    if let Ok(m) = load_runtime_settings(work_dir) {
        if let Some(server) = &m.ntp {
            let permit = u8::from(m.capabilities.net);
            c_src.insert_str(0,&format!(
                "#define PRPL_NTP_HOST \"{}\"\n#define PRPL_NTP_PORT {}\n#define PRPL_NTP_DEADLINE_MS {}\n#define PRPL_NTP_RETRIES {}\n#define PRPL_NTP_NET {permit}\n",
                server.host(),server.port(),server.deadline_ms(),server.retries()
            ));
        }
        if m.memory.spill_policy == "forbid" {
            c_src = format!("#define PRPL_SPILL_FORBID 1\n{c_src}");
        }
        if include_sandbox
            && (args.iter().any(|a| a == "--sandbox") || work_dir.join("pkg.toml").exists())
        {
            let allow_net = args.iter().any(|a| a == "--allow-net")
                || m.capabilities.net
                || m.capabilities.stage;
            let allow_fs_write =
                args.iter().any(|a| a == "--allow-fs-write") || m.capabilities.fs == "write";
            c_src.push_str(&linux_sandbox_constructor_c(
                allow_net,
                allow_fs_write,
                m.capabilities.exec,
            ));
        }
    }
    c_src
}
