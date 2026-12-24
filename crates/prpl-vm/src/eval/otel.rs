//! VM OpenTelemetry span lifecycle and telemetry output helpers (`OBS7`, `OBS9`, `OBS11`).

use super::{Vm, VmOtelSpan, vm_mono_ns, vm_unix_ns};
use std::path::PathBuf;

impl Vm<'_> {
    pub(super) fn otel_enabled(&self) -> bool {
        self.cfg.telemetry_stream
            || matches!(self.cfg.otel_mode.as_str(), "stream" | "file" | "capture")
    }

    pub(super) fn enter_vm_span(&mut self, _name: &str) -> String {
        if !self.otel_enabled() {
            return String::new();
        }
        let id = format!(
            "{:016x}",
            self.otel_span_seq.wrapping_mul(0x517c_c1b7_2722_0a95)
        );
        self.otel_span_seq += 1;
        self.otel_stack.push(id.clone());
        id
    }

    pub(super) fn exit_vm_span(
        &mut self,
        name: &str,
        span_id: &str,
        start_mono: u64,
        start_unix: u64,
    ) {
        if !self.otel_enabled() || span_id.is_empty() {
            return;
        }
        let _ = self.otel_stack.pop();
        let parent_span_id = self
            .otel_stack
            .last()
            .cloned()
            .unwrap_or_else(|| self.otel_root_parent.clone());
        let end_mono = vm_mono_ns();
        let end_unix = vm_unix_ns();
        let sp = VmOtelSpan {
            trace_id: self.otel_trace_id.clone(),
            span_id: span_id.to_owned(),
            parent_span_id,
            name: name.to_owned(),
            start_time_unix_nano: start_unix,
            end_time_unix_nano: end_unix,
            duration_ns: end_mono.saturating_sub(start_mono),
            rss_bytes: self.peak_bytes,
        };
        if self.cfg.telemetry_stream || self.cfg.otel_mode == "stream" {
            self.stderr.push_str(&sp.to_jsonl_line());
        }
        self.otel_spans.push(sp);
    }

    pub(super) fn flush_otel_outputs(&mut self) {
        if !matches!(
            self.cfg.otel_mode.as_str(),
            "off" | "stream" | "file" | "capture"
        ) {
            let msg = prpl_diag::runtime::invalid_otel_mode(&self.cfg.otel_mode);
            if self.cfg.test_mode {
                self.stderr.push_str(&msg);
                self.stderr.push('\n');
            } else {
                eprintln!("{msg}");
            }
            return;
        }
        if self.cfg.otel_mode == "file" && !self.otel_spans.is_empty() {
            let path = self
                .cfg
                .otel_out
                .clone()
                .unwrap_or_else(|| PathBuf::from("spans.jsonl"));
            let mut body = String::new();
            for sp in &self.otel_spans {
                body.push_str(&sp.to_jsonl_line());
            }
            if std::fs::write(&path, body).is_err() {
                let msg = prpl_diag::runtime::unwritable_otel_file(&path.display().to_string());
                if self.cfg.test_mode {
                    self.stderr.push_str(&msg);
                    self.stderr.push('\n');
                } else {
                    eprintln!("{msg}");
                }
            }
        }
    }
}
