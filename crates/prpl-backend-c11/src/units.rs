//! Compile separate translation units and link their checked object files in a stable order.

use crate::cas_cache;
use crate::cross::{BuildOptions, driver_flags, safe_compiler_path};
use prpl_backend::toolchain;
use prpl_pir::{PassTracer, PirModule, pir_verify};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

/// The entry unit owns runtime state, user functions and static runtime tables can have cached objects.
pub struct NativeUnits {
    /// Runtime, entry point, and functions requiring local state.
    pub entry: String,
    /// Self-contained C11 runtime and codec translation units compiled once and cached.
    pub runtime: Vec<(String, String)>,
    /// Stable PRPL function names and their native definitions.
    pub functions: Vec<(String, String)>,
}

/// Emit standalone files for a hosted program.
pub fn emit_native_units(module: &PirModule) -> Result<NativeUnits, String> {
    if crate::emit_val::needs_value_emitter(module, None) {
        pir_verify(module)?;
        crate::emit_val::emit_units(module)
    } else {
        Ok(NativeUnits {
            entry: crate::emit_c11(module, None)?,
            runtime: Vec::new(),
            functions: Vec::new(),
        })
    }
}

struct Driver {
    command: Command,
    flags: Vec<String>,
    program: &'static str,
    is_linux_musl: bool,
}

impl Driver {
    fn new(source: &Path, opts: &BuildOptions) -> Result<Self, String> {
        let (program, flags) = driver_flags(source, opts)?;
        let mut command = toolchain::command(program)
            .map_err(|e| format!(prpl_diag::error_text!(spawn_program), program, e))?;
        if opts.deterministic {
            command.env(prpl_constants::env::SOURCE_DATE_EPOCH, "0");
        }
        Ok(Self {
            command,
            flags,
            program,
            is_linux_musl: opts.target.is_linux_musl(),
        })
    }

    fn compile_flags(&self) -> Vec<String> {
        self.flags
            .iter()
            .filter(|arg| !link_only(arg))
            .cloned()
            .collect()
    }

    fn entry_compile_flags(&self, opts: &BuildOptions, has_shards: bool) -> Vec<String> {
        let base = self.compile_flags();
        if !has_shards || opts.opt_level < 3 || opts.small || opts.sanitize || opts.tsan {
            return base;
        }
        let mut out = Vec::with_capacity(base.len());
        let mut skip_next = false;
        for flag in base {
            if skip_next {
                skip_next = false;
                continue;
            }
            if flag == "-mllvm" {
                skip_next = true;
                continue;
            }
            if flag == "-O3" {
                out.push("-Os".into());
            } else {
                out.push(flag);
            }
        }
        out
    }

    fn run_compile(&self, cflags: &[String], input: &str, output: &Path) -> Result<(), String> {
        let mut command = Command::new(self.command.get_program());
        command.envs(
            self.command
                .get_envs()
                .filter_map(|(k, v)| v.map(|v| (k, v))),
        );
        command
            .args(cflags)
            .args(["-c", input, "-o", &safe_compiler_path(output)]);
        let result = command
            .output()
            .map_err(|e| format!(prpl_diag::error_text!(spawn_program), self.program, e))?;
        if !result.status.success() {
            return Err(format!(
                prpl_diag::error_text!(c11_compile),
                String::from_utf8_lossy(&result.stderr)
            ));
        }
        Ok(())
    }

    fn run(&self, inputs: &[String], output: &Path, linking: bool) -> Result<(), String> {
        let mut command = Command::new(self.command.get_program());
        command.envs(
            self.command
                .get_envs()
                .filter_map(|(k, v)| v.map(|v| (k, v))),
        );
        command.args(self.flags.iter().filter(|arg| linking || !link_only(arg)));
        if !linking {
            command.arg("-c");
        }
        command
            .args(inputs)
            .args(["-o", &safe_compiler_path(output)]);
        if linking {
            command.arg("-lm");
            if self.is_linux_musl {
                command.arg("-ldl");
            }
        }
        let result = command
            .output()
            .map_err(|e| format!(prpl_diag::error_text!(spawn_program), self.program, e))?;
        if !result.status.success() {
            return Err(format!(
                prpl_diag::error_text!(c11_compile),
                String::from_utf8_lossy(&result.stderr)
            ));
        }
        Ok(())
    }
}

fn link_only(flag: &str) -> bool {
    flag.starts_with("-Wl,") || matches!(flag, "-static" | "-no-pie")
}

fn file_error(error: &io::Error) -> String {
    format!(prpl_diag::error_text!(write_c11_source), error)
}

