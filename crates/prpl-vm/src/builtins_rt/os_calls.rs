//! Complete `std/os` implementation for `prpl-vm` (fail-closed on `wasm32`, `#![forbid(unsafe_code)]`).

use crate::builtins_rt::io::io_error;
use crate::eval::Vm;
use crate::value::{Value, show_value};
use indexmap::IndexMap;

fn sarg(args: &[Value], idx: usize) -> String {
    args.get(idx).map_or_else(String::new, show_value)
}

#[cfg(not(target_arch = "wasm32"))]
fn os_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "linux" => "linux",
        "windows" => "windows",
        other => other,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_proc_status_int(prefix: &str) -> i64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/self/status") {
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix(prefix)
                    && let Some(tok) = rest.split_whitespace().next()
                    && let Ok(val) = tok.parse::<i64>()
                {
                    return val;
                }
            }
        }
    }
    let _ = prefix;
    -1
}

#[cfg(not(target_arch = "wasm32"))]
fn os_hostname() -> String {
    #[cfg(target_os = "linux")]
    if let Ok(s) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        let t = s.trim();
        if !t.is_empty() {
            return t.to_owned();
        }
    }
    for (k, v) in std::env::vars() {
        if matches!(k.as_str(), "HOSTNAME" | "COMPUTERNAME") && !v.is_empty() {
            return v;
        }
    }
    "localhost".to_owned()
}

