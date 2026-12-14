//! Build, execution, and telemetry helpers for `prpl build` and `prpl run`.

use crate::commands_core::{
    checked_build_program, find_flag_value, find_positional, load_dir_cluster_and_compliance,
    print_diags, read_checked_entry, resolve_effective_level, run_all_static_checks,
};
use prpl_backend::BackendAdapter;
use prpl_backend_c11::{
    C11Backend, EmbeddedArch, build_rootless_container_bundle_with_caps, compile_c11_to_binary,
    compile_embedded_object, linux_sandbox_constructor_c,
};
use prpl_backend_llvm::{
    LlvmOptConfig, SimdIsa, WasiCapabilities, WasmTarget, compile_native_o3_simd,
    compile_wasm_via_llvm,
};
use prpl_check::{check_program, parse_budget_bytes};
use prpl_diag::{Diagnostic, Severity};
use prpl_pir::{PirModule, lower_program};
use prpl_pkg::load_manifest;
use prpl_vm::{VmConfig, run_program};
use std::path::{Path, PathBuf};
use std::process::Command;

fn resolve_mem_engine(work_dir: &Path, args: &[String]) -> String {
    if let Some(cli) = find_flag_value(args, "--mem-engine") {
        return cli.to_owned();
    }
    let mut dummy = Vec::new();
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut dummy);
    if !cluster.memory.backend.is_empty() && work_dir.join("cluster.toml").exists() {
        return cluster.memory.backend;
    }
    if let Ok(m) = load_manifest(work_dir)
        && let Some(pref) = m.memory.preferred
        && !pref.is_empty()
    {
        return pref;
    }
    "tree".to_owned()
}

