//! Controller declarations describe silicon classes, not electrical routing or driver readiness.
use super::{BTreeMap, BoardDefinition, PortSpec};
use prpl_diag::native;

struct PortRule {
    kind: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
}

const fn port(
    kind: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
) -> PortRule {
    PortRule {
        kind,
        required,
        optional,
    }
}

const PORT_RULES: &[PortRule] = &[
    port("uart", &["tx", "rx"], &["baud"]),
    port("rs485", &["tx", "rx", "de", "baud"], &[]),
    port("i2c", &["sda", "scl"], &["freq_hz"]),
    port("spi", &["sck", "mosi", "miso"], &["cs", "freq_hz"]),
    port("adc", &["pin"], &[]),
    port("dac", &["pin"], &[]),
    port("pwm", &["pin", "freq_hz"], &[]),
    port("can", &["tx", "rx", "bitrate"], &[]),
    port("can_fd", &["tx", "rx", "bitrate", "data_bitrate"], &[]),
    port("usb_serial_jtag", &[], &[]),
    port("usb_device", &[], &[]),
    port("usb_host", &[], &[]),
];

fn serial_usb_pins(mcu: &str) -> Option<[u16; 2]> {
    match mcu {
        "esp32c3" => Some([18, 19]),
        "esp32c6" | "esp32c61" => Some([12, 13]),
        _ => None,
    }
}

/// None means the schema accepts a declaration without a silicon-specific check.
fn silicon(mcu: &str, kind: &str) -> Option<bool> {
    Some(match kind {
        "can" => matches!(
            mcu,
            "esp32c3" | "esp32c6" | "stm32f4" | "stm32h7" | "ch32v307"
        ),
        "can_fd" => mcu == "stm32h7",
        "usb_serial_jtag" => serial_usb_pins(mcu).is_some(),
        "usb_host" | "usb_device" => matches!(
            mcu,
            "rp2040" | "rp2350" | "nrf52840" | "stm32f4" | "stm32h7" | "ch32v307"
        ),
        "dac" => matches!(mcu, "stm32f4" | "stm32h7" | "ch32v307"),
        _ => return None,
    })
}

impl PortSpec {
    pub(super) fn rate_summary(&self) -> String {
        match (self.bitrate, self.data_bitrate, self.baud, self.freq_hz) {
            (Some(b), Some(d), ..) => format!(" @ {b} bit/s, data {d} bit/s"),
            (Some(b), ..) => format!(" @ {b} bit/s"),
            (_, _, Some(b), _) => format!(" @ {b} baud"),
            (_, _, _, Some(f)) => format!(" @ {f} Hz"),
            _ => String::new(),
        }
    }

    fn validate_fields(&self, mcu: &str) -> Result<(), String> {
        let kind = self.kind.as_str();
        let Some(rule) = PORT_RULES.iter().find(|r| r.kind == kind) else {
            return Err(native::unknown_port(kind));
        };
        if silicon(mcu, kind) == Some(false) {
            return Err(native::unsupported_port(mcu, kind));
        }
        let mut fields: Vec<_> = self.signal_pins().iter().map(|(name, _)| *name).collect();
        for (key, value) in [
            ("baud", self.baud),
            ("freq_hz", self.freq_hz),
            ("bitrate", self.bitrate),
            ("data_bitrate", self.data_bitrate),
        ] {
            if let Some(rate) = value {
                if rate == 0 {
                    return Err(native::invalid_port_rate(key));
                }
                fields.push(key);
            }
        }
        for field in &fields {
            if !rule.required.contains(field) && !rule.optional.contains(field) {
                return Err(native::unexpected_port_field(kind, field));
            }
        }
        for field in rule.required {
            if !fields.contains(field) {
                return Err(native::missing_port_field(kind, field));
            }
        }
        Ok(())
    }
}

impl BoardDefinition {
    /// The console profile cannot repurpose boot straps or the module's SPI memory bus.
    /// GPIO14 is SPICS1 on the WROOM-1 N8R2. Other variants may lack PSRAM.
    pub(super) fn validate_reserved_pins(
        &self,
        owners: &BTreeMap<u16, String>,
        errors: &mut Vec<String>,
    ) {
        let n8r2 = self.board.name == "esp32c61-devkitc-1-v2-n8r2";
        if self.board.mcu != "esp32c61" {
            if n8r2 {
                errors.push(native::wrong_module_target(&self.board.name, "esp32c61"));
            }
            return;
        }
        for (&pin, owner) in owners {
            let reason = match pin {
                7..=9 => native::strapping_pin(owner, pin),
                15..=21 => native::memory_pin(owner, pin),
                14 if n8r2 => native::memory_pin(owner, pin),
                _ => continue,
            };
            errors.push(reason);
        }
    }

    /// Compiler knowledge only. An accepted port proves neither physical wiring nor a driver.
    pub fn controller_matrix(&self) -> BTreeMap<&'static str, Option<bool>> {
        PORT_RULES
            .iter()
            .map(|r| (r.kind, silicon(&self.board.mcu, r.kind)))
            .collect()
    }

    /// Include fixed silicon pins as well as signals explicitly assigned by the board.
    pub fn port_signals(&self, port: &PortSpec) -> Vec<(&'static str, u16)> {
        let mut pins = port.signal_pins();
        if port.kind == "usb_serial_jtag"
            && let Some([dm, dp]) = serial_usb_pins(&self.board.mcu)
        {
            pins.extend([("dm", dm), ("dp", dp)]);
        }
        pins
    }

    fn check_usb_owners(&self, errors: &mut Vec<String>) {
        let mcu = self.board.mcu.as_str();
        if mcu != "rp2040" {
            return;
        }
        let mut usb = self
            .ports
            .iter()
            .filter(|(_, port)| matches!(port.kind.as_str(), "usb_host" | "usb_device"));
        if let Some((first, _)) = usb.next() {
            for (other, _) in usb {
                errors.push(native::usb_conflict(mcu, first, other));
            }
        }
    }

    pub(super) fn validate_ports(
        &self,
        owners: &mut BTreeMap<u16, String>,
        errors: &mut Vec<String>,
    ) {
        let mcu = self.board.mcu.as_str();
        let arch = match mcu {
            "rp2040" | "rp2350" | "nrf52840" | "stm32f4" | "stm32h7" => "arm-cortex-m",
            _ => "riscv32",
        };
        if self.board.arch != arch {
            errors.push(format!("{mcu} needs board architecture {arch}"));
        }
        self.check_usb_owners(errors);
        for (port, object) in &self.drivers {
            if !self.ports.contains_key(port) || object.as_os_str().is_empty() {
                errors.push(native::invalid_driver_port(port));
            }
        }
        for (name, port) in &self.ports {
            if self.pins.contains_key(name) {
                errors.push(format!("board.{name} names both a pin and a port"));
            }
            if let Err(reason) = port.validate_fields(mcu) {
                errors.push(format!("board.{name}: {reason}"));
            }
            for (sig, pin) in self.port_signals(port) {
                let owner = format!("board.{name}.{sig}");
                if let Some(prev) = owners.insert(pin, owner.clone()) {
                    errors.push(format!(
                        "GPIO{pin} pin conflict on board '{}': claimed by both {prev} and {owner}",
                        self.board.name
                    ));
                }
            }
        }
    }
}
