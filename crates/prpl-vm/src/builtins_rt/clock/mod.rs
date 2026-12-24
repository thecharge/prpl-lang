//! Host-first wall-clock selection. Only a configured and permitted request can start IO.
#[cfg(not(target_arch = "wasm32"))]
mod client;
#[cfg(not(target_arch = "wasm32"))]
mod protocol;

use crate::{Value, VmConfig};
use prpl_diag::native;

#[derive(Debug, PartialEq, Eq)]
struct Reading {
    epoch_ns: i64,
    offset_us: i64,
    delay_us: i64,
    uncertainty_us: i64,
    stratum: u8,
}

fn sample(
    cfg: &VmConfig,
    (endpoint, permit): &(prpl_config::ntp::Endpoint, bool),
    attempts: &mut i64,
) -> Result<Reading, &'static str> {
    if cfg.uses_virtual_files() {
        return Err(native::CLOCK_UNAVAILABLE);
    }
    if !permit || cfg.forbid_io || cfg.proof_trial {
        return Err(native::CLOCK_DENIED);
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (endpoint, attempts);
        Err(native::CLOCK_UNAVAILABLE)
    }
    #[cfg(not(target_arch = "wasm32"))]
    client::query(endpoint, attempts)
}

pub(super) fn read(func: &str, cfg: &VmConfig) -> Value {
    use Value::{Bool, Int, Text};
    let host = cfg
        .wall_ns
        .map_or_else(prpl_stdlib::time::utc_now_ns, |read| read());
    let mut attempts = 0;
    let result = cfg
        .ntp
        .as_ref()
        .map(|settings| sample(cfg, settings, &mut attempts))
        .transpose();
    let reason = result.as_ref().err().copied().unwrap_or_default();
    let reading = result.ok().flatten();
    let epoch = reading.as_ref().map_or(host, |r| r.epoch_ns);
    match func {
        "utc_now_ms" => return Int(epoch / 1_000_000),
        "utc_now_ns" => return Int(epoch),
        _ => {}
    }
    let source = if reading.is_some() { "ntp" } else { "host" };
    let quality = if reading.is_some() {
        "unauthenticated"
    } else if cfg.ntp.is_some() {
        "fallback"
    } else {
        "local"
    };
    let number = |get: fn(&Reading) -> i64| Int(reading.as_ref().map_or(0, get));
    Value::Record(
        [
            ("host_ms", Int(host / 1_000_000)),
            ("epoch_ms", Int(epoch / 1_000_000)),
            ("source", Text(source.to_owned())),
            ("quality", Text(quality.to_owned())),
            ("reason", Text(reason.to_owned())),
            ("synchronized", Bool(reading.is_some())),
            ("attempts", Int(attempts)),
            ("offset_us", number(|v| v.offset_us)),
            ("delay_us", number(|v| v.delay_us)),
            ("uncertainty_us", number(|v| v.uncertainty_us)),
            ("stratum", number(|v| i64::from(v.stratum))),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect(),
    )
}
