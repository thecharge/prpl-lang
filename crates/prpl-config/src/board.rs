//! External selectable MCU board definitions (`boards/*.toml` or `board.toml`).
//!
//! Silicon support (`esp32c3`, `esp32c6`, `esp32c61`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`,
//! `ch32v307`) is built into the compiler; physical pinouts and named ports (`led`,
//! `button`, `uart0`, `i2c0`, `spi0`, `pwm0`, `adc0`) live in external TOML files
//! selected via `[build] board = "..."` in `pkg.toml` or a local `board.toml`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod ports;

/// Built-in freestanding MCU silicon targets supported by PRPL.
pub const SUPPORTED_MCUS: &[&str] = &[
    "esp32c3", "esp32c6", "esp32c61", "stm32f4", "stm32h7", "rp2040", "rp2350", "nrf52840",
    "ch32v003", "ch32v307",
];

/// Top-level external board definition parsed from a TOML file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardDefinition {
    /// Board identity, silicon MCU target, clock, and memory limits.
    pub board: BoardMeta,
    /// Named single-pin GPIO definitions (e.g. `led`, `button`, `adc0`).
    #[serde(default)]
    pub pins: BTreeMap<String, PinSpec>,
    /// Named multi-pin peripheral ports (e.g. `uart0`, `i2c0`, `spi0`, `pwm0`).
    #[serde(default)]
    pub ports: BTreeMap<String, PortSpec>,
    /// Relocatable driver objects relative to this board's TOML file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub drivers: BTreeMap<String, PathBuf>,
    /// Optional linker memory origins and fixed-slab sizing (`[memory]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<BoardMemory>,
    /// Named memory-mapped I/O peripheral register windows (`[mmio.<name>]`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mmio: BTreeMap<String, MmioRegion>,
    /// Optional emulator/simulator target metadata (`[sim]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim: Option<BoardSim>,
}

/// Optional `[memory]` linker origin and fixed-slab sizing for freestanding boards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardMemory {
    /// Flash base address in the MCU address space.
    pub flash_origin: u64,
    /// SRAM base address in the MCU address space.
    pub ram_origin: u64,
    /// Fixed-slab arena size in bytes reserved within SRAM.
    pub slab_bytes: u64,
}

/// Named memory-mapped I/O peripheral register window under `[mmio.<name>]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MmioRegion {
    /// Base physical address of the MMIO peripheral block.
    pub base: u64,
    /// Byte length of the register block.
    pub size: u64,
    /// Access policy (`"ro"`, `"wo"`, or `"rw"`).
    pub access: String,
}

/// Optional `[sim]` hardware emulator metadata (e.g. QEMU or Renode).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardSim {
    /// Simulator runner binary or backend (`"qemu"`, `"renode"`, etc.).
    pub runner: String,
    /// Target machine identifier passed to the simulator.
    pub machine: String,
}

/// One resolution pass for package requirements and board routing.
#[derive(Debug, Default)]
pub struct BoardSelection {
    /// Path of the selected definition and its checked declarations.
    pub board: Option<(PathBuf, BoardDefinition)>,
    /// Required driver functions per named port.
    pub required: BTreeMap<String, Vec<String>>,
}

/// `[board]` metadata and hardware resource bounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardMeta {
    /// Human-readable board identifier (e.g. `"esp32c3-devkitm-1"`).
    pub name: String,
    /// Built-in MCU silicon preset (`esp32c3`, `stm32f4`, `rp2040`, etc.).
    pub mcu: String,
    /// Target CPU architecture (`"riscv32"` or `"arm-cortex-m"`).
    pub arch: String,
    /// Core clock frequency in Hz.
    pub clock_hz: u64,
    /// Total SRAM in bytes (used to bound freestanding `FixedSlab` arenas).
    pub ram_bytes: u64,
    /// Total flash storage in bytes.
    pub flash_bytes: u64,
    /// RAM reserved by the board startup code for the stack, if specified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_bytes: Option<u64>,
}

/// Named GPIO pin entry under `[pins]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinSpec {
    /// Physical GPIO pin number on the MCU package.
    pub pin: u16,
    /// Pin direction/mode (`"output"`, `"input"`, `"input_pullup"`, `"analog"`, `"pwm"`).
    pub mode: String,
    /// True when logic low activates the connected device (e.g. active-low LED/button).
    #[serde(default)]
    pub active_low: bool,
    /// Optional human-readable description shown in LSP hover and completion.
    #[serde(default)]
    pub description: Option<String>,
}

