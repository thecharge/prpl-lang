//! Pluggable hardware manifests for FPGA boards (`hw/boards/*.toml`, `ts2v` `*.board.json`),
//! IP cores (`hw/ips/*.toml`), and ASIC PDKs (`hw/pdks/*.toml`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// FPGA board manifest loaded from `hw/boards/*.toml` or `ts2v` `*.board.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HwBoardManifest {
    /// Board name (e.g. `ice40_hx8k_breakout`).
    pub name: String,
    /// FPGA family (`ice40`, `ecp5`, `gowin`, `artix7`).
    pub family: String,
    /// Device part number (`hx8k`, `um5g-85f`, etc.).
    pub device: String,
    /// Package identifier (`ct256`, `cabga381`, etc.).
    pub package: String,
    /// Primary clock frequency in Hz.
    pub clock_hz: u64,
    /// Deterministic pin constraint map (`signal -> pin`).
    #[serde(default)]
    pub pins: BTreeMap<String, String>,
}

/// Reusable RTL IP core manifest (`hw/ips/*.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HwIpManifest {
    /// IP core name.
    pub name: String,
    /// Semantic version string.
    pub version: String,
    /// Top-level `SystemVerilog` module name.
    pub top_module: String,
    /// Required clock domains.
    #[serde(default)]
    pub clock_domains: Vec<String>,
    /// Verilog/`SystemVerilog` source files relative to IP root.
    #[serde(default)]
    pub sources: Vec<String>,
}

/// ASIC Process Design Kit manifest (`hw/pdks/*.toml`, e.g. Sky130 / GF180MCU).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HwPdkManifest {
    /// PDK identifier (`sky130A`, `gf180mcuD`).
    pub name: String,
    /// Standard cell library name (`sky130_fd_sc_hd`).
    pub std_cell_lib: String,
    /// Nominal supply voltage in millivolts.
    pub vdd_mv: u32,
    /// Process/voltage/temperature timing corners.
    #[serde(default)]
    pub corners: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Ts2vBoardJson {
    name: String,
    #[serde(default = "default_family")]
    family: String,
    device: String,
    #[serde(default)]
    package: String,
    #[serde(alias = "clockHz", default)]
    clock_hz: u64,
    #[serde(default)]
    pins: BTreeMap<String, String>,
}

fn default_family() -> String {
    "generic".to_owned()
}

#[derive(Debug)]
enum ManifestErr {
    MissingIpFields,
    MissingPdkFields,
    MissingBoardFields,
    ZeroClock(String),
}

impl ManifestErr {
    fn into_string(self) -> String {
        match self {
            Self::MissingIpFields => {
                "hw IP manifest requires non-empty name and top_module".to_owned()
            }
            Self::MissingPdkFields => {
                "hw PDK manifest requires non-empty name, std_cell_lib, and vdd_mv > 0".to_owned()
            }
            Self::MissingBoardFields => {
                "hw board manifest requires non-empty name and device".to_owned()
            }
            Self::ZeroClock(name) => format!("hw board '{name}' must declare clock_hz > 0"),
        }
    }
}

/// Parse an `hw/boards/*.toml` manifest.
pub fn load_hw_board_toml(raw: &str) -> Result<HwBoardManifest, String> {
    let manifest: HwBoardManifest = toml::from_str(raw).map_err(|e| e.to_string())?;
    validate_board(&manifest)?;
    Ok(manifest)
}

/// Parse a `ts2v`-compatible `*.board.json` manifest.
pub fn load_ts2v_board_json(raw: &str) -> Result<HwBoardManifest, String> {
    let parsed: Ts2vBoardJson = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let manifest = HwBoardManifest {
        name: parsed.name,
        family: parsed.family,
        device: parsed.device,
        package: parsed.package,
        clock_hz: parsed.clock_hz,
        pins: parsed.pins,
    };
    validate_board(&manifest)?;
    Ok(manifest)
}

/// Parse an `hw/ips/*.toml` manifest.
pub fn load_hw_ip_toml(raw: &str) -> Result<HwIpManifest, String> {
    let ip: HwIpManifest = toml::from_str(raw).map_err(|e| e.to_string())?;
    if ip.name.is_empty() || ip.top_module.is_empty() {
        return Err(ManifestErr::MissingIpFields.into_string());
    }
    Ok(ip)
}

/// Parse an `hw/pdks/*.toml` manifest.
pub fn load_hw_pdk_toml(raw: &str) -> Result<HwPdkManifest, String> {
    let pdk: HwPdkManifest = toml::from_str(raw).map_err(|e| e.to_string())?;
    if pdk.name.is_empty() || pdk.std_cell_lib.is_empty() || pdk.vdd_mv == 0 {
        return Err(ManifestErr::MissingPdkFields.into_string());
    }
    Ok(pdk)
}

fn validate_board(board: &HwBoardManifest) -> Result<(), String> {
    if board.name.is_empty() || board.device.is_empty() {
        return Err(ManifestErr::MissingBoardFields.into_string());
    }
    if board.clock_hz == 0 {
        return Err(ManifestErr::ZeroClock(board.name.clone()).into_string());
    }
    Ok(())
}
