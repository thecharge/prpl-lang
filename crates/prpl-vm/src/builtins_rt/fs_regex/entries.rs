//! Safe-Rust `fs.list_entries` and `fs.stat_entry` implementation for `prpl-vm`.

use crate::value::Value;
use indexmap::IndexMap;
use std::collections::HashMap;
use std::fs::Metadata;
use std::path::Path;
use std::sync::OnceLock;

fn parse_id_table(path: &str) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    let Ok(raw) = std::fs::read_to_string(path) else {
        return map;
    };
    for line in raw.lines() {
        let mut parts = line.split(':');
        let Some(name) = parts.next() else { continue };
        let _ = parts.next();
        let Some(id_str) = parts.next() else { continue };
        if let Ok(id) = id_str.parse::<u32>() {
            map.entry(id).or_insert_with(|| name.to_string());
        }
    }
    map
}

fn lookup_user(uid: u32) -> String {
    static USERS: OnceLock<HashMap<u32, String>> = OnceLock::new();
    USERS
        .get_or_init(|| parse_id_table("/etc/passwd"))
        .get(&uid)
        .cloned()
        .unwrap_or_else(|| uid.to_string())
}

fn lookup_group(gid: u32) -> String {
    static GROUPS: OnceLock<HashMap<u32, String>> = OnceLock::new();
    GROUPS
        .get_or_init(|| parse_id_table("/etc/group"))
        .get(&gid)
        .cloned()
        .unwrap_or_else(|| gid.to_string())
}

#[cfg(unix)]
fn metadata_kind(meta: &Metadata) -> &'static str {
    use std::os::unix::fs::FileTypeExt;
    let ft = meta.file_type();
    if ft.is_file() {
        "file"
    } else if ft.is_dir() {
        "dir"
    } else if ft.is_symlink() {
        "symlink"
    } else if ft.is_fifo() {
        "fifo"
    } else if ft.is_socket() {
        "socket"
    } else if ft.is_block_device() {
        "block"
    } else if ft.is_char_device() {
        "char"
    } else {
        "other"
    }
}

#[cfg(not(unix))]
fn metadata_kind(meta: &Metadata) -> &'static str {
    let ft = meta.file_type();
    if ft.is_file() {
        "file"
    } else if ft.is_dir() {
        "dir"
    } else if ft.is_symlink() {
        "symlink"
    } else {
        "other"
    }
}

#[cfg(unix)]
fn platform_fields(meta: &Metadata) -> (i64, i64, u32, u32, i64, i64, i64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (
        i64::from(meta.mode()),
        i64::try_from(meta.nlink()).unwrap_or(1),
        meta.uid(),
        meta.gid(),
        meta.mtime(),
        meta.atime(),
        meta.ctime(),
        i64::try_from(meta.ino()).unwrap_or(0),
        i64::try_from(meta.blocks()).unwrap_or(0),
    )
}

#[cfg(not(unix))]
fn platform_fields(meta: &Metadata) -> (i64, i64, u32, u32, i64, i64, i64, i64, i64) {
    let mode = if meta.is_dir() { 0o40755 } else { 0o100644 };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    (mode, 1, 0, 0, mtime, mtime, mtime, 0, 0)
}

fn build_entry_record(name: String, path: &Path, meta: &Metadata) -> Value {
    let (mode, nlink, uid, gid, mtime, atime, ctime, inode, blocks) = platform_fields(meta);
    let kind = metadata_kind(meta);
    let (link_target, is_broken, links_dir) = if kind == "symlink" {
        let tgt = std::fs::read_link(path)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        match std::fs::metadata(path) {
            Ok(tm) => (tgt, false, tm.is_dir()),
            Err(_) => (tgt, true, false),
        }
    } else {
        (String::new(), false, false)
    };
    let is_exec = kind == "file" && (mode & 0o111) != 0;
    let mut rec = IndexMap::new();
    rec.insert("name".into(), Value::Text(name));
    rec.insert("kind".into(), Value::Text(kind.into()));
    rec.insert(
        "size".into(),
        Value::Int(i64::try_from(meta.len()).unwrap_or(i64::MAX)),
    );
    rec.insert("mode".into(), Value::Int(mode));
    rec.insert("nlink".into(), Value::Int(nlink));
    rec.insert("uid".into(), Value::Int(i64::from(uid)));
    rec.insert("gid".into(), Value::Int(i64::from(gid)));
    rec.insert("user".into(), Value::Text(lookup_user(uid)));
    rec.insert("group".into(), Value::Text(lookup_group(gid)));
    rec.insert("mtime".into(), Value::Int(mtime));
    rec.insert("atime".into(), Value::Int(atime));
    rec.insert("ctime".into(), Value::Int(ctime));
    rec.insert("inode".into(), Value::Int(inode));
    rec.insert("blocks".into(), Value::Int(blocks));
    rec.insert("link_target".into(), Value::Text(link_target));
    rec.insert("is_broken".into(), Value::Bool(is_broken));
    rec.insert("links_dir".into(), Value::Bool(links_dir));
    rec.insert("is_exec".into(), Value::Bool(is_exec));
    Value::Record(rec)
}

pub(super) fn list_entries(dir: &Path, follow: bool) -> Value {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Value::List(Vec::new());
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let meta = if follow {
            std::fs::metadata(&path)
        } else {
            std::fs::symlink_metadata(&path)
        };
        if let Ok(m) = meta {
            out.push(build_entry_record(name, &path, &m));
        }
    }
    Value::List(out)
}

pub(super) fn stat_entry(path: &Path, follow: bool) -> Value {
    let meta = if follow {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    };
    let Ok(m) = meta else {
        return Value::Null;
    };
    let name = path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    build_entry_record(name, path, &m)
}
