//! Precompiled static runtime archives (`libprpl_rt_<engine>.a`) and thin C11
//! API header (`prpl_rt_api.h`) cached under `<root>/share/prpl/rt/<triple>/`.
//!
//! Eliminates repeated recompilation of the PRPL runtime on cold builds by
//! prebuilding per-engine static archives (`tree`, `slab`, `heap`) alongside
//! a compact (< 4 KiB) header for fast linking.

use crate::rt_archive::{PRPL_RT_C_SRC, link_cranelift_object, rt_cache_dir};
use prpl_backend::toolchain;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

const SYSROOT_ABI_VERSION: &str = "prpl-rt-sysroot-v1";

const RT_API_PROTOS: &[(&str, &str, &str)] = &[
    ("void", "prpl_rt_print_i64", "int64_t v"),
    ("void", "prpl_rt_print_f64", "double v"),
    ("void", "prpl_rt_print_bool", "int64_t v"),
    ("void", "prpl_rt_print_str", "const char *ptr, int64_t len"),
    ("void", "prpl_rt_print_text", "void *raw"),
    ("void", "prpl_rt_print_newline", "void"),
    ("void *", "prpl_rt_text_new", "const char *ptr, int64_t len"),
    ("void *", "prpl_rt_text_concat", "void *a_raw, void *b_raw"),
    ("void *", "prpl_rt_text_from_i64", "int64_t v"),
    ("void *", "prpl_rt_text_from_f64", "double v"),
    ("void *", "prpl_rt_text_from_bool", "int64_t v"),
    ("int64_t", "prpl_rt_text_byte_len", "void *raw"),
    ("int64_t", "prpl_rt_text_byte_at", "void *raw, int64_t idx"),
    (
        "void *",
        "prpl_rt_text_slice",
        "void *raw, int64_t start, int64_t end",
    ),
    ("int64_t", "prpl_rt_text_eq", "void *a_raw, void *b_raw"),
    ("int64_t", "prpl_rt_text_len", "void *raw"),
    ("void *", "prpl_rt_list_new", "int64_t cap"),
    ("void", "prpl_rt_list_push", "void *raw, int64_t elem"),
    ("int64_t", "prpl_rt_list_len", "void *raw"),
    ("int64_t", "prpl_rt_list_get", "void *raw, int64_t idx"),
    (
        "void",
        "prpl_rt_list_set",
        "void *raw, int64_t idx, int64_t val",
    ),
    ("void *", "prpl_rt_args_init", "int32_t argc, char **argv"),
    ("void *", "prpl_rt_rec_new", "int64_t field_count"),
    ("int64_t", "prpl_rt_rec_get", "void *raw, int64_t slot"),
    (
        "void",
        "prpl_rt_rec_set",
        "void *raw, int64_t slot, int64_t val",
    ),
    (
        "void",
        "prpl_rt_assert",
        "int64_t cond, const char *msg, int64_t len",
    ),
    ("void", "prpl_rt_exit", "int64_t code, void *msg_raw"),
    ("int64_t", "prpl_rt_pow_i64", "int64_t base, int64_t exp"),
    ("double", "prpl_rt_pow_f64", "double base, double exp"),
    ("double", "prpl_rt_math_sqrt", "double x"),
    ("double", "prpl_rt_math_abs_f64", "double x"),
    ("double", "prpl_rt_math_floor", "double x"),
    ("double", "prpl_rt_math_ceil", "double x"),
    ("double", "prpl_rt_math_sin", "double x"),
    ("double", "prpl_rt_math_cos", "double x"),
];

/// Memory engine variant for a precompiled static runtime archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RtEngine {
    /// Default scoped region tree allocator (`tree`).
    Tree,
    /// Fixed-capacity slab allocator (`slab`).
    Slab,
    /// General heap allocator (`heap`).
    Heap,
}

impl RtEngine {
    /// Canonical lowercase engine identifier used in `libprpl_rt_<engine>.a`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Slab => "slab",
            Self::Heap => "heap",
        }
    }

    /// Preprocessor macro selecting this memory engine during runtime compilation.
    #[must_use]
    pub const fn c_define(self) -> &'static str {
        match self {
            Self::Tree => "-DPRPL_MEM_ENGINE_TREE=1",
            Self::Slab => "-DPRPL_MEM_ENGINE_SLAB=1",
            Self::Heap => "-DPRPL_MEM_ENGINE_HEAP=1",
        }
    }

    /// Archive file name (`libprpl_rt_<engine>.a`).
    #[must_use]
    pub fn archive_filename(self) -> String {
        format!("libprpl_rt_{}.a", self.as_str())
    }
}

