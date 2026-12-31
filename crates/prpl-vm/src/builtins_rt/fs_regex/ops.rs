//! Extended `std/fs` operations for `prpl-vm` (fail-closed on `wasm32`).

use crate::builtins_rt::io::io_error;
use crate::eval::Vm;
use crate::value::{Value, show_value};
use std::path::Path;

fn io_err_msg(err: &std::io::Error) -> Value {
    io_error(err.to_string())
}

fn sarg(args: &[Value], idx: usize) -> String {
    args.get(idx).map_or_else(String::new, show_value)
}

#[cfg(not(target_arch = "wasm32"))]
fn list_names_host(dir: &Path, include_hidden: bool) -> Value {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Value::List(Vec::new());
    };
    let mut names = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !include_hidden && name.starts_with('.') {
            continue;
        }
        names.push(name);
    }
    names.sort();
    Value::List(names.into_iter().map(Value::Text).collect())
}

#[cfg(not(target_arch = "wasm32"))]
fn remove_path(p: &Path) -> std::io::Result<()> {
    if p.is_dir() && !p.is_symlink() {
        std::fs::remove_dir(p)
    } else {
        std::fs::remove_file(p)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn remove_all_path(p: &Path) -> std::io::Result<()> {
    if p.is_dir() && !p.is_symlink() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_bytes_host(p: &Path) -> Value {
    match std::fs::read(p) {
        Ok(bytes) => Value::List(
            bytes
                .into_iter()
                .map(|b| Value::Int(i64::from(b)))
                .collect(),
        ),
        Err(e) => io_err_msg(&e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write_bytes_host(p: &Path, val: Option<&Value>) -> Value {
    let Some(Value::List(items)) = val else {
        return io_error("fs.write_bytes expects a list of byte integers");
    };
    let mut buf = Vec::with_capacity(items.len());
    for item in items {
        let Value::Int(v) = item else {
            return io_error("fs.write_bytes expects byte integers 0..255");
        };
        let Ok(b) = u8::try_from(*v) else {
            return io_error("fs.write_bytes byte out of range 0..255");
        };
        buf.push(b);
    }
    match std::fs::write(p, buf) {
        Ok(()) => Value::Void,
        Err(e) => io_err_msg(&e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn append_text_host(p: &Path, content: &str) -> Value {
    use std::io::Write;
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
    {
        Ok(mut f) => match f.write_all(content.as_bytes()) {
            Ok(()) => Value::Void,
            Err(e) => io_err_msg(&e),
        },
        Err(e) => io_err_msg(&e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn symlink_host(target: &Path, link: &Path) -> Value {
    #[cfg(unix)]
    let res = std::os::unix::fs::symlink(target, link);
    #[cfg(not(unix))]
    let res: std::io::Result<()> = Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        prpl_diag::native::CANNOT_READ_FILE,
    ));
    match res {
        Ok(()) => Value::Void,
        Err(e) => io_err_msg(&e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn chmod_host(p: &Path, mode: i64) -> Value {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let Ok(bits) = u32::try_from(mode & 0o7777) else {
            return io_error("invalid chmod mode");
        };
        match std::fs::set_permissions(p, std::fs::Permissions::from_mode(bits)) {
            Ok(()) => Value::Void,
            Err(e) => io_err_msg(&e),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (p, mode);
        io_error("fs.chmod unsupported on this platform")
    }
}

#[cfg(not(target_arch = "wasm32"))]
const MAX_FS_READ_BYTES: usize = 64 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
fn is_safe_temp_prefix(prefix: &str) -> bool {
    !prefix.contains('/')
        && !prefix.contains('\\')
        && !prefix.contains("..")
        && !prefix.contains('\0')
}

#[cfg(not(target_arch = "wasm32"))]
fn temp_file_host(prefix: &str) -> Value {
    if !is_safe_temp_prefix(prefix) {
        return io_error("invalid temp_file prefix");
    }
    let dir = std::env::temp_dir();
    let pref = if prefix.is_empty() { "prpl_" } else { prefix };
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    for attempt in 0u64..1000 {
        let candidate = dir.join(format!("{pref}{pid}_{nanos}_{attempt}"));
        if std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
            .is_ok()
        {
            return Value::Text(candidate.to_string_lossy().into_owned());
        }
    }
    io_error("cannot create temporary file")
}

#[cfg(not(target_arch = "wasm32"))]
fn eval_fs_mut_ops(vm: &Vm<'_>, func: &str, args: &[Value]) -> Option<Value> {
    let p = vm.resolve_fs_path(&sarg(args, 0));
    match func {
        "mkdir" => Some(std::fs::create_dir(&p).map_or_else(|e| io_err_msg(&e), |()| Value::Void)),
        "mkdir_all" => {
            Some(std::fs::create_dir_all(&p).map_or_else(|e| io_err_msg(&e), |()| Value::Void))
        }
        "remove" => Some(remove_path(&p).map_or_else(|e| io_err_msg(&e), |()| Value::Void)),
        "remove_all" => Some(remove_all_path(&p).map_or_else(|e| io_err_msg(&e), |()| Value::Void)),
        "rename" => {
            let dst = vm.resolve_fs_path(&sarg(args, 1));
            Some(std::fs::rename(&p, &dst).map_or_else(|e| io_err_msg(&e), |()| Value::Void))
        }
        "copy" => {
            let dst = vm.resolve_fs_path(&sarg(args, 1));
            Some(match std::fs::copy(&p, &dst) {
                Ok(n) => Value::Int(i64::try_from(n).unwrap_or(i64::MAX)),
                Err(e) => io_err_msg(&e),
            })
        }
        "append" => Some(append_text_host(&p, &sarg(args, 1))),
        "read" => Some(match std::fs::read_to_string(&p) {
            Ok(s) => Value::Text(s),
            Err(e) => io_err_msg(&e),
        }),
        "write" => Some(match std::fs::write(&p, sarg(args, 1).as_bytes()) {
            Ok(()) => Value::Void,
            Err(e) => io_err_msg(&e),
        }),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn eval_fs_ext_ops(vm: &Vm<'_>, func: &str, args: &[Value]) -> Option<Value> {
    let p = vm.resolve_fs_path(&sarg(args, 0));
    match func {
        "list_names" => {
            let include_hidden = matches!(args.get(1), Some(Value::Bool(true)));
            Some(list_names_host(&p, include_hidden))
        }
        "read_bytes" => Some(read_bytes_host(&p)),
        "write_bytes" => Some(write_bytes_host(&p, args.get(1))),
        "readlink" => Some(match std::fs::read_link(&p) {
            Ok(target) => Value::Text(target.to_string_lossy().into_owned()),
            Err(e) => io_err_msg(&e),
        }),
        "symlink" => {
            let target = Path::new(&sarg(args, 0)).to_path_buf();
            let link = vm.resolve_fs_path(&sarg(args, 1));
            Some(symlink_host(&target, &link))
        }
        "canonicalize" => Some(match std::fs::canonicalize(&p) {
            Ok(canon) => Value::Text(canon.to_string_lossy().into_owned()),
            Err(e) => io_err_msg(&e),
        }),
        "chmod" => {
            let mode = match args.get(1) {
                Some(Value::Int(m)) => *m,
                _ => 0o644,
            };
            Some(chmod_host(&p, mode))
        }
        "temp_dir" => Some(Value::Text(
            std::env::temp_dir().to_string_lossy().into_owned(),
        )),
        "temp_file" => Some(temp_file_host(&sarg(args, 0))),
        _ => eval_fs_io_ops(vm, func, &p, args),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn eval_fs_seek(p: &Path, args: &[Value]) -> Value {
    use std::io::{Read, Seek, SeekFrom};
    let off = match args.get(1) {
        Some(Value::Int(n)) if *n >= 0 => u64::try_from(*n).unwrap_or(0),
        _ => return io_error("seek offset must be non-negative"),
    };
    let req_len = match args.get(2) {
        Some(Value::Int(n)) if *n >= 0 => match usize::try_from(*n) {
            Ok(v) if v <= MAX_FS_READ_BYTES => v,
            _ => return io_error("seek length exceeds maximum allowed buffer size"),
        },
        Some(Value::Int(_)) => return io_error("seek length must be non-negative"),
        _ => 0,
    };
    let mut f = match std::fs::File::open(p) {
        Ok(f) => f,
        Err(e) => return io_err_msg(&e),
    };
    let remaining = f.metadata().ok().map_or(req_len, |m| {
        usize::try_from(m.len().saturating_sub(off)).unwrap_or(MAX_FS_READ_BYTES)
    });
    let len = req_len.min(remaining).min(MAX_FS_READ_BYTES);
    if let Err(e) = f.seek(SeekFrom::Start(off)) {
        return io_err_msg(&e);
    }
    let mut buf = vec![0u8; len];
    match f.read(&mut buf) {
        Ok(n) => Value::List(buf[..n].iter().map(|&b| Value::Int(i64::from(b))).collect()),
        Err(e) => io_err_msg(&e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn eval_fs_io_ops(vm: &Vm<'_>, func: &str, p: &Path, args: &[Value]) -> Option<Value> {
    match func {
        "truncate" => {
            let len = match args.get(1) {
                Some(Value::Int(n)) if *n >= 0 => u64::try_from(*n).unwrap_or(0),
                _ => return Some(io_error("truncate length must be non-negative")),
            };
            Some(
                match std::fs::OpenOptions::new()
                    .write(true)
                    .open(p)
                    .and_then(|f| f.set_len(len))
                {
                    Ok(()) => Value::Bool(true),
                    Err(e) => io_err_msg(&e),
                },
            )
        }
        "hard_link" => {
            let dst = vm.resolve_fs_path(&sarg(args, 1));
            Some(match std::fs::hard_link(p, &dst) {
                Ok(()) => Value::Bool(true),
                Err(e) => io_err_msg(&e),
            })
        }
        "flush" => Some(match std::fs::File::open(p).and_then(|f| f.sync_all()) {
            Ok(()) => Value::Bool(true),
            Err(e) => io_err_msg(&e),
        }),
        "seek" => Some(eval_fs_seek(p, args)),
        _ => None,
    }
}

pub(super) fn is_known_fs_op(func: &str) -> bool {
    matches!(
        func,
        "list_names"
            | "mkdir"
            | "mkdir_all"
            | "remove"
            | "remove_all"
            | "rename"
            | "copy"
            | "append"
            | "read"
            | "write"
            | "read_bytes"
            | "write_bytes"
            | "readlink"
            | "symlink"
            | "canonicalize"
            | "chmod"
            | "temp_dir"
            | "temp_file"
            | "truncate"
            | "hard_link"
            | "flush"
            | "seek"
    )
}

/// Dispatch extended `std/fs` operations (fail-closed on `wasm32` and in sandbox mode).
pub(super) fn eval_std_fs_ops(vm: &Vm<'_>, func: &str, args: &[Value]) -> Option<Value> {
    if vm.cfg.sandbox_fs || vm.cfg.uses_virtual_files() {
        return is_known_fs_op(func).then(|| io_error("std/fs operation blocked by sandbox"));
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (vm, args);
        return is_known_fs_op(func).then(|| io_error("std/fs operation is unavailable on wasm32"));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(v) = eval_fs_mut_ops(vm, func, args) {
            return Some(v);
        }
        eval_fs_ext_ops(vm, func, args)
    }
}