/// Named peripheral port entry under `[ports.<name>]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortSpec {
    /// Controller class or bus protocol, checked against the selected MCU.
    pub kind: String,
    /// Single channel for an analog or PWM port.
    pub pin: Option<u16>,
    /// RS-485 driver enable.
    pub de: Option<u16>,
    /// Nominal CAN rate in bits per second.
    pub bitrate: Option<u32>,
    /// CAN FD data phase rate in bits per second.
    pub data_bitrate: Option<u32>,
    /// Serial or CAN TX pin.
    #[serde(default)]
    pub tx: Option<u16>,
    /// Serial or CAN RX pin.
    #[serde(default)]
    pub rx: Option<u16>,
    /// UART baud rate.
    #[serde(default)]
    pub baud: Option<u32>,
    /// I2C SDA pin.
    #[serde(default)]
    pub sda: Option<u16>,
    /// I2C SCL pin.
    #[serde(default)]
    pub scl: Option<u16>,
    /// SPI SCK pin.
    #[serde(default)]
    pub sck: Option<u16>,
    /// SPI MOSI pin.
    #[serde(default)]
    pub mosi: Option<u16>,
    /// SPI MISO pin.
    #[serde(default)]
    pub miso: Option<u16>,
    /// SPI chip-select pin.
    #[serde(default)]
    pub cs: Option<u16>,
    /// Bus frequency in Hz (I2C/SPI/PWM).
    #[serde(default)]
    pub freq_hz: Option<u32>,
    /// Optional human-readable description shown in LSP hover and completion.
    #[serde(default)]
    pub description: Option<String>,
}

impl PortSpec {
    /// Return all `(signal_name, gpio_pin)` pairs claimed by this port.
    pub fn signal_pins(&self) -> Vec<(&'static str, u16)> {
        let mut out = Vec::new();
        for (sig, pin) in [
            ("tx", self.tx),
            ("rx", self.rx),
            ("sda", self.sda),
            ("scl", self.scl),
            ("sck", self.sck),
            ("mosi", self.mosi),
            ("miso", self.miso),
            ("cs", self.cs),
            ("pin", self.pin),
            ("de", self.de),
        ] {
            if let Some(p) = pin {
                out.push((sig, p));
            }
        }
        out
    }

    /// Format a compact summary of pins and rate for LSP completion/hover.
    pub fn summary(&self) -> String {
        let pins = self
            .signal_pins()
            .into_iter()
            .map(|(sig, p)| format!("{sig}=GPIO{p}"))
            .collect::<Vec<_>>()
            .join(", ");
        let kind = self.kind.to_uppercase();
        if pins.is_empty() {
            return kind;
        }
        format!("{kind} ({pins}){}", self.rate_summary())
    }
}

/// Typed error returned when parsing or validating a board definition TOML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardError {
    /// TOML syntax or schema failure.
    InvalidToml(String),
    /// Unsupported MCU, invalid resource bounds, or GPIO pin conflict.
    Validation(String),
}