/// On-disk layout of a precompiled runtime sysroot under `share/prpl/rt/<triple>/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RtSysrootLayout {
    /// Target triple directory name (e.g. `x86_64-linux`).
    pub triple: String,
    /// Memory engine compiled into `archive_path`.
    pub engine: RtEngine,
    /// Directory `.../share/prpl/rt/<triple>/`.
    pub root_dir: PathBuf,
    /// Precompiled static archive `libprpl_rt_<engine>.a`.
    pub archive_path: PathBuf,
    /// Thin C11 API header `prpl_rt_api.h`.
    pub header_path: PathBuf,
    /// Deterministic SHA-256 hex digest covering ABI, triple, engine, and sources.
    pub digest: String,
    /// True when satisfied from the on-disk cache without recompiling.
    pub cache_hit: bool,
}

/// Host target triple tag (`<arch>-<os>`).
#[must_use]
pub fn host_triple() -> String {
    format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

/// Canonical thin C11 API header paired with `libprpl_rt_<engine>.a` (< 2 KiB).
#[must_use]
pub fn rt_api_header_source() -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(2048);
    out.push_str("#ifndef PRPL_RT_API_H\n#define PRPL_RT_API_H\n");
    out.push_str("#include <stdbool.h>\n#include <stdint.h>\n");
    for &(ret, name, params) in RT_API_PROTOS {
        let sep = if ret.ends_with('*') { "" } else { " " };
        let _ = writeln!(out, "extern {ret}{sep}{name}({params});");
    }
    out.push_str("#endif\n");
    out
}

/// Compute the deterministic SHA-256 digest for `(triple, engine, runtime source, header)`.
#[must_use]
pub fn sysroot_digest(triple: &str, engine: RtEngine) -> String {
    let mut hash = Sha256::new();
    hash.update(SYSROOT_ABI_VERSION.as_bytes());
    hash.update([0]);
    hash.update(triple.as_bytes());
    hash.update([0]);
    hash.update(engine.as_str().as_bytes());
    hash.update([0]);
    hash.update(PRPL_RT_C_SRC.as_bytes());
    hash.update([0]);
    hash.update(rt_api_header_source().as_bytes());
    format!("{:x}", hash.finalize())
}

/// Resolve `<base>/share/prpl/rt/<triple>/`, defaulting `<base>` to the PRPL cache root.
#[must_use]
pub fn resolve_sysroot_dir(base: Option<&Path>, triple: &str) -> PathBuf {
    let root = base.map_or_else(rt_cache_dir, Path::to_path_buf);
    root.join("share").join("prpl").join("rt").join(triple)
}

/// Ensure `libprpl_rt_<engine>.a` and `prpl_rt_api.h` exist under
/// `<base>/share/prpl/rt/<triple>/`, reusing cached artifacts when the digest matches.
pub fn precompile_rt_sysroot(
    base: Option<&Path>,
    triple: &str,
    engine: RtEngine,
) -> Result<RtSysrootLayout, String> {
    let root_dir = resolve_sysroot_dir(base, triple);
    let archive_path = root_dir.join(engine.archive_filename());
    let header_path = root_dir.join("prpl_rt_api.h");
    let stamp_path = root_dir.join(format!("libprpl_rt_{}.digest", engine.as_str()));
    let digest = sysroot_digest(triple, engine);

    if archive_path.is_file()
        && header_path.is_file()
        && fs::read_to_string(&stamp_path).ok().as_deref() == Some(digest.as_str())
    {
        return Ok(RtSysrootLayout {
            triple: triple.to_owned(),
            engine,
            root_dir,
            archive_path,
            header_path,
            digest,
            cache_hit: true,
        });
    }

    fs::create_dir_all(&root_dir).map_err(|e| {
        format!(
            prpl_diag::error_text!(rt_cache_dir_create),
            root_dir.display(),
            e
        )
    })?;
    build_engine_archive(&archive_path, engine)?;
    write_atomic(&header_path, rt_api_header_source().as_bytes())?;
    write_atomic(&stamp_path, digest.as_bytes())?;

    Ok(RtSysrootLayout {
        triple: triple.to_owned(),
        engine,
        root_dir,
        archive_path,
        header_path,
        digest,
        cache_hit: false,
    })
}

