//! Runtime built-in and `std/*` execution helpers for `prpl-vm`.

mod collections;
mod fs_regex;
mod io;
mod std_calls;

use crate::eval::{Control, Vm, as_i64};
use crate::value::{Value, VmFault, show_value};
use prpl_stdlib::{RingBuf, unicode_scalar_len, utf8_byte_len};
#[cfg(not(target_arch = "wasm32"))]
use std::fs;

impl Vm<'_> {
    pub(crate) fn eval_std_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(v) = std_calls::eval_std_pure_call(module, func, args) {
            return Ok(Some(v));
        }
        self.eval_std_state_call(module, func, args, line)
    }

    pub(crate) fn eval_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(v) = self.eval_io_and_core_builtin(name, args, line)? {
            return Ok(Some(v));
        }
        if let Some(v) = collections::eval_math_builtin(name, args, line)? {
            return Ok(Some(v));
        }
        self.eval_collection_builtin(name, args, line)
    }

    fn eval_io_and_core_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match name {
            "print" => {
                let rendered: Vec<String> = args.iter().map(show_value).collect();
                self.stdout.push_str(&rendered.join(" "));
                self.stdout.push('\n');
                Ok(Some(Value::Void))
            }
            "assert" => {
                if !matches!(args.first(), Some(Value::Bool(true))) {
                    let msg = args
                        .get(1)
                        .map_or_else(|| "assertion failed".to_owned(), show_value);
                    return Err(Control::Fault(VmFault::new("F001", line, msg)));
                }
                Ok(Some(Value::Void))
            }
            "len" => {
                let n = match args.first() {
                    Some(Value::List(xs)) => xs.len(),
                    Some(Value::Text(s)) => unicode_scalar_len(s),
                    Some(Value::Record(m)) => m.len(),
                    Some(Value::RingHandle(id)) => self.rings.get(*id).map_or(0, RingBuf::len),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            "byte_len" => {
                let n = match args.first() {
                    Some(Value::Text(s)) => utf8_byte_len(s),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            "fill" => Ok(Some(eval_fill_builtin(args))),
            "is_ok" => Ok(Some(Value::Bool(!matches!(
                args.first(),
                Some(Value::Err { .. })
            )))),
            "is_err" => Ok(Some(Value::Bool(matches!(
                args.first(),
                Some(Value::Err { .. })
            )))),
            "text" => Ok(Some(Value::Text(show_value(
                args.first().unwrap_or(&Value::Void),
            )))),
            "read" => self.eval_read_builtin(args, line).map(Some),
            "read_lines" => self.eval_read_lines_builtin(args, line).map(Some),
            "read_chunks" => self.eval_read_chunks_builtin(args, line).map(Some),
            "now_ms" => Ok(Some(Value::Int(monotonic_now_ns() / 1_000_000))),
            "now_ns" => Ok(Some(Value::Int(monotonic_now_ns()))),
            "write" => self.eval_write_builtin(args, line).map(Some),
            "write_csv" => self.eval_write_csv_builtin(args, line).map(Some),
            "sleep" => {
                let ms = u64::try_from(as_i64(args.first()).max(0)).unwrap_or(0);
                self.round_sleep_ms += ms;
                Ok(Some(Value::Void))
            }
            "env" => {
                let key = show_value(args.first().unwrap_or(&Value::Void));
                let val = if self.cfg.sandbox_fs {
                    self.cfg.env_vars.get(&key).cloned()
                } else {
                    self.cfg
                        .env_vars
                        .get(&key)
                        .cloned()
                        .or_else(|| std::env::var(&key).ok())
                };
                Ok(Some(val.map_or(Value::Null, Value::Text)))
            }
            "alloc_bytes" => Ok(Some(Value::Int(
                i64::try_from(self.probe.bytes).unwrap_or(i64::MAX),
            ))),
            "matmul" => collections::eval_matmul(args, line).map(Some),
            "crc32" => Ok(Some(collections::eval_crc32(args))),
            _ => Ok(None),
        }
    }
}

fn monotonic_now_ns() -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        use std::time::Instant;
        static START: OnceLock<Instant> = OnceLock::new();
        let elapsed = START.get_or_init(Instant::now).elapsed().as_nanos();
        i64::try_from(elapsed).unwrap_or(i64::MAX)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

pub(super) fn read_process_rss_bytes(fallback_peak: u64) -> i64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(statm) = fs::read_to_string("/proc/self/statm")
            && let Some(res_pages) = statm
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u64>().ok())
        {
            return i64::try_from(res_pages.saturating_mul(4096)).unwrap_or(i64::MAX);
        }
    }
    i64::try_from(fallback_peak).unwrap_or(i64::MAX)
}

fn eval_fill_builtin(args: &[Value]) -> Value {
    let n = match args.first() {
        Some(Value::Int(i)) if *i > 0 => usize::try_from(*i).unwrap_or(0),
        _ => 0,
    };
    let val = args.get(1).cloned().unwrap_or(Value::Int(0));
    Value::List(vec![val; n])
}
