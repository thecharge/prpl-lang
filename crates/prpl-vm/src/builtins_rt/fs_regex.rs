//! `std/fs` and `std/regex` runtime helpers for `prpl-vm` (host CLI + Browser WASM virtual FS).

use crate::eval::Vm;
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::{Regex, contains_bytes};
use std::path::{Path, PathBuf};

fn safe_path(args: &[Value]) -> Value {
    let [Value::Text(base), Value::Text(relative)] = args else {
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
        if self.cfg.uses_virtual_files()
            && let Some(result) = self.virtual_metadata(func, &path_str)
        {
            return Some(result);
        }
        match func {
            "exists" => {
                let p = self.resolve_fs_path(&path_str);
                Some(Value::Bool(p.exists()))
            }
            "is_dir" => {
                let p = self.resolve_fs_path(&path_str);
                Some(Value::Bool(p.is_dir()))
            }
            "is_file" => {
                let p = self.resolve_fs_path(&path_str);
                Some(Value::Bool(p.is_file()))
            }
            "file_size" => {
                let p = self.resolve_fs_path(&path_str);
                let sz =
                    std::fs::metadata(p).map_or(-1, |m| i64::try_from(m.len()).unwrap_or(i64::MAX));
                Some(Value::Int(sz))
            }
            "walk" => {
                let glob = args.get(1).map_or_else(String::new, show_value);
                let hidden = matches!(args.get(2), Some(Value::Bool(true)));
                let no_ignore = matches!(args.get(3), Some(Value::Bool(true)));
                Some(Value::List(
                    self.walk_files(&path_str, &glob, hidden, no_ignore),
                ))
            }
            "walk_opts" => {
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
                Some(Value::List(
                    self.walk_files(&path_str, &glob, hidden, no_ignore),
                ))
            }
            "is_stdin_pipe" => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    use std::io::IsTerminal;
                    Some(Value::Bool(!std::io::stdin().is_terminal()))
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Some(Value::Bool(false))
                }
            }
            "is_stdout_tty" => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    use std::io::IsTerminal;
                    Some(Value::Bool(std::io::stdout().is_terminal()))
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Some(Value::Bool(false))
                }
            }
            _ => None,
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

    fn eval_std_regex_mem(func: &str, pat: &str, args: &[Value]) -> Option<Value> {
        let hay = show_value(args.get(1).unwrap_or(&Value::Void));
        match func {
            "is_match" | "is_match_i" => {
                let ok =
                    Regex::compile(pat, func == "is_match_i").is_ok_and(|re| re.is_match(&hay));
                Some(Value::Bool(ok))
            }
            "find_all" => {
                let matches = Regex::compile(pat, false)
                    .map(|re| {
                        re.find_all(&hay)
                            .into_iter()
                            .map(|s| Value::Text(s.to_owned()))
                            .collect()
                    })
                    .unwrap_or_default();
                Some(Value::List(matches))
            }
            "replace" => {
                let repl = show_value(args.get(2).unwrap_or(&Value::Void));
                let out = Regex::compile(pat, false)
                    .map_or_else(|_| hay.clone(), |re| re.replace_all(&hay, &repl));
                Some(Value::Text(out))
            }
            "split" => {
                let parts = Regex::compile(pat, false).map_or_else(
                    |_| vec![Value::Text(hay.clone())],
                    |re| {
                        re.split(&hay)
                            .into_iter()
                            .map(|s| Value::Text(s.to_owned()))
                            .collect()
                    },
                );
                Some(Value::List(parts))
            }
            _ => None,
        }
    }

    pub(super) fn eval_std_regex(&mut self, func: &str, args: &[Value]) -> Option<Value> {
        let pat = show_value(args.first().unwrap_or(&Value::Void));
        if let Some(v) = Self::eval_std_regex_mem(func, &pat, args) {
            return Some(v);
        }
        match func {
            "search_file" => {
                let path_str = show_value(args.get(1).unwrap_or(&Value::Void));
                let opts = args.get(2);
                Some(self.eval_regex_search_file(&pat, &path_str, opts))
            }
            "search_files" => {
                let paths = match args.get(1) {
                    Some(Value::List(xs)) => xs.iter().map(show_value).collect::<Vec<_>>(),
                    _ => Vec::new(),
                };
                let opts = args.get(2);
                let sopts = SearchOpts::from_value(opts);
                let show_fn = matches!(
                    opts,
                    Some(Value::Record(r)) if matches!(r.get("show_filename"), Some(Value::Bool(true)))
                );
                let mut total_m = 0i64;
                let mut total_b = 0i64;
                let mut files_m = 0i64;
                for p in &paths {
                    if let Value::Record(r) = self.eval_regex_search_file(&pat, p, opts) {
                        let m = match r.get("matches") {
                            Some(Value::Int(n)) => *n,
                            _ => 0,
                        };
                        let b = match r.get("bytes") {
                            Some(Value::Int(n)) => *n,
                            _ => 0,
                        };
                        total_m += m;
                        total_b += b;
                        if m > 0 {
                            files_m += 1;
                            if sopts.has(FLAG_FILES) {
                                self.stdout.push_str(p);
                                self.stdout.push('\n');
                            } else if sopts.has(FLAG_COUNT) {
                                use std::fmt::Write as _;
                                if show_fn {
                                    let _ = writeln!(self.stdout, "{p}:{m}");
                                } else {
                                    let _ = writeln!(self.stdout, "{m}");
                                }
                            }
                        }
                    }
                }
                let mut rec = IndexMap::new();
                rec.insert("matches".to_owned(), Value::Int(total_m));
                rec.insert("match_spans".to_owned(), Value::Int(total_m));
                rec.insert("files_matched".to_owned(), Value::Int(files_m));
                rec.insert("bytes".to_owned(), Value::Int(total_b));
                rec.insert("error".to_owned(), Value::Bool(false));
                Some(Value::Record(rec))
            }
            _ => None,
        }
    }

    fn eval_regex_search_file(
        &mut self,
        pat: &str,
        path_str: &str,
        opts_val: Option<&Value>,
    ) -> Value {
        let opts = SearchOpts::from_value(opts_val);
        let content = if let Some(v) = self.cfg.virtual_files.get(path_str) {
            v.clone()
        } else {
            let p = self.resolve_fs_path(path_str);
            std::fs::read_to_string(p).unwrap_or_default()
        };
        let compiled = if opts.has(FLAG_FIXED) {
            None
        } else {
            Regex::compile(pat, opts.has(FLAG_ICASE)).ok()
        };
        let pat_low: Vec<u8> = if opts.has(FLAG_ICASE) {
            pat.bytes().map(|b| b.to_ascii_lowercase()).collect()
        } else {
            pat.as_bytes().to_vec()
        };
        let mut match_count: i64 = 0;
        let mut lines_out: Vec<Value> = Vec::new();
        for (idx, line) in content.lines().enumerate() {
            let raw_hit = if opts.has(FLAG_FIXED) {
                contains_bytes(line.as_bytes(), &pat_low, opts.has(FLAG_ICASE))
            } else {
                compiled.as_ref().is_some_and(|re| re.is_match(line))
            };
            let hit = if opts.has(FLAG_INVERT) {
                !raw_hit
            } else {
                raw_hit
            };
            if !hit {
                continue;
            }
            match_count += 1;
            if !opts.has(FLAG_COUNT) && !opts.has(FLAG_FILES) {
                let formatted = format_match_line(&opts, idx + 1, line);
                if opts.has(FLAG_PRINT) {
                    self.stdout.push_str(&formatted);
                    self.stdout.push('\n');
                } else {
                    lines_out.push(Value::Text(formatted));
                }
            }
            if opts.max_count > 0 && match_count >= opts.max_count {
                break;
            }
        }
        let mut rec = IndexMap::new();
        rec.insert("matches".to_owned(), Value::Int(match_count));
        rec.insert("match_spans".to_owned(), Value::Int(match_count));
        rec.insert(
            "bytes".to_owned(),
            Value::Int(i64::try_from(content.len()).unwrap_or(i64::MAX)),
        );
        rec.insert("error".to_owned(), Value::Bool(false));
        rec.insert("lines".to_owned(), Value::List(lines_out));
        Value::Record(rec)
    }
}