/// Compile a thin C11 user translation unit against `sysroot.header_path` and
/// link directly against `sysroot.archive_path`. Returns total duration in microseconds.
pub fn compile_c_against_precompiled_rt(
    c_source: &str,
    sysroot: &RtSysrootLayout,
    out_bin: &Path,
) -> Result<u64, String> {
    let start = Instant::now();
    let tmp =
        tempfile::tempdir().map_err(|e| format!(prpl_diag::error_text!(rt_temp_dir_create), e))?;
    let c_path = tmp.path().join("user_unit.c");
    let obj_path = tmp.path().join("user_unit.o");
    fs::write(&c_path, c_source)
        .map_err(|e| format!(prpl_diag::error_text!(write_c11_source), e))?;

    compile_user_object(&c_path, &obj_path, &sysroot.root_dir, sysroot.engine)?;
    let _ = link_cranelift_object(&obj_path, &sysroot.archive_path, out_bin)?;
    Ok(u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX))
}

fn build_engine_archive(archive_path: &Path, engine: RtEngine) -> Result<(), String> {
    let tmp =
        tempfile::tempdir().map_err(|e| format!(prpl_diag::error_text!(rt_temp_dir_create), e))?;
    let c_path = tmp.path().join("prpl_rt.c");
    let obj_path = tmp.path().join("prpl_rt.o");
    let tmp_archive = tmp.path().join("libprpl_rt.a");
    fs::write(&c_path, PRPL_RT_C_SRC)
        .map_err(|e| format!(prpl_diag::error_text!(rt_write_source), e))?;

    compile_c_object(&c_path, &obj_path, &[engine.c_define()], None)?;
    archive_object(&obj_path, &tmp_archive)?;
    let bytes = fs::read(&tmp_archive).map_err(|e| {
        format!(
            prpl_diag::error_text!(rt_install_archive),
            tmp_archive.display(),
            e
        )
    })?;
    write_atomic(archive_path, &bytes)
}

fn compile_user_object(
    c_path: &Path,
    obj_path: &Path,
    include_dir: &Path,
    engine: RtEngine,
) -> Result<(), String> {
    compile_c_object(c_path, obj_path, &[engine.c_define()], Some(include_dir))
}

fn compile_c_object(
    c_path: &Path,
    obj_path: &Path,
    extra_flags: &[&str],
    include_dir: Option<&Path>,
) -> Result<(), String> {
    let mut flags = vec![
        "-std=c11",
        "-O2",
        "-fPIC",
        "-fstack-protector-strong",
        "-ffunction-sections",
        "-fdata-sections",
        "-c",
    ];
    flags.extend_from_slice(extra_flags);
    for tool in ["cc", "gcc", "clang"] {
        if let Ok(mut cmd) = toolchain::command(tool) {
            cmd.args(&flags);
            if let Some(dir) = include_dir {
                cmd.arg("-I").arg(dir);
            }
            let output = cmd
                .arg(c_path)
                .arg("-o")
                .arg(obj_path)
                .output()
                .map_err(|e| format!(prpl_diag::error_text!(rt_spawn_tool), tool, e))?;
            if output.status.success() {
                return Ok(());
            }
            return Err(format!(
                prpl_diag::error_text!(rt_compile_archive),
                tool,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    let mut zig = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(rt_missing_c_compiler), e))?;
    zig.arg("cc").args(&flags);
    if let Some(dir) = include_dir {
        zig.arg("-I").arg(dir);
    }
    let output = zig
        .arg(c_path)
        .arg("-o")
        .arg(obj_path)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(rt_spawn_tool), "zig cc", e))?;
    if !output.status.success() {
        return Err(format!(
            prpl_diag::error_text!(rt_compile_archive),
            "zig cc",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn archive_object(obj_path: &Path, archive_path: &Path) -> Result<(), String> {
    for tool in ["ar", "llvm-ar"] {
        if let Ok(mut cmd) = toolchain::command(tool) {
            let output = cmd
                .args(["rcs"])
                .arg(archive_path)
                .arg(obj_path)
                .output()
                .map_err(|e| format!(prpl_diag::error_text!(rt_spawn_tool), tool, e))?;
            if output.status.success() {
                return Ok(());
            }
            return Err(format!(
                prpl_diag::error_text!(rt_archive_object),
                tool,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    let mut zig = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(rt_missing_archiver), e))?;
    let output = zig
        .args(["ar", "rcs"])
        .arg(archive_path)
        .arg(obj_path)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(rt_spawn_tool), "zig ar", e))?;
    if !output.status.success() {
        return Err(format!(
            prpl_diag::error_text!(rt_archive_object),
            "zig ar",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    let staged = dest.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&staged, bytes).map_err(|e| {
        format!(
            prpl_diag::error_text!(rt_stage_archive),
            staged.display(),
            e
        )
    })?;
    if fs::rename(&staged, dest).is_err() {
        let _ = fs::remove_file(&staged);
        fs::write(dest, bytes).map_err(|e| {
            format!(
                prpl_diag::error_text!(rt_install_archive),
                dest.display(),
                e
            )
        })?;
    }
    Ok(())
}