fn apply_manifest_c11_hardening(
    mut c_src: String,
    work_dir: &Path,
    args: &[String],
    include_sandbox: bool,
) -> String {
    let engine_macro = match resolve_mem_engine(work_dir, args).as_str() {
        "slab" => "#define PRPL_MEM_ENGINE_SLAB 1\n",
        "heap" => "#define PRPL_MEM_ENGINE_HEAP 1\n",
        _ => "#define PRPL_MEM_ENGINE_TREE 1\n",
    };
    c_src = format!("{engine_macro}{c_src}");
    if let Ok(m) = load_manifest(work_dir) {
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

fn build_container_target(
    pir: &PirModule,
    path: &Path,
    work_dir: &Path,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let dir = out_path.unwrap_or_else(|| path.with_extension("oci"));
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
    let manifest_opt = load_manifest(work_dir).ok();
    let allow_net = args.iter().any(|a| a == "--allow-net")
        || manifest_opt
            .as_ref()
            .is_some_and(|m| m.capabilities.net || m.capabilities.stage);
    let allow_fs_write = args.iter().any(|a| a == "--allow-fs-write")
        || manifest_opt
            .as_ref()
            .is_some_and(|m| m.capabilities.fs == "write");
    match build_rootless_container_bundle_with_caps(pir, name, &dir, allow_net, allow_fs_write) {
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

fn verify_frozen_build_lock(args: &[String], work_dir: &Path) -> Result<(), u8> {
    let frozen = args.iter().any(|a| a == "--frozen");
    let offline = args.iter().any(|a| a == "--offline");
    if frozen && work_dir.join("pkg.toml").exists() {
        let mut lock_args = vec!["--frozen".to_owned(), work_dir.display().to_string()];
        if offline {
            lock_args.push("--offline".to_owned());
        }
        let code = crate::commands_pkg_ops::cmd_lock(&lock_args);
        if code != 0 {
            return Err(code);
        }
    }
    Ok(())
}

fn compiler_flag(args: &[String], name: &str) -> bool {
    args.iter()
        .take_while(|arg| arg.as_str() != "--")
        .any(|arg| arg == name)
}

fn prepare_program(program: prpl_syntax::Program, args: &[String]) -> prpl_syntax::Program {
    if compiler_flag(args, "--tree-shake") {
        prpl_expand::shake_program(&program, false).program
    } else {
        program
    }
}

fn lower_native(
    program: &prpl_syntax::Program,
    file: &str,
    optimize: bool,
) -> Result<PirModule, u8> {
    let checked = check_program(program, file);
    let module = lower_program(program, &checked);
    if !optimize {
        return Ok(module);
    }
    prpl_opt::optimize_pir(&module)
        .map(|(optimized, _)| optimized)
        .map_err(|error| {
            eprintln!("PIR optimization failed: {error}");
            3
        })
}

pub(crate) fn cmd_build(args: &[String]) -> u8 {
    let emit_c = args.iter().any(|a| a == "--emit-c");
    let container = args.iter().any(|a| a == "--container");
    let profile = find_flag_value(args, "--profile");
    let target = find_flag_value(args, "--target");
    let out_path = find_flag_value(args, "-o").map(PathBuf::from);
    let Some(file) = find_positional(args) else {
        eprintln!(
            "Usage: prpl build <file.prpl> [-o <out>] [--tree-shake] [--optimize] [--frozen|--offline|--emit-c|--backend c11|llvm|gpu [--simd avx512|avx2|neon|sve|auto|--gpu-format spirv|ptx|wgsl]|--target <triple>|--mcu <preset>|--profile embedded|--container [--allow-net]]"
        );
        return 3;
    };
    let path = Path::new(file);
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if let Err(code) = verify_frozen_build_lock(args, work_dir) {
        return code;
    }
    let level = resolve_effective_level(args, work_dir);
    let mut dummy = Vec::new();
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut dummy);
    let (otel_mode, otel_out) = resolve_otel_settings(args, &cluster, work_dir);
    let mut tracer = prpl_pir::PassTracer::default();
    let (prog, pir) = match tracer.trace("parse_check_lower", || {
        let (_, prog) = checked_build_program(path, level).map_err(|diags| {
            print_diags(&diags, false);
            3
        })?;
        let shaken;
        let input = if compiler_flag(args, "--tree-shake") {
            shaken = prpl_expand::shake_program(&prog, false).program;
            &shaken
        } else {
            &prog
        };
        let pir = lower_native(input, file, compiler_flag(args, "--optimize"))?;
        Ok((prog, pir))
    }) {
        Ok(pair) => pair,
        Err(code) => return code,
    };
    if let Some(triple) = target {
        if let Some(native_target) = prpl_backend_c11::CrossTarget::parse_native_target(triple) {
            return build_native_cross_target(&pir, path, work_dir, args, native_target, out_path);
        }
        if let Err(code) = check_wasm_cli_gate(&prog, path) {
            return code;
        }
        return build_wasm_target(&pir, path, triple, args, out_path);
    }
    if let Some(code) =
        dispatch_non_c11_backend(&prog, &pir, path, work_dir, args, out_path.clone())
    {
        return code;
    }
    if profile == Some("embedded") || find_flag_value(args, "--mcu").is_some() {
        if let Err(code) = check_embedded_cli_gate(&prog, path) {
            return code;
        }
        return build_embedded_profile(&pir, path, args, emit_c, out_path);
    }
    if container {
        return build_container_target(&pir, path, work_dir, args, out_path);
    }
    finish_c11_build(
        &pir,
        path,
        work_dir,
        args,
        emit_c,
        out_path,
        &mut tracer,
        &otel_mode,
        otel_out.as_deref(),
    )
}

fn dispatch_non_c11_backend(
    prog: &prpl_syntax::Program,
    pir: &prpl_pir::PirModule,
    path: &Path,
    work_dir: &Path,
    args: &[String],
    out_path: Option<PathBuf>,
) -> Option<u8> {
    let build_backend = prpl_pkg::load_manifest(work_dir)
        .ok()
        .and_then(|m| m.build.backend);
    let selection = prpl_backend::BackendSelection {
        cli_backend: find_flag_value(args, "--backend").map(str::to_owned),
        stage_backend: None,
        build_backend,
    };
    match selection.resolve() {
        "c11" => {
            if let Err(e) = prpl_backend::validate_adapter_capabilities(
                &C11Backend,
                prpl_backend::TargetCapabilities::default(),
            ) {
                eprintln!("Backend capability check failed: {e}");
                return Some(3);
            }
            None
        }
        "llvm" => Some(build_llvm_tier2(pir, path, work_dir, args, out_path)),
        "gpu" => Some(build_gpu_target(pir, path, args, out_path.as_deref())),
        "wasm-lite" => {
            if let Err(code) = check_wasm_cli_gate(prog, path) {
                return Some(code);
            }
            Some(build_wasm_target(
                pir,
                path,
                "wasm32-wasip1",
                args,
                out_path,
            ))
        }
        other => {
            eprintln!("Unsupported --backend `{other}`. Use c11, llvm, gpu, or wasm-lite.");
            Some(3)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_c11_build(
    pir: &prpl_pir::PirModule,
    path: &Path,
    work_dir: &Path,
    args: &[String],
    emit_c: bool,
    out_path: Option<PathBuf>,
    tracer: &mut prpl_pir::PassTracer,
    otel_mode: &str,
    otel_out: Option<&Path>,
) -> u8 {
    let c_src = match tracer.trace("emit_c11", || C11Backend.emit(pir)) {
        Ok(c) => apply_manifest_c11_hardening(c, work_dir, args, true),
        Err(e) => {
            eprintln!("Backend error: {e}");
            return 3;
        }
    };
    if emit_c {
        if let Some(out) = out_path {
            if let Err(e) = std::fs::write(&out, &c_src) {
                eprintln!("Cannot write {}: {e}", out.display());
                return 3;
            }
        } else {
            print!("{c_src}");
        }
        flush_build_otel_spans(tracer, otel_mode, otel_out);
        return 0;
    }
    let bin = out_path.unwrap_or_else(|| path.with_extension(""));
    if let Err(e) = tracer.trace("compile_native", || compile_c11_to_binary(&c_src, &bin)) {
        eprintln!("{e}");
        return 3;
    }
    flush_build_otel_spans(tracer, otel_mode, otel_out);
    0
}

fn build_native_cross_target(
    pir: &prpl_pir::PirModule,
    path: &Path,
    work_dir: &Path,
    args: &[String],
    target: prpl_backend_c11::CrossTarget,
    out_path: Option<PathBuf>,
) -> u8 {
    let c_src = match C11Backend.emit(pir) {
        Ok(c) => apply_manifest_c11_hardening(c, work_dir, args, true),
        Err(e) => {
            eprintln!("Backend error: {e}");
            return 3;
        }
    };
    let bin = out_path.unwrap_or_else(|| path.with_extension(target.zig_triple()));
    let opts = prpl_backend_c11::BuildOptions {
        target,
        ..prpl_backend_c11::BuildOptions::default()
    };
    if let Err(e) = prpl_backend_c11::compile_c11_with_options(&c_src, &bin, &opts) {
        eprintln!("{e}");
        return 3;
    }
    println!(
        "Built cross-OS native binary {} (target={})",
        bin.display(),
        target.zig_triple()
    );
    0
}

fn build_gpu_target(
    pir: &prpl_pir::PirModule,
    path: &Path,
    args: &[String],
    out_path: Option<&Path>,
) -> u8 {
    let fmt = find_flag_value(args, "--gpu-format").unwrap_or_else(|| {
        match out_path.and_then(Path::extension).and_then(|e| e.to_str()) {
            Some("ptx") => "ptx",
            Some("wgsl") => "wgsl",
            _ => "spirv",
        }
    });
    let kernels = match prpl_backend_gpu::extract_gpu_kernels(pir) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("GPU backend error: {e}");
            return 3;
        }
    };
    let multi = kernels.len() > 1;
    for kernel in &kernels {
        let code = emit_single_gpu_kernel(kernel, fmt, path, out_path, multi);
        if code != 0 {
            return code;
        }
    }
    0
}

fn gpu_kernel_out_path(
    path: &Path,
    out_path: Option<&Path>,
    kernel_name: &str,
    ext: &str,
    multi: bool,
) -> PathBuf {
    if !multi {
        return out_path.map_or_else(|| path.with_extension(ext), Path::to_path_buf);
    }
    let base = out_path.unwrap_or(path);
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("kernel");
    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{stem}_{kernel_name}.{ext}"))
}

fn emit_single_gpu_kernel(
    kernel: &prpl_backend_gpu::GpuKernelSpec,
    fmt: &str,
    path: &Path,
    out_path: Option<&Path>,
    multi: bool,
) -> u8 {
    match fmt {
        "spirv" => {
            let bytes = match prpl_backend_gpu::emit_spirv_bytes(kernel) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("GPU SPIR-V error: {e}");
                    return 3;
                }
            };
            let out = gpu_kernel_out_path(path, out_path, &kernel.name, "spv", multi);
            if let Err(e) = std::fs::write(&out, &bytes) {
                eprintln!("Cannot write {}: {e}", out.display());
                return 3;
            }
            println!(
                "Built GPU SPIR-V shader {} (entry={}, {} bytes, local_size_x={})",
                out.display(),
                kernel.name,
                bytes.len(),
                kernel.local_size_x
            );
            0
        }
        "ptx" => {
            let ptx = match prpl_backend_gpu::emit_ptx(kernel) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("GPU PTX error: {e}");
                    return 3;
                }
            };
            let out = gpu_kernel_out_path(path, out_path, &kernel.name, "ptx", multi);
            if let Err(e) = std::fs::write(&out, &ptx) {
                eprintln!("Cannot write {}: {e}", out.display());
                return 3;
            }
            println!(
                "Built GPU PTX 8.0 kernel {} (entry={}, {} bytes, reqntid={})",
                out.display(),
                kernel.name,
                ptx.len(),
                kernel.local_size_x
            );
            0
        }
        "wgsl" => {
            let wgsl = match prpl_backend_gpu::emit_wgsl(kernel) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("GPU WGSL error: {e}");
                    return 3;
                }
            };
            let out = gpu_kernel_out_path(path, out_path, &kernel.name, "wgsl", multi);
            if let Err(e) = std::fs::write(&out, &wgsl) {
                eprintln!("Cannot write {}: {e}", out.display());
                return 3;
            }
            println!(
                "Built GPU WGSL shader {} (entry={}, {} bytes, workgroup_size={})",
                out.display(),
                kernel.name,
                wgsl.len(),
                kernel.local_size_x
            );
            0
        }
        other => {
            eprintln!("Unsupported --gpu-format `{other}`. Use spirv, ptx, or wgsl.");
            3
        }
    }
}

