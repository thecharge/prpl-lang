//! Runtime built-in and `std/*` execution helpers for `prpl-vm`.

mod algo;
mod clock;
mod collections;
mod collections_calls;
#[cfg(not(target_arch = "wasm32"))]
mod db_client_vm;
mod durable;
mod fft;
mod frame;
mod fs_regex;
mod graph_calls;
mod grid;
#[cfg(not(target_arch = "wasm32"))]
mod http_authority;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod http_client_vm;
mod http_ext;
pub(crate) mod http_helpers;
#[cfg(not(target_arch = "wasm32"))]
mod http_input;
#[cfg(not(target_arch = "wasm32"))]
mod http_json;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod http_pool;
#[cfg(not(target_arch = "wasm32"))]
mod http_transport;
#[cfg(not(target_arch = "wasm32"))]
mod http_upload;
mod http_url_ws;
mod inference;
mod integrate;
mod interpolate;
mod io;
pub(crate) mod json_output;
mod linalg;
mod ndimage;
pub(crate) mod net_calls;
mod num;
mod optimize;
mod os_calls;
mod plot;
pub(crate) mod pure_calls;
mod registry;
#[cfg(test)]
mod scalar_math;
mod signal;
mod sparse;
mod spatial;
mod state_calls;
mod std_calls;
mod temporal;
mod testing_calls;
#[cfg(test)]
mod tests_net_http;
#[cfg(test)]
mod tests_os_graph_fs;
#[cfg(test)]
mod tests_wave_b2;
#[cfg(test)]
mod tests_wave_c3;
mod wave_b2_calls;
mod wave_c3_calls;

use crate::eval::{Control, Vm};
use crate::value::{Value, VmFault, show_value};
use prpl_stdlib::{RingBuf, unicode_scalar_len, utf8_byte_len};
#[cfg(not(target_arch = "wasm32"))]
use std::fs;