impl std::fmt::Display for BoardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidToml(msg) | Self::Validation(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for BoardError {}

impl BoardDefinition {
    /// Validate one explicit board without falling back to an ancestor or a different preset.
    pub fn from_file(path: &Path) -> Result<Self, BoardError> {
        load_board(path.to_path_buf()).map(|(_, board)| board)
    }

    /// Parse a board definition from TOML text.
    pub fn parse(toml_src: &str) -> Result<Self, BoardError> {
        let def: Self = toml::from_str(toml_src)
            .map_err(|err| BoardError::InvalidToml(format!("invalid board TOML: {err}")))?;
        let errors = def.validate();
        if let Some(first) = errors.first() {
            return Err(BoardError::Validation(first.clone()));
        }
        Ok(def)
    }

    /// Validate MCU target, positive resource bounds, and zero physical GPIO pin conflicts.
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if !SUPPORTED_MCUS.contains(&self.board.mcu.as_str()) {
            errors.push(format!(
                "unsupported MCU '{}' in board '{}'; expected one of: {}",
                self.board.mcu,
                self.board.name,
                SUPPORTED_MCUS.join(", ")
            ));
        }
        if self.board.clock_hz == 0 || self.board.ram_bytes == 0 || self.board.flash_bytes == 0 {
            errors.push(format!(
                "board '{}' must specify positive clock_hz, ram_bytes, and flash_bytes",
                self.board.name
            ));
        }
        if self
            .board
            .stack_bytes
            .is_some_and(|s| s == 0 || s >= self.board.ram_bytes)
        {
            errors.push(format!(
                "board '{}' must leave RAM for data after reserving a positive stack_bytes",
                self.board.name
            ));
        }
        let mut owners: BTreeMap<u16, String> = BTreeMap::new();
        for (name, spec) in &self.pins {
            if !matches!(
                spec.mode.as_str(),
                "output"
                    | "input"
                    | "input_pullup"
                    | "input_pulldown"
                    | "analog"
                    | "pwm"
                    | "open_drain"
            ) {
                errors.push(format!("board.{name} has unknown pin mode '{}'", spec.mode));
            }
            if let Some(prev) = owners.insert(spec.pin, format!("board.{name}")) {
                errors.push(format!(
                    "GPIO{} pin conflict on board '{}': claimed by both {} and board.{}",
                    spec.pin, self.board.name, prev, name
                ));
            }
        }
        self.validate_ports(&mut owners, &mut errors);
        self.validate_reserved_pins(&owners, &mut errors);
        self.validate_vendor_sections(&mut errors);
        errors
    }

    fn validate_vendor_sections(&self, errors: &mut Vec<String>) {
        if let Some(mem) = &self.memory {
            let reserved = mem
                .slab_bytes
                .saturating_add(self.board.stack_bytes.unwrap_or(0));
            if mem.slab_bytes == 0 || reserved > self.board.ram_bytes {
                errors.push(format!(
                    "board '{}' [memory].slab_bytes must be positive and fit within ram_bytes alongside stack_bytes",
                    self.board.name
                ));
            }
        }
        for (name, region) in &self.mmio {
            if region.size == 0 || region.base.checked_add(region.size).is_none() {
                errors.push(format!(
                    "board '{}' [mmio.{name}] must have a positive, non-overflowing size",
                    self.board.name
                ));
            }
            if !matches!(region.access.as_str(), "ro" | "wo" | "rw") {
                errors.push(format!(
                    "board '{}' [mmio.{name}] has unknown access mode '{}' (expected ro, wo, or rw)",
                    self.board.name, region.access
                ));
            }
        }
        if let Some(sim) = &self.sim
            && (sim.runner.trim().is_empty() || sim.machine.trim().is_empty())
        {
            errors.push(format!(
                "board '{}' [sim] must specify non-empty runner and machine",
                self.board.name
            ));
        }
    }

    /// Render a concise Markdown hover card for a `board.<member>` pin or port.
    pub fn hover_markdown(&self, member: &str) -> Option<String> {
        if let Some(pin) = self.pins.get(member) {
            let polarity = if pin.active_low {
                "active-low"
            } else {
                "active-high"
            };
            let desc = pin.description.as_deref().unwrap_or("Board GPIO pin.");
            return Some(format!(
                "```prpl\nboard.{member}: Pin (GPIO{}, {}, {polarity})\n```\n\n{desc}\n\nBoard: `{}` (`{}` / `{}`, {} KiB RAM)",
                pin.pin,
                pin.mode,
                self.board.name,
                self.board.mcu,
                self.board.arch,
                self.board.ram_bytes / 1024
            ));
        }
        if let Some(port) = self.ports.get(member) {
            let desc = port
                .description
                .as_deref()
                .unwrap_or("Board peripheral port.");
            return Some(format!(
                "```prpl\nboard.{member}: {}\n```\n\n{desc}\n\nBoard: `{}` (`{}` / `{}`, {} KiB RAM)",
                port.summary(),
                self.board.name,
                self.board.mcu,
                self.board.arch,
                self.board.ram_bytes / 1024
            ));
        }
        None
    }

    /// Discover and load the active board TOML for a source file (`[build] board` in
    /// `pkg.toml`, or a local `board.toml` in the project directory).
    pub fn discover_for_file(source_path: &Path) -> Option<(PathBuf, Self)> {
        Self::resolve_for_file(source_path).ok().flatten()
    }

    /// Resolve the nearest declaration. A broken selection must never choose another target.
    pub fn resolve_for_file(source_path: &Path) -> Result<Option<(PathBuf, Self)>, BoardError> {
        Ok(Self::selection(source_path)?.board)
    }

    /// Retain the package's driver requirements even if the board lives in a parent directory.
    pub fn selection(source_path: &Path) -> Result<BoardSelection, BoardError> {
        let mut selected = BoardSelection::default();
        let absolute = std::path::absolute(source_path).map_err(|e| {
            BoardError::Validation(format!("Cannot resolve {}: {e}", source_path.display()))
        })?;
        let start = if absolute.is_dir() {
            absolute.as_path()
        } else {
            absolute.parent().unwrap_or(&absolute)
        };
        for dir in start.ancestors() {
            let pkg_path = dir.join(prpl_constants::MANIFEST_FILE);
            if declared(&pkg_path)? {
                let raw = read_board_input(&pkg_path)?;
                let manifest = toml::from_str::<crate::manifest::Manifest>(&raw)
                    .map_err(|e| BoardError::InvalidToml(format!("{}: {e}", pkg_path.display())))?;
                for (port, hooks) in manifest.build.drivers {
                    selected.required.entry(port).or_default().extend(hooks);
                }
                if let Some(board_rel) = manifest.build.board {
                    selected.board = Some(load_board(dir.join(board_rel))?);
                    return Ok(selected);
                }
            }
            let local_board = dir.join(prpl_constants::embedded::BOARD_FILE);
            if declared(&local_board)? {
                selected.board = Some(load_board(local_board)?);
                return Ok(selected);
            }
        }
        Ok(selected)
    }
}