fn build_llvm_tier2(
    pir: &prpl_pir::PirModule,
    path: &Path,
    work_dir: &Path,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let simd_isa = match find_flag_value(args, "--simd").unwrap_or("auto") {
        "auto" => SimdIsa::Auto,
        "avx2" => SimdIsa::Avx2,
        "avx512" => SimdIsa::Avx512,
        "neon" => SimdIsa::ArmNeon,
        "sve" => SimdIsa::ArmSve,
        other => {
            eprintln!("Unsupported --simd `{other}`. Use auto, avx2, avx512, neon, or sve.");
            return 3;
        }
    };
    let spill_forbid = load_manifest(work_dir).is_ok_and(|m| m.memory.spill_policy == "forbid");
    let opts = LlvmOptConfig {
        opt_level_3: true,
        lto: !args.iter().any(|a| a == "--no-lto"),
        pgo_generate: find_flag_value(args, "--pgo-generate").map(ToOwned::to_owned),
        pgo_profile: find_flag_value(args, "--pgo-use").map(ToOwned::to_owned),
        simd_vectorize: true,
        simd_isa,
        mem_engine: Some(resolve_mem_engine(work_dir, args)),
        spill_forbid,
    };
    let bin = out_path.unwrap_or_else(|| path.with_extension(""));
    match compile_native_o3_simd(pir, &bin, &opts) {
        Ok(rep) => {
            println!(
                "Built Tier-2 LLVM binary {} ({} bytes, sha256={}, flags={})",
                bin.display(),
                rep.binary_bytes,
                &rep.sha256[..12],
                rep.flags.join(" ")
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn check_embedded_cli_gate(prog: &prpl_syntax::ast::Program, path: &Path) -> Result<(), u8> {
    let file_str = path.display().to_string();
    let mut diags = Vec::new();
    for item in &prog.items {
        if let prpl_syntax::ast::Item::Use {
            path: mod_path,
            line,
        } = item
            && mod_path.starts_with("std/")
            && let Err(d) = prpl_stdlib::check_module_target_support(
                mod_path,
                prpl_stdlib::TargetProfile::Embedded,
                &file_str,
                *line,
            )
        {
            diags.push(*d);
        }
    }
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if dir.join("pkg.toml").is_file()
        && let Ok(manifest) = load_manifest(dir)
        && !manifest.memory.supported.is_empty()
        && !manifest.memory.supported.iter().any(|b| b == "fixed_slab")
    {
        let pkg_name = manifest
            .package
            .as_ref()
            .map_or("package", |p| p.name.as_str());
        diags.push(Diagnostic::error(
            "E049",
            &file_str,
            1,
            format!("package '{pkg_name}' does not support fixed_slab for --profile embedded"),
            "Embedded profile requires fixed_slab in [memory].supported.",
            "Add \"fixed_slab\" to memory.supported in pkg.toml.",
        ));
    }
    if !diags.is_empty() {
        print_diags(&diags, false);
        return Err(3);
    }
    Ok(())
}

fn build_embedded_profile(
    pir: &prpl_pir::PirModule,
    path: &Path,
    args: &[String],
    emit_c: bool,
    out_path: Option<PathBuf>,
) -> u8 {
    let mcu_sel = find_flag_value(args, "--mcu")
        .or_else(|| find_flag_value(args, "--arch"))
        .unwrap_or("cortex-m4");
    let Some(arch) = EmbeddedArch::from_mcu_name(mcu_sel) else {
        eprintln!(
            "Unsupported embedded --mcu/--arch `{mcu_sel}`. Use rp2040, stm32f4, stm32h7, esp32c3, esp32c6, ch32v003, ch32v307, cortex-m4, or riscv32."
        );
        return 3;
    };
    let slab_bytes = find_flag_value(args, "--slab-bytes")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or_else(|| arch.default_slab_bytes());
    if emit_c {
        return match prpl_backend_c11::emit_embedded_c11(pir, slab_bytes) {
            Ok(c) => {
                print!("{c}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                3
            }
        };
    }
    let obj = out_path.unwrap_or_else(|| path.with_extension("o"));
    match compile_embedded_object(pir, arch, slab_bytes, &obj) {
        Ok(rep) => {
            println!(
                "Built no_std embedded object {} ({} bytes, target={}, slab={}B, undef={})",
                obj.display(),
                rep.object_bytes,
                rep.target,
                rep.slab_bytes,
                rep.undefined_symbols.len()
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn check_wasm_cli_gate(prog: &prpl_syntax::ast::Program, path: &Path) -> Result<(), u8> {
    let file_str = path.display().to_string();
    let mut diags = Vec::new();
    for item in &prog.items {
        if let prpl_syntax::ast::Item::Use {
            path: mod_path,
            line,
        } = item
            && mod_path.starts_with("std/")
            && let Err(d) = prpl_stdlib::check_module_target_support(
                mod_path,
                prpl_stdlib::TargetProfile::Wasm,
                &file_str,
                *line,
            )
        {
            diags.push(*d);
        }
    }
    if !diags.is_empty() {
        print_diags(&diags, false);
        return Err(3);
    }
    Ok(())
}

fn build_wasm_target(
    pir: &prpl_pir::PirModule,
    path: &Path,
    triple: &str,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let wasm_target = match triple {
        "wasm32-wasip1" | "wasm32-wasi" => WasmTarget::WasiP1,
        "wasm32-wasip2" => WasmTarget::WasiP2,
        "wasm32-unknown-unknown" => WasmTarget::BrowserUnknown,
        other => {
            eprintln!(
                "Unsupported --target `{other}`. Use wasm32-wasip1, wasm32-wasip2, or wasm32-unknown-unknown."
            );
            return 3;
        }
    };
    let mut caps = WasiCapabilities::default();
    if args.iter().any(|a| a == "--allow-fs") {
        caps = caps.allow_fs();
    }
    if args.iter().any(|a| a == "--allow-net") {
        caps = caps.allow_net();
    }
    let out_wasm = out_path.unwrap_or_else(|| path.with_extension("wasm"));
    match compile_wasm_via_llvm(pir, wasm_target, caps, &out_wasm) {
        Ok(rep) => {
            println!(
                "Built {} ({} bytes, memory={}, imports={}, sha256={})",
                out_wasm.display(),
                rep.wasm_bytes,
                rep.memory_backend,
                rep.imports.len(),
                &rep.sha256[..12]
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

/// Scalar-only programs normally omit the value runtime and its telemetry.
fn emit_run_module(mut pir: PirModule, trace: bool) -> Result<String, String> {
    use prpl_backend_c11::emit_val::{emit_sync_val_module, needs_value_emitter};
    if trace && !needs_value_emitter(&pir, None) {
        for function in &mut pir.functions {
            function
                .span_name
                .get_or_insert_with(|| function.name.clone());
        }
        prpl_pir::pir_verify(&pir)?;
        return emit_sync_val_module(&pir, None);
    }
    C11Backend.emit(&pir)
}

pub(crate) fn cmd_run(raw_args: &[String]) -> u8 {
    let mut sections = raw_args.splitn(2, |arg| arg == "--");
    let args = sections.next().unwrap_or_default();
    let trailing = sections.next().unwrap_or_default();
    let (file, program_args) = if let Some(file) = find_positional(args) {
        (file, collect_trailing_run_args(args, file, trailing))
    } else if let Some((file, values)) = trailing.split_first() {
        (file.as_str(), values.to_vec())
    } else {
        eprintln!("Usage: prpl run [--vm] [--tree-shake] [--optimize] [--level 1|2|3] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let level = resolve_effective_level(args, work_dir);
    if compiler_flag(args, "--vm") {
        if compiler_flag(args, "--optimize") {
            eprintln!("--optimize requires a compiled backend. Omit --vm to run native code.");
            return 3;
        }
        return run_on_vm(path, work_dir, level, args, program_args);
    }
    let (_, prog) = match read_checked_entry(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let bundled = prpl_pkg::bundle_package_program(&prog, work_dir, Some(path));
    let diags = run_all_static_checks(path, &bundled, level);
    let errors: Vec<Diagnostic> = diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        print_diags(&errors, false);
        return 3;
    }
    let bundled = prepare_program(bundled, args);
    let pir = match lower_native(&bundled, file, compiler_flag(args, "--optimize")) {
        Ok(pir) => pir,
        Err(code) => return code,
    };
    let mut dummy = Vec::new();
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut dummy);
    let (mode, _) = resolve_otel_settings(args, &cluster, work_dir);
    let debug = args.iter().any(|a| a == "--trace" || a == "--debug");
    let emitted = emit_run_module(pir, debug || mode != "off");
    let c_src = match emitted {
        Ok(c) => apply_manifest_c11_hardening(c, work_dir, args, false),
        Err(e) => {
            eprintln!("Backend error: {e}");
            return 3;
        }
    };
    let (bin_path, _tmp_guard) = match compile_or_reuse_run_cas(&c_src) {
        Ok(ok) => ok,
        Err(e) => {
            eprintln!("{e}");
            return 3;
        }
    };
    let mut cmd = Command::new(&bin_path);
    cmd.current_dir(work_dir);
    cmd.args(program_args);
    configure_run_child_env(&mut cmd, args, &cluster, work_dir);
    if debug {
        cmd.env("PRPL_OTEL_MODE", "stream");
        cmd.env("PRPL_LOG_LEVEL", "debug");
    }
    match cmd.status() {
        Ok(s) => u8::try_from(s.code().unwrap_or(1)).unwrap_or(1),
        Err(e) => {
            eprintln!("Run failed: {e}");
            2
        }
    }
}

fn compile_or_reuse_run_cas(
    c_src: &str,
) -> Result<(std::path::PathBuf, Option<tempfile::TempDir>), String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
    hasher.update(b"\0");
    hasher.update(c_src.as_bytes());
    let key = format!("{:x}", hasher.finalize());

    let cache_base = std::env::var_os("PRPL_CACHE_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("XDG_CACHE_HOME").map(|p| std::path::PathBuf::from(p).join("prpl"))
        })
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache/prpl"))
        });

    if let Some(base) = cache_base {
        let run_dir = base.join("run-cas");
        if std::fs::create_dir_all(&run_dir).is_ok() {
            let cached_bin = run_dir.join(format!("run_{}", &key[..24]));
            if cached_bin.is_file() {
                return Ok((cached_bin, None));
            }
            let tmp_bin = run_dir.join(format!("tmp_{}_{}", std::process::id(), &key[..16]));
            compile_c11_to_binary(c_src, &tmp_bin)?;
            let _ = std::fs::rename(&tmp_bin, &cached_bin);
            if cached_bin.is_file() {
                return Ok((cached_bin, None));
            }
            return Ok((tmp_bin, None));
        }
    }

    let tmp_dir = tempfile::Builder::new()
        .prefix("prpl_run_")
        .tempdir()
        .map_err(|e| format!("Cannot create temp run dir: {e}"))?;
    let tmp_bin = tmp_dir.path().join("prog");
    compile_c11_to_binary(c_src, &tmp_bin)?;
    Ok((tmp_bin, Some(tmp_dir)))
}

fn configure_run_child_env(
    cmd: &mut Command,
    args: &[String],
    cluster: &prpl_check::ClusterConfig,
    work_dir: &Path,
) {
    if let Some(st) = find_flag_value(args, "--fail-stage") {
        cmd.env("PRPL_FAIL_STAGE", st);
    }
    let (otel_mode, otel_out) = resolve_otel_settings(args, cluster, work_dir);
    if otel_mode != "off" {
        cmd.env("PRPL_OTEL_MODE", &otel_mode);
        if let Some(outp) = &otel_out {
            cmd.env("PRPL_OTEL_OUT", outp);
        }
    }
    if let Some(budget) = cluster
        .memory
        .budget
        .as_deref()
        .and_then(parse_budget_bytes)
    {
        cmd.env("PRPL_MEM_BUDGET", budget.to_string());
    }
}

fn collect_trailing_run_args(args: &[String], file: &str, trailing: &[String]) -> Vec<String> {
    let mut program_args = Vec::new();
    let mut after_file = args.iter().skip_while(|arg| arg.as_str() != file).skip(1);
    while let Some(arg) = after_file.next() {
        match arg.as_str() {
            "--level" | "--fail-stage" | "--otel" | "--otel-out" => {
                after_file.next();
            }
            "--vm" | "--trace" | "--debug" | "--sandbox" | "--tree-shake" | "--optimize" => {}
            _ => program_args.push(arg.clone()),
        }
    }
    program_args.extend_from_slice(trailing);
    program_args
}

fn run_on_vm(
    path: &Path,
    work_dir: &Path,
    level: u8,
    args: &[String],
    cli_args: Vec<String>,
) -> u8 {
    let (_, prog) = match read_checked_entry(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let bundled = prpl_pkg::bundle_package_program(&prog, work_dir, Some(path));
    let diags = run_all_static_checks(path, &bundled, level);
    let errors: Vec<Diagnostic> = diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        print_diags(&errors, false);
        return 3;
    }
    let mut failed_stages = std::collections::BTreeSet::new();
    if let Some(st) = find_flag_value(args, "--fail-stage") {
        failed_stages.insert(st.to_owned());
    }
    let mut dummy = Vec::new();
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut dummy);
    let global_mem_budget = cluster
        .memory
        .budget
        .as_deref()
        .and_then(parse_budget_bytes);
    let trace_sched = args.iter().any(|a| a == "--trace");
    let sched_mode = cluster.scheduler.mode.clone();
    let sched_cores = cluster.scheduler.cores.unwrap_or(2);
    let (otel_mode, otel_out) = resolve_otel_settings(args, &cluster, work_dir);
    let telemetry_stream = otel_mode == "stream";
    let sandbox_fs = args.iter().any(|a| a == "--sandbox")
        || std::env::var("PRPL_VM_SANDBOX").as_deref() == Ok("1");
    let bundled = prepare_program(bundled, args);
    let out = run_program(
        &bundled,
        &VmConfig {
            base_dir: work_dir.to_path_buf(),
            cli_args,
            global_mem_budget,
            failed_stages,
            trace_sched,
            sched_mode,
            sched_cores,
            telemetry_stream,
            otel_mode,
            otel_out,
            sandbox_fs,
            ..VmConfig::default()
        },
    );
    print!("{}", out.stdout);
    if !out.stderr.is_empty() {
        eprint!("{}", out.stderr);
    }
    if let Some(f) = &out.fault {
        eprintln!("{}: {} (line {})", f.code, f.message, f.line);
    } else if let Some(msg) = &out.exit_message {
        eprintln!("{msg}");
    }
    u8::try_from(out.exit_code).unwrap_or(1)
}

pub(crate) fn resolve_otel_settings(
    args: &[String],
    cluster: &prpl_check::ClusterConfig,
    work_dir: &Path,
) -> (String, Option<PathBuf>) {
    let mode = find_flag_value(args, "--otel")
        .map(ToOwned::to_owned)
        .or_else(|| {
            std::env::var("PRPL_OTEL_MODE")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| cluster.otel.mode.clone());
    let out_raw = find_flag_value(args, "--otel-out")
        .map(ToOwned::to_owned)
        .or_else(|| {
            std::env::var("PRPL_OTEL_OUT")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .or_else(|| cluster.otel.file.clone())
        .or_else(|| cluster.otel.endpoint.clone());
    let out_path = out_raw.map(|p| {
        let pb = PathBuf::from(&p);
        if pb.is_absolute() {
            pb
        } else {
            work_dir.join(pb)
        }
    });
    (mode, out_path)
}

fn flush_build_otel_spans(tracer: &prpl_pir::PassTracer, mode: &str, out_path: Option<&Path>) {
    if mode == "off" || tracer.spans().is_empty() {
        return;
    }
    let mut buf = String::new();
    for (idx, sp) in tracer.spans().iter().enumerate() {
        let dur_ns = sp.duration_us.saturating_mul(1000);
        let line = format!(
            "{{\"trace_id\":\"00000000000000000000000000000001\",\"span_id\":\"{:016x}\",\"parent_span_id\":\"0000000000000000\",\"name\":\"build.{}\",\"node_id\":\"compiler\",\"transport\":\"local\",\"duration_ns\":{dur_ns}}}\n",
            idx + 1,
            sp.name.replace('"', "\\\"")
        );
        buf.push_str(&line);
    }
    if mode == "stream" {
        eprint!("{buf}");
    } else if mode == "file" {
        let dest = out_path.unwrap_or_else(|| Path::new("spans.jsonl"));
        let _ = std::fs::write(dest, buf);
    }
}

pub(crate) fn temp_bin_path(tag: &str) -> PathBuf {
    let pid = std::process::id();
    std::env::temp_dir().join(format!("prpl_{tag}_{pid}"))
}

#[cfg(test)]
mod mem_engine_and_llvm_tests {
    use super::*;

    #[test]
    fn scalar_instrumentation_is_opt_in() {
        let src = "fn twice(n: int): int { return n * 2 }\nprint(twice(21))";
        let parsed = prpl_syntax::parse(src, "trace.prpl");
        assert!(parsed.diags.is_empty());
        let checked = check_program(&parsed.program, "trace.prpl");
        assert!(checked.diags.is_empty());
        let pir = lower_program(&parsed.program, &checked);
        let plain = emit_run_module(pir.clone(), false).unwrap();
        let traced = emit_run_module(pir, true).unwrap();
        let span = r#"prpl_otel_span_enter("twice")"#;
        assert!(!plain.contains(span));
        assert!(traced.contains(span));
    }

    #[test]
    fn test_resolve_mem_engine_and_hardening_matrix() {
        let td = tempfile::tempdir().expect("tempdir");
        assert_eq!(resolve_mem_engine(td.path(), &[]), "tree");

        let cli_args = vec!["--mem-engine".to_owned(), "slab".to_owned()];
        assert_eq!(resolve_mem_engine(td.path(), &cli_args), "slab");

        let h_slab =
            apply_manifest_c11_hardening("int main(){}".into(), td.path(), &cli_args, false);
        assert!(h_slab.starts_with("#define PRPL_MEM_ENGINE_SLAB 1\n"));

        let cli_heap = vec!["--mem-engine".to_owned(), "heap".to_owned()];
        let h_heap =
            apply_manifest_c11_hardening("int main(){}".into(), td.path(), &cli_heap, false);
        assert!(h_heap.starts_with("#define PRPL_MEM_ENGINE_HEAP 1\n"));

        std::fs::write(
            td.path().join("pkg.toml"),
            "[package]\nname = \"t\"\nversion = \"0.1.0\"\n[memory]\npreferred = \"heap\"\n",
        )
        .expect("write pkg.toml");
        assert_eq!(resolve_mem_engine(td.path(), &[]), "heap");

        std::fs::write(
            td.path().join("cluster.toml"),
            "[memory]\nbackend = \"slab\"\n",
        )
        .expect("write cluster.toml");
        assert_eq!(resolve_mem_engine(td.path(), &[]), "slab");

        std::fs::write(td.path().join("cluster.toml"), "[memory]\nbackend = \"\"\n")
            .expect("empty backend");
        assert_eq!(resolve_mem_engine(td.path(), &[]), "heap");
    }

    #[test]
    fn test_build_llvm_tier2_invalid_simd_and_spill_forbid() {
        let td = tempfile::tempdir().expect("tempdir");
        let src_path = td.path().join("hello.prpl");
        std::fs::write(&src_path, "print(1)\n").expect("write");
        let parsed = prpl_syntax::parse("print(1)\n", "hello.prpl");
        let checked = check_program(&parsed.program, "hello.prpl");
        let pir = lower_program(&parsed.program, &checked);

        let bad_args = vec!["--simd".to_owned(), "bogus_isa".to_owned()];
        assert_eq!(
            build_llvm_tier2(&pir, &src_path, td.path(), &bad_args, None),
            3
        );

        std::fs::write(
            td.path().join("pkg.toml"),
            "[package]\nname = \"t\"\nversion = \"0.1.0\"\n[memory]\nspill_policy = \"forbid\"\n",
        )
        .expect("write pkg.toml");
        let out_bin = td.path().join("out_tier2");
        let ok_args = vec!["--no-lto".to_owned()];
        assert_eq!(
            build_llvm_tier2(&pir, &src_path, td.path(), &ok_args, Some(out_bin.clone())),
            0
        );
        assert!(out_bin.exists());
    }
}