impl Vm<'_> {
    fn eval_scientific_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match module {
            "fft" => fft::call(self, func, args, line).map(Some),
            "stats" if prpl_stdlib::inference::arity(func).is_some() => {
                inference::call(self, func, args, line).map(Some)
            }
            "interpolate" => interpolate::call(self, func, args, line).map(Some),
            "sparse" => sparse::call(self, func, args, line).map(Some),
            "spatial" => spatial::call(self, func, args, line).map(Some),
            "ndimage" => ndimage::call(self, func, args, line).map(Some),
            "integrate" => integrate::call(self, func, args, line).map(Some),
            "optimize" => optimize::call(self, func, args, line).map(Some),
            _ => Ok(None),
        }
    }

    pub(crate) fn eval_std_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(val) = self.eval_scientific_call(module, func, args, line)? {
            return Ok(Some(val));
        }
        match module {
            "plot" => return plot::call(self, func, args, line).map(Some),
            "linalg" => return linalg::call(self, func, args, line).map(Some),
            "signal" => return signal::call(self, func, args, line).map(Some),
            "frame" => return frame::call(self, func, args, line).map(Some),
            "array" => return num::call(self, func, args, line).map(Some),
            "sort" => return algo::call_sort(self, func, args, line).map(Some),
            "search" => return algo::call_search(self, func, args, line).map(Some),
            _ => {}
        }
        self.eval_catalog_call(module, func, args, line)
    }

    fn eval_catalog_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if module == "time" && matches!(func, "sample" | "utc_now_ms" | "utc_now_ns") {
            return Ok(Some(clock::read(func, self.cfg)));
        }
        if let Some(v) = pure_calls::eval_std_pure_call(module, func, args) {
            return Ok(Some(v));
        }
        if module == "math" && prpl_stdlib::math::lookup(func).is_some() {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F002,
                line,
                prpl_diag::native::MATH_OPERAND,
            )));
        }
        self.eval_std_state_call(module, func, args, line)
    }

    pub(crate) fn eval_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if name == "assume" && self.cfg.proof_trial {
            if matches!(args, [Value::Bool(false)]) {
                self.excluded = true;
                return Err(Control::Exit(None));
            }
            return Ok(Some(Value::Void));
        }
        if let Some(v) = self.eval_io_and_core_builtin(name, args, line)? {
            return Ok(Some(v));
        }
        if let Some(v) = collections::eval_math_builtin(name, args, line)? {
            return Ok(Some(v));
        }
        self.eval_collection_builtin(name, args, line)
    }

    fn print_values(&mut self, args: &[Value], line: usize) -> Result<Option<Value>, Control> {
        if let [Value::Text(text) | Value::JsonText(text)] = args {
            self.write_line(text, line)?;
        } else {
            let rendered: Vec<String> = args.iter().map(show_value).collect();
            self.write_line(&rendered.join(" "), line)?;
        }
        Ok(Some(Value::Void))
    }

    fn eval_io_and_core_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match name {
            "print" => self.print_values(args, line),
            "assert" => {
                if !matches!(args.first(), Some(Value::Bool(true))) {
                    let msg = args
                        .get(1)
                        .map_or_else(|| "assertion failed".to_owned(), show_value);
                    return Err(Control::Fault(VmFault::new(
                        prpl_diag::code::F001,
                        line,
                        msg,
                    )));
                }
                Ok(Some(Value::Void))
            }
            "len" => Ok(Some(Value::Int(self.value_length(args.first())))),
            "byte_len" => {
                let bytes = match args.first() {
                    Some(Value::Text(s) | Value::JsonText(s)) => utf8_byte_len(s),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(bytes).unwrap_or(0))))
            }
            "fill" => self.eval_fill_builtin(args, line).map(Some),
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
            "alloc_bytes" => Ok(Some(Value::Int(
                i64::try_from(self.probe.bytes).unwrap_or(i64::MAX),
            ))),
            "matmul" => collections::eval_matmul(args, line).map(Some),
            "crc32" => Ok(Some(collections::eval_crc32(args))),
            _ => self.eval_host_builtin(name, args, line),
        }
    }

    fn value_length(&self, value: Option<&Value>) -> i64 {
        let length = match value {
            Some(Value::List(items)) => items.len(),
            Some(Value::Text(text) | Value::JsonText(text)) => unicode_scalar_len(text),
            Some(Value::Record(fields)) => fields.len(),
            Some(Value::RingHandle(id)) => self.rings.get(*id).map_or(0, RingBuf::len),
            _ => 0,
        };
        i64::try_from(length).unwrap_or(0)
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

impl Vm<'_> {
    fn eval_fill_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let n = match args.first() {
            Some(Value::Int(i)) => usize::try_from(*i).unwrap_or(0),
            _ => 0,
        };
        let val = args.get(1).cloned().unwrap_or(Value::Int(0));
        let mut list = self.reserve_values(n, line)?;
        list.resize(n, val);
        Ok(Value::List(list))
    }

    pub(crate) fn range_values(
        &mut self,
        lo: i64,
        hi: i64,
        inclusive: bool,
        line: usize,
    ) -> Result<Value, Control> {
        let count = if hi < lo {
            0
        } else {
            lo.abs_diff(hi).saturating_add(u64::from(inclusive))
        };
        let mut list = self.reserve_values(usize::try_from(count).unwrap_or(usize::MAX), line)?;
        if inclusive {
            list.extend((lo..=hi).map(Value::Int));
        } else {
            list.extend((lo..hi).map(Value::Int));
        }
        Ok(Value::List(list))
    }

    fn reserve_values(&mut self, n: usize, line: usize) -> Result<Vec<Value>, Control> {
        let invalid_size = || {
            Control::Fault(VmFault::new(
                prpl_diag::code::F008,
                line,
                prpl_diag::native::ALLOCATION_SIZE_OVERFLOW,
            ))
        };
        let bytes = u64::try_from(n)
            .ok()
            .and_then(|n| n.checked_mul(8))
            .and_then(|n| n.checked_add(16))
            .ok_or_else(invalid_size)?;
        self.charge_alloc(bytes, line)?;
        let mut list = Vec::new();
        list.try_reserve_exact(n).map_err(|_| {
            Control::Fault(VmFault::new(
                prpl_diag::code::F008,
                line,
                prpl_diag::native::OUT_OF_MEMORY,
            ))
        })?;
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use crate::{VmConfig, run_program};

    #[test]
    fn catalog_math_rejects_bad_operand_and_accepts_valid_call() {
        let ok_prog = prpl_syntax::parse("use `std/math`\nprint(math.sqrt(9.0))\n", "test.prpl");
        assert!(ok_prog.diags.is_empty());
        let ok = run_program(&ok_prog.program, &VmConfig::default());
        assert!(ok.fault.is_none());
        assert_eq!(ok.stdout.trim(), "3.0");
        let bad_prog = prpl_syntax::parse("use `std/math`\nprint(math.sqrt(`bad`))\n", "test.prpl");
        assert!(bad_prog.diags.is_empty());
        let err = run_program(&bad_prog.program, &VmConfig::default());
        assert_eq!(
            err.fault.as_ref().map(|f| f.code),
            Some(prpl_diag::code::F002)
        );
        let clock_prog = prpl_syntax::parse(
            "use `std/time`\nprint(time.utc_now_ms() >= 0)\n",
            "test.prpl",
        );
        let clock_out = run_program(&clock_prog.program, &VmConfig::default());
        assert!(clock_out.fault.is_none());
        assert_eq!(clock_out.stdout.trim(), "true");
    }
}