struct Object {
    key: String,
    path: String,
    event: String,
    elapsed: u64,
}

impl Driver {
    fn object(
        &self,
        dir: &Path,
        opts: &BuildOptions,
        cflags: &[String],
        index: usize,
        name: &str,
        body: &str,
    ) -> Result<Object, String> {
        let start = Instant::now();
        let key = cas_cache::object::object_key(
            body,
            "",
            cflags,
            opts.target.zig_triple(),
            Path::new(self.command.get_program()),
        )
        .map_err(|e| file_error(&e))?;
        let object = dir.join(format!("{index}.o"));
        let hit = cas_cache::object::restore_object(&key, &object);
        if !hit {
            let source = dir.join(format!("{index}.c"));
            std::fs::write(&source, body).map_err(|e| file_error(&e))?;
            self.run_compile(cflags, &safe_compiler_path(&source), &object)?;
            let _ = cas_cache::object::store_object(&key, &object);
        }
        let event = if hit { "hit" } else { "compile" };
        Ok(Object {
            event: format!("c11.object.{event}.{name}.{key}"),
            elapsed: u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
            path: safe_compiler_path(&object),
            key,
        })
    }

    // Compile the entry, cached runtime units, and independent function units concurrently.
    // Always join every worker before reading outputs, including on compiler errors.
    fn objects(
        &self,
        dir: &Path,
        opts: &BuildOptions,
        units: &NativeUnits,
    ) -> Result<Vec<Object>, String> {
        let cflags = self.compile_flags();
        let has_shards = units
            .functions
            .iter()
            .any(|(name, _)| name.starts_with("shard_"))
            && !units.entry.contains("prpl_ufn_");
        let entry_cflags = self.entry_compile_flags(opts, has_shards);
        let cflags_ref = cflags.as_slice();
        let entry_cflags_ref = entry_cflags.as_slice();
        let extras: Vec<(&str, &str)> = units
            .runtime
            .iter()
            .chain(units.functions.iter())
            .map(|(name, body)| (name.as_str(), body.as_str()))
            .collect();
        let entry = || self.object(dir, opts, entry_cflags_ref, 0, "entry", &units.entry);
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new().spawn_scoped(scope, entry);
            let handles: Vec<_> = extras
                .iter()
                .enumerate()
                .map(|(i, &(name, body))| {
                    std::thread::Builder::new().spawn_scoped(scope, move || {
                        self.object(dir, opts, cflags_ref, i + 1, name, body)
                    })
                })
                .collect();
            let first = match worker {
                Ok(thread) => thread
                    .join()
                    .unwrap_or_else(|error| std::panic::resume_unwind(error)),
                Err(_) => entry(),
            };
            let mut results = Vec::with_capacity(1 + handles.len());
            results.push(first?);
            for (i, handle) in handles.into_iter().enumerate() {
                let (name, body) = extras[i];
                let obj = match handle {
                    Ok(thread) => thread
                        .join()
                        .unwrap_or_else(|error| std::panic::resume_unwind(error)),
                    Err(_) => self.object(dir, opts, cflags_ref, i + 1, name, body),
                };
                results.push(obj?);
            }
            Ok(results)
        })
    }
}

/// Restore or compile every eligible object before linking the executable.
pub fn compile_units(
    units: &NativeUnits,
    out: &Path,
    opts: &BuildOptions,
    tracer: &mut PassTracer,
) -> Result<(), String> {
    if units.functions.is_empty() && units.runtime.is_empty() {
        return crate::compile_c11_with_options(&units.entry, out, opts);
    }
    let dir = tempfile::tempdir().map_err(|e| file_error(&e))?;
    let c = dir.path().join("unit.c");
    let driver = Driver::new(&c, opts)?;
    let mut objects = Vec::new();
    let mut link_key = Sha256::new();
    link_key.update(b"prpl-native-link-v1");
    for object in driver.objects(dir.path(), opts, units)? {
        link_key.update(object.key.as_bytes());
        tracer.record(&object.event, object.elapsed, true);
        objects.push(object.path);
    }
    let key = format!("{:x}", link_key.finalize());
    let parent = cas_cache::output_directory(out);
    std::fs::create_dir_all(parent).map_err(|e| file_error(&e))?;
    if !cas_cache::try_restore_cached_binary(&key, out) {
        let staged = tempfile::tempdir_in(parent).map_err(|e| file_error(&e))?;
        let binary = staged.path().join("program");
        driver.run(&objects, &binary, true)?;
        crate::cross::publish_binary(&binary, out, Some(&key))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
