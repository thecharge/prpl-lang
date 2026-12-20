//! External selectable MCU board definitions (`boards/*.toml` or `board.toml`).
//!
//! Silicon support (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`,
//! `ch32v307`) is built into the compiler; physical pinouts and named ports (`led`,
//! `button`, `uart0`, `i2c0`, `spi0`, `pwm0`, `adc0`) live in external TOML files
//! selected via `[build] board = "..."` in `pkg.toml` or a local `board.toml`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Built-in freestanding MCU silicon targets supported by PRPL.
pub const SUPPORTED_MCUS: &[&str] = &[
    "esp32c3", "esp32c6", "stm32f4", "stm32h7", "rp2040", "ch32v003", "ch32v307",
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
    /// Peripheral kind (`"uart"`, `"i2c"`, `"spi"`, `"pwm"`, `"adc"`).
    pub kind: String,
    /// UART TX pin.
    #[serde(default)]
    pub tx: Option<u16>,
    /// UART RX pin.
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
        let rate = match (self.baud, self.freq_hz) {
            (Some(b), _) => format!(" @ {b} baud"),
            (_, Some(f)) => format!(" @ {f} Hz"),
            _ => String::new(),
        };
        format!("{} ({pins}){rate}", self.kind.to_uppercase())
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
        let mut owners: BTreeMap<u16, String> = BTreeMap::new();
        for (name, spec) in &self.pins {
            if let Some(prev) = owners.insert(spec.pin, format!("board.{name}")) {
                errors.push(format!(
                    "GPIO{} pin conflict on board '{}': claimed by both {} and board.{}",
                    spec.pin, self.board.name, prev, name
                ));
            }
        }
        for (port_name, port) in &self.ports {
            for (sig, pin) in port.signal_pins() {
                let owner = format!("board.{port_name}.{sig}");
                if let Some(prev) = owners.insert(pin, owner.clone()) {
                    errors.push(format!(
                        "GPIO{} pin conflict on board '{}': claimed by both {} and {}",
                        pin, self.board.name, prev, owner
                    ));
                }
            }
        }
        errors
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
        let start = if source_path.is_dir() {
            source_path
        } else {
            source_path.parent()?
        };
        for dir in start.ancestors() {
            let pkg_path = dir.join(prpl_constants::MANIFEST_FILE);
            if pkg_path.is_file()
                && let Ok(raw) = std::fs::read_to_string(&pkg_path)
                && let Ok(manifest) = toml::from_str::<crate::manifest::Manifest>(&raw)
                && let Some(board_rel) = manifest.build.board
            {
                let board_path = dir.join(board_rel);
                if let Ok(board_raw) = std::fs::read_to_string(&board_path)
                    && let Ok(def) = Self::parse(&board_raw)
                {
                    return Some((board_path, def));
                }
            }
            let local_board = dir.join("board.toml");
            if local_board.is_file()
                && let Ok(board_raw) = std::fs::read_to_string(&local_board)
                && let Ok(def) = Self::parse(&board_raw)
            {
                return Some((local_board, def));
            }
        }
        None
    }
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
        let tmp = std::env::temp_dir().join(format!("prpl_board_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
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
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
