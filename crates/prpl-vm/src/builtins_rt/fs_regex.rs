//! `std/fs` and `std/regex` runtime helpers for `prpl-vm` (host CLI + Browser WASM virtual FS).

use crate::eval::{Control, Vm};
use crate::value::{Value, show_value};
use prpl_stdlib::Regex;
mod entries;
mod ops;
mod search;
use std::path::{Path, PathBuf};

fn safe_path(args: &[Value]) -> Value {
    let [
        Value::Text(base) | Value::JsonText(base),
        Value::Text(relative) | Value::JsonText(relative),
    ] = args
    else {
        return super::io::io_error(prpl_diag::native::UNSAFE_RELATIVE_PATH);
    };
    prpl_stdlib::safe_path(Path::new(base), relative).map_or_else(
        |_| super::io::io_error(prpl_diag::native::UNSAFE_RELATIVE_PATH),
        |path| Value::Text(path.to_string_lossy().into_owned()),
    )
}

impl Vm<'_> {
    fn resolve_fs_path(&self, raw: &str) -> PathBuf {
        let p = Path::new(raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.cfg.base_dir.join(p)
        }
    }

    pub(super) fn eval_std_fs(&self, func: &str, args: &[Value]) -> Option<Value> {
        let path_str = show_value(args.first().unwrap_or(&Value::Void));
        if func == "safe_path" {
            return Some(safe_path(args));
        }
        if self.cfg.uses_virtual_files() {
            return self.eval_virtual_fs(func, &path_str, args);
        }
        if self.cfg.sandbox_fs {
            return Self::sandbox_blocked_fs_op(func);
        }
        match func {
            "exists" => Some(Value::Bool(self.resolve_fs_path(&path_str).exists())),
            "is_dir" => Some(Value::Bool(self.resolve_fs_path(&path_str).is_dir())),
            "is_file" => Some(Value::Bool(self.resolve_fs_path(&path_str).is_file())),
            "file_size" => {
                let p = self.resolve_fs_path(&path_str);
                let sz =
                    std::fs::metadata(p).map_or(-1, |m| i64::try_from(m.len()).unwrap_or(i64::MAX));
                Some(Value::Int(sz))
            }
            "walk" => Some(self.eval_walk(&path_str, args)),
            "walk_opts" => Some(self.eval_walk_opts(&path_str, args)),
            "is_stdin_pipe" | "is_stdout_tty" => Some(Self::eval_tty_flag(func)),
            "list_entries" | "stat_entry" => {
                let p = self.resolve_fs_path(&path_str);
                let follow = matches!(args.get(1), Some(Value::Bool(true)));
                Some(if func == "list_entries" {
                    entries::list_entries(&p, follow)
                } else {
                    entries::stat_entry(&p, follow)
                })
            }
            _ => ops::eval_std_fs_ops(self, func, args),
        }
    }

    fn eval_virtual_fs(&self, func: &str, path_str: &str, args: &[Value]) -> Option<Value> {
        if let Some(result) = self.virtual_metadata(func, path_str) {
            return Some(result);
        }
        match func {
            "walk" => Some(self.eval_walk(path_str, args)),
            "walk_opts" => Some(self.eval_walk_opts(path_str, args)),
            "is_stdin_pipe" | "is_stdout_tty" => Some(Value::Bool(false)),
            "read" => {
                let key = path_str.strip_prefix("./").unwrap_or(path_str);
                Some(
                    self.virtual_fs
                        .get(path_str)
                        .or_else(|| self.virtual_fs.get(key))
                        .map_or_else(
                            || super::io::io_error(prpl_diag::runtime::cannot_read(path_str)),
                            |body| Value::Text(body.clone()),
                        ),
                )
            }
            _ => Self::sandbox_blocked_fs_op(func),
        }
    }

    fn sandbox_blocked_fs_op(func: &str) -> Option<Value> {
        let known_meta = matches!(
            func,
            "exists"
                | "is_dir"
                | "is_file"
                | "file_size"
                | "walk"
                | "walk_opts"
                | "is_stdin_pipe"
                | "is_stdout_tty"
                | "list_entries"
                | "stat_entry"
        );
        if known_meta || ops::is_known_fs_op(func) {
            Some(super::io::io_error("std/fs operation blocked by sandbox"))
        } else {
            None
        }
    }

    fn eval_walk(&self, path_str: &str, args: &[Value]) -> Value {
        let glob = args.get(1).map_or_else(String::new, show_value);
        let hidden = matches!(args.get(2), Some(Value::Bool(true)));
        let no_ignore = matches!(args.get(3), Some(Value::Bool(true)));
        Value::List(self.walk_files(path_str, &glob, hidden, no_ignore))
    }

    fn eval_walk_opts(&self, path_str: &str, args: &[Value]) -> Value {
        let mut glob = String::new();
        let mut hidden = false;
        let mut no_ignore = false;
        if let Some(Value::Record(m)) = args.get(1) {
            if let Some(Value::List(gs)) = m.get("globs")
                && let Some(first) = gs.first()
            {
                glob = show_value(first);
            }
            hidden = matches!(m.get("hidden"), Some(Value::Bool(true)));
            no_ignore = matches!(m.get("no_ignore"), Some(Value::Bool(true)));
        }
        Value::List(self.walk_files(path_str, &glob, hidden, no_ignore))
    }

    fn eval_tty_flag(func: &str) -> Value {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::io::IsTerminal;
            let val = if func == "is_stdin_pipe" {
                !std::io::stdin().is_terminal()
            } else {
                std::io::stdout().is_terminal()
            };
            Value::Bool(val)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = func;
            Value::Bool(false)
        }
    }

    fn virtual_metadata(&self, func: &str, path: &str) -> Option<Value> {
        let key = path.strip_prefix("./").unwrap_or(path);
        let file = self.virtual_fs.get(key);
        let directory = || {
            let prefix = format!("{}/", key.trim_end_matches('/'));
            matches!(key, "." | "") || self.virtual_fs.keys().any(|name| name.starts_with(&prefix))
        };
        match func {
            "exists" => Some(Value::Bool(file.is_some() || directory())),
            "is_dir" => Some(Value::Bool(directory())),
            "is_file" => Some(Value::Bool(file.is_some())),
            "file_size" => {
                Some(Value::Int(file.map_or(-1, |body| {
                    i64::try_from(body.len()).unwrap_or(i64::MAX)
                })))
            }
            _ => None,
        }
    }

    fn walk_files(
        &self,
        root: &str,
        glob: &str,
        include_hidden: bool,
        no_ignore: bool,
    ) -> Vec<Value> {
        if self.cfg.uses_virtual_files() {
            let mut matched: Vec<String> = self
                .virtual_fs
                .keys()
                .filter(|k| {
                    (root == "." || root.is_empty() || k.starts_with(root))
                        && (glob.is_empty() || simple_glob_match(glob, k))
                })
                .cloned()
                .collect();
            matched.sort();
            return matched.into_iter().map(Value::Text).collect();
        }
        let root_path = self.resolve_fs_path(root);
        let mut out = Vec::new();
        if root_path.is_file() {
            out.push(root.to_owned());
        } else if root_path.is_dir() {
            let mut ignores = Vec::new();
            if !no_ignore {
                load_gitignore(&root_path, &mut ignores);
            }
            walk_dir_rec(
                &root_path,
                &root_path,
                root,
                glob,
                include_hidden,
                &ignores,
                &mut out,
            );
        }
        out.sort();
        out.into_iter().map(Value::Text).collect()
    }

    fn invalid_pattern(line: usize) -> Control {
        Control::Fault(crate::value::VmFault::new(
            prpl_diag::code::F010,
            line,
            prpl_diag::native::REGEX_INVALID,
        ))
    }

    fn compile_regex(pat: &str, fold: bool, line: usize) -> Result<Regex, Control> {
        Regex::compile(pat, fold).map_err(|_| Self::invalid_pattern(line))
    }

    fn eval_std_regex_mem(
        func: &str,
        pat: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        let hay = show_value(args.get(1).unwrap_or(&Value::Void));
        let re = Self::compile_regex(pat, func == "is_match_i", line)?;
        let strings = |items: Vec<&str>| {
            Value::List(
                items
                    .into_iter()
                    .map(|s| Value::Text(s.to_owned()))
                    .collect(),
            )
        };
        Ok(Some(match func {
            "is_match" | "is_match_i" => Value::Bool(re.is_match(&hay)),
            "find_all" => strings(re.find_all(&hay)),
            "replace" => {
                let repl = show_value(args.get(2).unwrap_or(&Value::Void));
                Value::Text(re.replace_all(&hay, &repl))
            }
            "split" => strings(re.split(&hay)),
            _ => return Ok(None),
        }))
    }

    pub(super) fn eval_std_regex(
        &mut self,
        func: &str,
        args: &[Value],
        source_line: usize,
    ) -> Result<Option<Value>, Control> {
        let pat = show_value(args.first().unwrap_or(&Value::Void));
        if matches!(func, "search_file" | "search_files") {
            return self
                .search_paths(&pat, func == "search_files", args, source_line)
                .map(Some);
        }
        Self::eval_std_regex_mem(func, &pat, args, source_line)
    }
}

