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

/// The entry unit owns runtime state, user functions can have independent objects.
pub struct NativeUnits {
    /// Runtime, entry point, and functions requiring local state.
    pub entry: String,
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
            functions: Vec::new(),
        })
    }
}

struct Driver {
    command: Command,
    flags: Vec<String>,
    program: &'static str,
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
        })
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
        index: usize,
        name: &str,
        body: &str,
    ) -> Result<Object, String> {
        let start = Instant::now();
        let key = cas_cache::tool_key(
            &cas_cache::content_hash(body, opts),
            Path::new(self.command.get_program()),
        )
        .map_err(|e| file_error(&e))?;
        let object = dir.join(format!("{index}.o"));
        let hit = cas_cache::restore(&key, "o", &object, false);
        if !hit {
            let source = dir.join(format!("{index}.c"));
            std::fs::write(&source, body).map_err(|e| file_error(&e))?;
            self.run(&[safe_compiler_path(&source)], &object, false)?;
            let _ = cas_cache::store(&key, "o", &object);
        }
        let event = if hit { "hit" } else { "compile" };
        Ok(Object {
            event: format!("c11.object.{event}.{name}.{key}"),
            elapsed: u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
            path: safe_compiler_path(&object),
            key,
        })
    }

    // Compile the runtime and every independent function unit concurrently.
    // Always join every worker before reading outputs, including on compiler errors.
    fn objects(
        &self,
        dir: &Path,
        opts: &BuildOptions,
        units: &NativeUnits,
    ) -> Result<Vec<Object>, String> {
        let entry = || self.object(dir, opts, 0, "entry", &units.entry);
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new().spawn_scoped(scope, entry);
            let handles: Vec<_> = units
                .functions
                .iter()
                .enumerate()
                .map(|(i, (name, body))| {
                    std::thread::Builder::new()
                        .spawn_scoped(scope, move || self.object(dir, opts, i + 1, name, body))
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
                let (name, body) = &units.functions[i];
                let obj = match handle {
                    Ok(thread) => thread
                        .join()
                        .unwrap_or_else(|error| std::panic::resume_unwind(error)),
                    Err(_) => self.object(dir, opts, i + 1, name, body),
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
    if units.functions.is_empty() {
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
        cas_cache::store_cached_binary(&key, &binary);
        std::fs::rename(binary, out).map_err(|e| file_error(&e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
