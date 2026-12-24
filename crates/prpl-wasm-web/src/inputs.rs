//! Browser invocations receive explicit inputs. They never inherit host variables.
use prpl_vm::VmConfig;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Invocation {
    pub args: Vec<String>,
    pub stdin: Vec<String>,
    pub environment: BTreeMap<String, String>,
}

impl Invocation {
    pub(super) fn parse(raw: &str) -> Self {
        serde_json::from_str(raw).unwrap_or_else(|_| Self {
            args: serde_json::from_str(raw).unwrap_or_default(),
            ..Self::default()
        })
    }
}

pub(super) fn session(file: &str, files: BTreeMap<String, String>) -> VmConfig {
    let path = std::path::Path::new(file).with_file_name(prpl_constants::MANIFEST_FILE);
    let ntp = path
        .to_str()
        .and_then(|name| prpl_pkg::manifest::parse_runtime_settings(files.get(name)?, name).ok())
        .and_then(|m| m.ntp.map(|server| (server, m.capabilities.net)));
    VmConfig {
        ntp,
        wall_ns: Some(browser_wall),
        source_file: Some(file.into()),
        virtual_files: files,
        virtual_only: true,
        sandbox_fs: true,
        stdin_lines: Some(Vec::new()),
        clock_ns: Some(browser_clock),
        ..VmConfig::default()
    }
}

pub(super) fn proof_session(file: &str, files: &BTreeMap<String, String>, trial: u64) -> VmConfig {
    VmConfig {
        proof_trial: true,
        seed: trial.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        ..session(file, files.clone())
    }
}

pub(super) fn tree_shaking(flags: u8) -> bool {
    flags & 2 != 0
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    fn performance_now() -> f64;
    #[wasm_bindgen(js_namespace = Date, js_name = now)]
    fn date_now() -> f64;
}

fn browser_wall() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        nanos(date_now())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
        )
        .unwrap_or(i64::MAX)
    }
}

fn browser_clock() -> i64 {
    #[cfg(target_arch = "wasm32")]
    let ms = performance_now();
    #[cfg(not(target_arch = "wasm32"))]
    let ms = {
        use std::{sync::OnceLock, time::Instant};
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
    };
    nanos(ms)
}

pub(super) fn nanos(milliseconds: f64) -> i64 {
    let duration = std::time::Duration::from_secs_f64(milliseconds / 1000.0);
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}