fn load_gitignore(dir: &Path, ignores: &mut Vec<String>) {
    if let Ok(raw) = std::fs::read_to_string(dir.join(".gitignore")) {
        for line in raw.lines() {
            let t = line.trim();
            if !t.is_empty() && !t.starts_with('#') && !t.starts_with('!') {
                ignores.push(t.trim_end_matches('/').to_owned());
            }
        }
    }
}

fn walk_dir_rec(
    root: &Path,
    cur: &Path,
    root_label: &str,
    glob: &str,
    include_hidden: bool,
    ignores: &[String],
    out: &mut Vec<String>,
) {
    let Ok(entries) = std::fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name == ".git" || (!include_hidden && name.starts_with('.')) {
            continue;
        }
        if ignores.iter().any(|ig| simple_glob_match(ig, name)) {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            walk_dir_rec(root, &path, root_label, glob, include_hidden, ignores, out);
        } else if ft.is_file() {
            if !glob.is_empty() && !simple_glob_match(glob, name) {
                continue;
            }
            if is_binary_file(&path) {
                continue;
            }
            out.push(display_walk_path(root, &path, root_label));
        }
    }
}

fn display_walk_path(root: &Path, path: &Path, label: &str) -> String {
    let relative = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    if label == "." {
        relative
    } else {
        format!("{}/{relative}", label.trim_end_matches('/'))
    }
}

fn is_binary_file(path: &Path) -> bool {
    use std::io::Read as _;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 8192];
    let n = f.read(&mut buf).unwrap_or(0);
    buf[..n].contains(&0)
}

fn simple_glob_match(pat: &str, text: &str) -> bool {
    let (p, t) = (pat.as_bytes(), text.as_bytes());
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

#[test]
fn displayed_walk_paths_keep_the_requested_root_only() {
    let root = Path::new("workspace");
    let file = root.join("src/main.prpl");
    assert_eq!(display_walk_path(root, &file, "."), "src/main.prpl");
    assert_eq!(
        display_walk_path(root, &file, "project/"),
        "project/src/main.prpl"
    );
}
