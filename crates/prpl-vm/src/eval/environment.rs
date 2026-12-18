//! Resolve explicit settings before host values. Sandboxes accept only explicit settings.
use super::{VmConfig, vm_mono_ns, vm_unix_ns};
use prpl_constants::env;

impl VmConfig {
    pub(crate) fn environment(&self, key: &str) -> Option<String> {
        self.env_vars.get(key).cloned().or_else(|| {
            if self.sandbox_fs || key.contains('\0') {
                None
            } else {
                std::env::var(key).ok()
            }
        })
    }

    pub(super) fn trace_context(&self) -> (String, String) {
        let header = self
            .environment(env::HOST_TRACEPARENT)
            .filter(|value| !value.is_empty())
            .or_else(|| self.environment(env::TRACEPARENT));
        if let Some(context) = header.as_deref().and_then(parse_context) {
            return context;
        }
        let hi = vm_unix_ns() ^ 0x9e37_79b9_7f4a_7c15;
        let lo = self.seed.wrapping_mul(0x517c_c1b7_2722_0a95) ^ vm_mono_ns();
        (format!("{hi:016x}{lo:016x}"), "0000000000000000".to_owned())
    }
}

fn hex(value: &str, width: usize) -> bool {
    value.len() == width
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn parse_context(header: &str) -> Option<(String, String)> {
    let mut fields = header.split('-');
    let (version, trace, parent, flags) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
    );
    if fields.next().is_some() || version != "00" || !hex(flags, 2) {
        return None;
    }
    if !hex(trace, 32)
        || !hex(parent, 16)
        || trace.trim_matches('0').is_empty()
        || parent.trim_matches('0').is_empty()
    {
        return None;
    }
    Some((trace.to_owned(), parent.to_owned()))
}