#[cfg(not(target_arch = "wasm32"))]
fn apply_run_opts(
    vm: &Vm<'_>,
    cmd: &mut std::process::Command,
    opts: Option<&IndexMap<String, Value>>,
) {
    for (k, v) in &vm.env_overrides {
        match v {
            Some(val) => {
                cmd.env(k, val);
            }
            None => {
                cmd.env_remove(k);
            }
        }
    }
    let Some(map) = opts else {
        return;
    };
    if let Some(Value::Text(dir) | Value::JsonText(dir)) = map.get("cwd")
        && !dir.is_empty()
    {
        cmd.current_dir(dir);
    }
    if let Some(Value::Record(env_map)) = map.get("env") {
        for (k, v) in env_map {
            cmd.env(k, show_value(v));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_with_opts(vm: &Vm<'_>, args: &[Value]) -> Value {
    use std::io::Write;
    use std::process::Stdio;
    let prog = sarg(args, 0);
    let mut cmd = std::process::Command::new(&prog);
    if let Some(Value::List(items)) = args.get(1) {
        for item in items {
            cmd.arg(show_value(item));
        }
    }
    let opts = match args.get(2) {
        Some(Value::Record(r)) => Some(r),
        _ => None,
    };
    apply_run_opts(vm, &mut cmd, opts);
    let stdin_data = opts.and_then(|m| m.get("stdin")).and_then(|v| match v {
        Value::Null | Value::Void => None,
        other => Some(show_value(other)),
    });
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut rec = IndexMap::new();
    let Ok(mut child) = cmd.spawn() else {
        rec.insert("exit".to_owned(), Value::Int(-1));
        rec.insert("stdout".to_owned(), Value::Text(String::new()));
        rec.insert(
            "stderr".to_owned(),
            Value::Text("failed to spawn process".to_owned()),
        );
        return Value::Record(rec);
    };
    if let Some(input) = stdin_data
        && let Some(mut sin) = child.stdin.take()
    {
        let _ = sin.write_all(input.as_bytes());
    }
    match child.wait_with_output() {
        Ok(out) => {
            rec.insert(
                "exit".to_owned(),
                Value::Int(i64::from(out.status.code().unwrap_or(-1))),
            );
            rec.insert(
                "stdout".to_owned(),
                Value::Text(String::from_utf8_lossy(&out.stdout).into_owned()),
            );
            rec.insert(
                "stderr".to_owned(),
                Value::Text(String::from_utf8_lossy(&out.stderr).into_owned()),
            );
        }
        Err(e) => {
            rec.insert("exit".to_owned(), Value::Int(-1));
            rec.insert("stdout".to_owned(), Value::Text(String::new()));
            rec.insert("stderr".to_owned(), Value::Text(e.to_string()));
        }
    }
    Value::Record(rec)
}

#[cfg(not(target_arch = "wasm32"))]
const MAX_STDIN_READ_BYTES: usize = 64 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
fn eval_os_info(func: &str, sandbox: bool) -> Option<Value> {
    match func {
        "pid" => Some(Value::Int(i64::from(std::process::id()))),
        "ppid" => Some(Value::Int(read_proc_status_int("PPid:"))),
        "uid" => Some(Value::Int(read_proc_status_int("Uid:"))),
        "gid" => Some(Value::Int(read_proc_status_int("Gid:"))),
        "hostname" => Some(Value::Text(os_hostname())),
        "platform" => Some(Value::Text(os_platform().to_owned())),
        "arch" => Some(Value::Text(std::env::consts::ARCH.to_owned())),
        "cpu_count" => Some(Value::Int(
            std::thread::available_parallelism().map_or(1, |n| i64::try_from(n.get()).unwrap_or(1)),
        )),
        "cwd" => Some(if sandbox {
            io_error("os.cwd blocked by sandbox")
        } else {
            match std::env::current_dir() {
                Ok(p) => Value::Text(p.to_string_lossy().into_owned()),
                Err(e) => io_error(e.to_string()),
            }
        }),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn eval_os_env_all(vm: &Vm<'_>) -> Value {
    let mut map = IndexMap::new();
    if !vm.cfg.sandbox_fs {
        for (k, v) in std::env::vars() {
            map.insert(k, Value::Text(v));
        }
    }
    for (k, v) in &vm.cfg.env_vars {
        map.insert(k.clone(), Value::Text(v.clone()));
    }
    for (k, v) in &vm.env_overrides {
        match v {
            Some(val) => {
                map.insert(k.clone(), Value::Text(val.clone()));
            }
            None => {
                map.shift_remove(k);
            }
        }
    }
    Value::Record(map)
}

impl Vm<'_> {
    /// Dispatch extended `std/os` calls (`env_all`, `set_env`, `unset_env`, `cwd`, `chdir`,
    /// `pid`, `ppid`, `uid`, `gid`, `hostname`, `platform`, `arch`, `cpu_count`, `exit`,
    /// `stdout_write`, `stderr_write`, `stdin_read_all`, `run_opts`).
    pub(super) fn eval_std_os_ext(&mut self, func: &str, args: &[Value]) -> Option<Value> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = args;
            return Some(match func {
                "cpu_count" => Value::Int(1),
                "platform" => Value::Text("wasm".to_owned()),
                "arch" => Value::Text("wasm32".to_owned()),
                _ => io_error("std/os is unavailable on wasm32"),
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(v) = eval_os_info(func, self.cfg.sandbox_fs) {
                return Some(v);
            }
            match func {
                "env" => {
                    let key = sarg(args, 0);
                    let val = match self.env_overrides.get(&key) {
                        Some(v) => v.clone(),
                        None => self.cfg.environment(&key),
                    };
                    Some(val.map_or(Value::Null, Value::Text))
                }
                "env_all" => Some(eval_os_env_all(self)),
                "set_env" => {
                    self.env_overrides
                        .insert(sarg(args, 0), Some(sarg(args, 1)));
                    Some(Value::Void)
                }
                "unset_env" => {
                    self.env_overrides.insert(sarg(args, 0), None);
                    Some(Value::Void)
                }
                "chdir" | "exit" | "run_opts" => Some(self.eval_os_process_op(func, args)),
                "stdout_write" | "stderr_write" | "stdin_read_all" | "stdin_read_bytes" => {
                    self.eval_os_stdio(func, args)
                }
                _ => None,
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn eval_os_process_op(&self, func: &str, args: &[Value]) -> Value {
        if self.cfg.sandbox_fs {
            return io_error(format!("os.{func} blocked by sandbox"));
        }
        match func {
            "chdir" => match std::env::set_current_dir(sarg(args, 0)) {
                Ok(()) => Value::Void,
                Err(e) => io_error(e.to_string()),
            },
            "exit" => {
                let code = match args.first() {
                    Some(Value::Int(c)) => i32::try_from(*c).unwrap_or(1),
                    _ => 0,
                };
                std::process::exit(code);
            }
            _ => run_with_opts(self, args),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn eval_os_stdio(&mut self, func: &str, args: &[Value]) -> Option<Value> {
        match func {
            "stdout_write" => {
                self.write_raw(&sarg(args, 0));
                Some(Value::Void)
            }
            "stderr_write" => {
                self.stderr.push_str(&sarg(args, 0));
                Some(Value::Void)
            }
            "stdin_read_all" => Some(self.eval_stdin_read_all()),
            "stdin_read_bytes" => {
                let max_n = match args.first() {
                    Some(Value::Int(n)) if *n > 0 => match usize::try_from(*n) {
                        Ok(v) if v <= MAX_STDIN_READ_BYTES => v,
                        _ => {
                            return Some(io_error(
                                "stdin_read_bytes length exceeds maximum allowed buffer size",
                            ));
                        }
                    },
                    _ => 0,
                };
                Some(self.eval_stdin_read_bytes(max_n))
            }
            _ => None,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn eval_stdin_read_all(&mut self) -> Value {
        use std::io::Read;
        if let Some(lines) = &self.cfg.stdin_lines {
            let rest = if self.stdin_cursor < lines.len() {
                let s = lines[self.stdin_cursor..].join("\n");
                self.stdin_cursor = lines.len();
                s
            } else {
                String::new()
            };
            return Value::Text(rest);
        }
        if self.cfg.sandbox_fs {
            return io_error("stdin blocked by sandbox");
        }
        let mut buf = String::new();
        let _ = std::io::stdin().read_to_string(&mut buf);
        Value::Text(buf)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn eval_stdin_read_bytes(&mut self, max_bytes: usize) -> Value {
        use std::io::Read;
        if max_bytes == 0 {
            return Value::List(Vec::new());
        }
        if let Some(lines) = &self.cfg.stdin_lines {
            let rest = if self.stdin_cursor < lines.len() {
                let s = lines[self.stdin_cursor..].join("\n");
                self.stdin_cursor = lines.len();
                s
            } else {
                String::new()
            };
            let take = rest.len().min(max_bytes);
            return Value::List(
                rest.as_bytes()[..take]
                    .iter()
                    .map(|&b| Value::Int(i64::from(b)))
                    .collect(),
            );
        }
        if self.cfg.sandbox_fs {
            return io_error("stdin blocked by sandbox");
        }
        let cap = max_bytes.min(MAX_STDIN_READ_BYTES);
        let mut buf = vec![0u8; cap];
        let n = std::io::stdin().read(&mut buf).unwrap_or(0);
        Value::List(buf[..n].iter().map(|&b| Value::Int(i64::from(b))).collect())
    }
}