fn declared(path: &Path) -> Result<bool, BoardError> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(BoardError::Validation(format!(
            "Cannot inspect {}: {e}",
            path.display()
        ))),
    }
}

fn read_board_input(path: &Path) -> Result<String, BoardError> {
    if !path.is_file() {
        return Err(BoardError::Validation(format!(
            "Expected a file at {}",
            path.display()
        )));
    }
    std::fs::read_to_string(path)
        .map_err(|e| BoardError::Validation(format!("Cannot read {}: {e}", path.display())))
}

fn load_board(path: PathBuf) -> Result<(PathBuf, BoardDefinition), BoardError> {
    let def = BoardDefinition::parse(&read_board_input(&path)?)
        .map_err(|e| BoardError::Validation(format!("{}: {e}", path.display())))?;
    Ok((path, def))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_BOARD: &str = r#"
[board]
name = "esp32c3-devkit"
mcu = "esp32c3"
arch = "riscv32"
clock_hz = 160000000
ram_bytes = 409600
flash_bytes = 4194304

[pins.led]
pin = 8
mode = "output"
active_low = true
description = "Status LED"

[pins.btn]
pin = 9
mode = "input_pullup"

[ports.uart0]
kind = "uart"
tx = 21
rx = 20
baud = 115200

[ports.i2c0]
kind = "i2c"
sda = 4
scl = 5
freq_hz = 400000

[ports.spi0]
kind = "spi"
sck = 6
mosi = 7
miso = 2
cs = 10
"#;

    #[test]
    fn parse_summary_and_hover_cover_pins_and_ports() {
        let def = BoardDefinition::parse(VALID_BOARD).expect("valid board");
        assert!(def.ports["uart0"].summary().contains("115200 baud"));
        assert!(def.ports["i2c0"].summary().contains("400000 Hz"));
        assert!(def.ports["spi0"].summary().contains("sck=GPIO6"));
        assert!(
            def.hover_markdown("led")
                .expect("led")
                .contains("active-low")
        );
        assert!(
            def.hover_markdown("btn")
                .expect("btn")
                .contains("active-high")
        );
        assert!(def.hover_markdown("uart0").expect("uart0").contains("UART"));
        assert!(def.hover_markdown("missing").is_none());
    }

    #[test]
    fn parse_rejects_invalid_toml_mcu_bounds_and_pin_conflicts() {
        let err = BoardDefinition::parse("not = [valid").unwrap_err();
        assert!(err.to_string().contains("invalid board TOML"));

        let bad_mcu = VALID_BOARD.replace("esp32c3", "unknown-mcu");
        assert!(
            BoardDefinition::parse(&bad_mcu)
                .unwrap_err()
                .to_string()
                .contains("unsupported MCU")
        );

        let zero_ram = VALID_BOARD.replace("ram_bytes = 409600", "ram_bytes = 0");
        assert!(
            BoardDefinition::parse(&zero_ram)
                .unwrap_err()
                .to_string()
                .contains("positive")
        );

        let pin_dup = VALID_BOARD.replace("pin = 9", "pin = 8");
        assert!(
            BoardDefinition::parse(&pin_dup)
                .unwrap_err()
                .to_string()
                .contains("pin conflict")
        );

        let port_dup = VALID_BOARD.replace("tx = 21", "tx = 8");
        assert!(
            BoardDefinition::parse(&port_dup)
                .unwrap_err()
                .to_string()
                .contains("pin conflict")
        );
    }

    #[test]
    fn discover_for_file_finds_pkg_manifest_and_local_board() {
        let dir = tempfile::tempdir().expect("tempdir");
        let tmp = dir.path();
        std::fs::create_dir_all(tmp.join("sub/nested")).expect("mkdir");
        std::fs::write(tmp.join("board.toml"), VALID_BOARD).expect("write board");
        let (_, found_local) =
            BoardDefinition::discover_for_file(&tmp.join("sub/nested/main.prpl")).expect("local");
        assert_eq!(found_local.board.name, "esp32c3-devkit");

        std::fs::write(
            tmp.join("sub/pkg.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[build]\nboard = \"../board.toml\"\n",
        )
        .expect("write pkg");
        let (_, found_pkg) =
            BoardDefinition::discover_for_file(&tmp.join("sub")).expect("from dir pkg");
        assert_eq!(found_pkg.board.mcu, "esp32c3");
    }
}