const FLAG_FIXED: u8 = 1 << 0;
const FLAG_ICASE: u8 = 1 << 1;
const FLAG_INVERT: u8 = 1 << 2;
const FLAG_LINE_NUM: u8 = 1 << 3;
const FLAG_COUNT: u8 = 1 << 4;
const FLAG_FILES: u8 = 1 << 5;
const FLAG_PRINT: u8 = 1 << 6;

struct SearchOpts {
    flags: u8,
    max_count: i64,
    prefix: String,
}

impl SearchOpts {
    const fn has(&self, flag: u8) -> bool {
        (self.flags & flag) != 0
    }

    fn from_value(v: Option<&Value>) -> Self {
        let mut flags = 0u8;
        let pairs = [
            ("fixed", FLAG_FIXED),
            ("ignore_case", FLAG_ICASE),
            ("invert", FLAG_INVERT),
            ("line_numbers", FLAG_LINE_NUM),
            ("count_only", FLAG_COUNT),
            ("files_only", FLAG_FILES),
            ("print_direct", FLAG_PRINT),
        ];
        if let Some(Value::Record(m)) = v {
            for (k, bit) in pairs {
                if matches!(m.get(k), Some(Value::Bool(true))) {
                    flags |= bit;
                }
            }
        }
        let max_count = match v {
            Some(Value::Record(m)) => match m.get("max_count") {
                Some(Value::Int(n)) => *n,
                _ => 0,
            },
            _ => 0,
        };
        let prefix = match v {
            Some(Value::Record(m)) => m.get("prefix").map_or_else(String::new, show_value),
            _ => String::new(),
        };
        Self {
            flags,
            max_count,
            prefix,
        }
    }
}

fn format_match_line(opts: &SearchOpts, line_no: usize, line: &str) -> String {
    match (!opts.prefix.is_empty(), opts.has(FLAG_LINE_NUM)) {
        (true, true) => format!("{}:{line_no}:{line}", opts.prefix),
        (true, false) => format!("{}:{line}", opts.prefix),
        (false, true) => format!("{line_no}:{line}"),
        (false, false) => line.to_owned(),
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
