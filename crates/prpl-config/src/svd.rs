//! CMSIS-SVD XML importer for declarative `boards/<vendor>/<chip>.toml` files (`Task 19.5`).
//!
//! Parses vendor CMSIS-SVD XML snippets, computes deterministic SHA-256 provenance,
//! extracts peripheral MMIO base addresses, and emits a validated `BoardDefinition` TOML.

use crate::board::{BoardDefinition, BoardError, BoardMeta, PortSpec};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// One MMIO peripheral extracted from a CMSIS-SVD `<peripheral>` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvdPeripheral {
    /// Peripheral identifier (e.g. `"USART2"`, `"UART0"`, `"I2C1"`, `"SPI1"`).
    pub name: String,
    /// Base MMIO address in 32-bit physical address space.
    pub base_address: u64,
    /// Address block size in bytes (defaults to `0x400` when omitted).
    pub size: u64,
}

/// Output of importing a CMSIS-SVD XML document into a PRPL board definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvdImportResult {
    /// SVD `<device><name>` value.
    pub device_name: String,
    /// Lowercase hex SHA-256 digest of the raw SVD XML input.
    pub svd_sha256: String,
    /// Extracted MMIO peripherals sorted in document order.
    pub peripherals: Vec<SvdPeripheral>,
    /// Validated PRPL board definition.
    pub board: BoardDefinition,
    /// Rendered `boards/*.toml` with provenance and MMIO comments.
    pub toml: String,
}

/// Parse a CMSIS-SVD XML snippet and emit a validated `boards/*.toml` with SHA-256 provenance.
pub fn import_svd_xml(xml: &str) -> Result<SvdImportResult, BoardError> {
    let trimmed = xml.trim();
    if !trimmed.contains("<device") || !trimmed.contains("</device>") {
        return Err(BoardError::Validation(
            "invalid CMSIS-SVD XML: missing <device> root element".to_owned(),
        ));
    }
    let device_name = extract_tag(trimmed, "name")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            BoardError::Validation("invalid CMSIS-SVD XML: missing <name> element".to_owned())
        })?;
    let cpu_block = extract_tag(trimmed, "cpu").unwrap_or_default();
    let cpu_name = extract_tag(&cpu_block, "name").unwrap_or_default();
    let svd_sha256 = sha256_hex(xml.as_bytes());
    let peripherals = parse_peripherals(trimmed)?;

    let (mcu, arch, default_clock, ram_bytes, flash_bytes, stack_bytes) =
        infer_silicon(&device_name, &cpu_name);
    let clock_hz = extract_tag(&cpu_block, "clock")
        .and_then(|s| parse_u64_num(&s))
        .filter(|&v| v > 0)
        .unwrap_or(default_clock);

    let board_name = sanitize_board_name(&device_name);
    let ports = synthesize_ports(&peripherals);
    let board = BoardDefinition {
        board: BoardMeta {
            name: board_name,
            mcu: mcu.to_owned(),
            arch: arch.to_owned(),
            clock_hz,
            ram_bytes,
            flash_bytes,
            stack_bytes: Some(stack_bytes),
        },
        pins: BTreeMap::new(),
        ports,
        drivers: BTreeMap::new(),
        memory: None,
        mmio: BTreeMap::new(),
        sim: None,
    };
    let errors = board.validate();
    if let Some(first) = errors.first() {
        return Err(BoardError::Validation(first.clone()));
    }
    let toml = render_board_toml(&device_name, &svd_sha256, &peripherals, &board)?;
    // Verify the emitted TOML parses and validates identically.
    let _ = BoardDefinition::parse(&toml)?;
    Ok(SvdImportResult {
        device_name,
        svd_sha256,
        peripherals,
        board,
        toml,
    })
}

fn parse_peripherals(xml: &str) -> Result<Vec<SvdPeripheral>, BoardError> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<peripheral") {
        let after_open = &rest[start..];
        let Some(tag_end) = after_open.find('>') else {
            return Err(BoardError::Validation(
                "malformed <peripheral> tag in SVD XML".to_owned(),
            ));
        };
        let body_start = &after_open[tag_end + 1..];
        let Some(close) = body_start.find("</peripheral>") else {
            return Err(BoardError::Validation(
                "unclosed <peripheral> tag in SVD XML".to_owned(),
            ));
        };
        let block = &body_start[..close];
        if let (Some(name), Some(base_str)) = (
            extract_tag(block, "name"),
            extract_tag(block, "baseAddress"),
        ) && let Some(base_address) = parse_u64_num(&base_str)
        {
            if base_address == 0 || base_address % 4 != 0 {
                return Err(BoardError::Validation(format!(
                    "SVD peripheral '{name}' has unaligned baseAddress 0x{base_address:x}"
                )));
            }
            let size = extract_tag(block, "size")
                .and_then(|s| parse_u64_num(&s))
                .filter(|&v| v > 0)
                .unwrap_or(0x400);
            out.push(SvdPeripheral {
                name,
                base_address,
                size,
            });
        }
        rest = &body_start[close + "</peripheral>".len()..];
    }
    Ok(out)
}

fn infer_silicon(
    device_name: &str,
    cpu_name: &str,
) -> (&'static str, &'static str, u64, u64, u64, u64) {
    let dev = device_name.to_ascii_lowercase();
    let cpu = cpu_name.to_ascii_lowercase();
    if dev.contains("rp2350") {
        (
            "rp2350",
            "arm-cortex-m",
            150_000_000,
            532_480,
            4_194_304,
            8192,
        )
    } else if dev.contains("rp2040") || cpu.contains("cm0") {
        (
            "rp2040",
            "arm-cortex-m",
            133_000_000,
            270_336,
            2_097_152,
            4096,
        )
    } else if dev.contains("nrf52") {
        (
            "nrf52840",
            "arm-cortex-m",
            64_000_000,
            262_144,
            1_048_576,
            4096,
        )
    } else if dev.contains("stm32h7") || cpu.contains("cm7") {
        (
            "stm32h7",
            "arm-cortex-m",
            480_000_000,
            1_048_576,
            2_097_152,
            8192,
        )
    } else if dev.contains("ch32v003") {
        ("ch32v003", "riscv32", 48_000_000, 2_048, 16_384, 768)
    } else if dev.contains("esp32c6") || dev.contains("esp32-c6") {
        ("esp32c6", "riscv32", 160_000_000, 524_288, 8_388_608, 4096)
    } else if dev.contains("esp32c3") || dev.contains("esp32-c3") || cpu.contains("rv32") {
        ("esp32c3", "riscv32", 160_000_000, 409_600, 4_194_304, 4096)
    } else {
        (
            "stm32f4",
            "arm-cortex-m",
            168_000_000,
            131_072,
            524_288,
            4096,
        )
    }
}

fn base_port_spec(kind: &str, p: &SvdPeripheral) -> PortSpec {
    PortSpec {
        kind: kind.to_owned(),
        pin: None,
        de: None,
        bitrate: None,
        data_bitrate: None,
        tx: None,
        rx: None,
        baud: None,
        sda: None,
        scl: None,
        sck: None,
        mosi: None,
        miso: None,
        cs: None,
        freq_hz: None,
        description: Some(format!(
            "Imported from SVD {} @ 0x{:08x}",
            p.name, p.base_address
        )),
    }
}

fn synthesize_ports(peripherals: &[SvdPeripheral]) -> BTreeMap<String, PortSpec> {
    let mut ports = BTreeMap::new();
    let mut next_pin: u16 = 0;
    for p in peripherals {
        let upper = p.name.to_ascii_uppercase();
        if (upper.starts_with("UART") || upper.starts_with("USART")) && !ports.contains_key("uart0")
        {
            let mut spec = base_port_spec("uart", p);
            spec.tx = Some(next_pin);
            spec.rx = Some(next_pin + 1);
            spec.baud = Some(115_200);
            ports.insert("uart0".to_owned(), spec);
            next_pin += 2;
        } else if upper.starts_with("I2C") && !ports.contains_key("i2c0") {
            let mut spec = base_port_spec("i2c", p);
            spec.sda = Some(next_pin);
            spec.scl = Some(next_pin + 1);
            spec.freq_hz = Some(400_000);
            ports.insert("i2c0".to_owned(), spec);
            next_pin += 2;
        } else if upper.starts_with("SPI") && !ports.contains_key("spi0") {
            let mut spec = base_port_spec("spi", p);
            spec.sck = Some(next_pin);
            spec.mosi = Some(next_pin + 1);
            spec.miso = Some(next_pin + 2);
            spec.cs = Some(next_pin + 3);
            spec.freq_hz = Some(10_000_000);
            ports.insert("spi0".to_owned(), spec);
            next_pin += 4;
        }
    }
    ports
}

fn render_board_toml(
    device_name: &str,
    svd_sha256: &str,
    peripherals: &[SvdPeripheral],
    board: &BoardDefinition,
) -> Result<String, BoardError> {
    let mut out = String::new();
    let _ = writeln!(out, "# Generated by prpl board import-svd");
    let _ = writeln!(out, "# svd_device = \"{device_name}\"");
    let _ = writeln!(out, "# svd_sha256 = \"{svd_sha256}\"");
    for p in peripherals {
        let _ = writeln!(
            out,
            "# mmio_peripheral = \"{} @ 0x{:08x} (size 0x{:x})\"",
            p.name, p.base_address, p.size
        );
    }
    out.push('\n');
    let body = toml::to_string_pretty(board)
        .map_err(|e| BoardError::Validation(format!("failed to serialize board TOML: {e}")))?;
    out.push_str(&body);
    Ok(out)
}

fn sanitize_board_name(device_name: &str) -> String {
    let mut out = String::new();
    for ch in device_name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "imported-board".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn extract_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    Some(xml[start..start + end].trim().to_owned())
}

fn parse_u64_num(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u64>().ok()
    }
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const SHA256_H0: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (zero extra crate dependencies).
#[allow(clippy::many_single_char_names)]
fn sha256_hex(data: &[u8]) -> String {
    let mut h = SHA256_H0;
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        let _ = write!(out, "{word:08x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_STM32_SVD: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<device>
  <name>STM32F446</name>
  <cpu>
    <name>CM4</name>
    <clock>180000000</clock>
  </cpu>
  <peripherals>
    <peripheral>
      <name>USART2</name>
      <baseAddress>0x40004400</baseAddress>
      <addressBlock><size>0x400</size></addressBlock>
    </peripheral>
    <peripheral>
      <name>I2C1</name>
      <baseAddress>0x40005400</baseAddress>
      <addressBlock><size>0x400</size></addressBlock>
    </peripheral>
    <peripheral>
      <name>SPI1</name>
      <baseAddress>0x40013000</baseAddress>
      <addressBlock><size>0x400</size></addressBlock>
    </peripheral>
  </peripherals>
</device>"#;

    #[test]
    fn imports_cmsis_svd_to_valid_board_toml_with_sha256_provenance() {
        let res = import_svd_xml(SAMPLE_STM32_SVD).expect("import svd");
        assert_eq!(res.device_name, "STM32F446");
        assert_eq!(res.svd_sha256.len(), 64);
        assert_eq!(res.board.board.mcu, "stm32f4");
        assert_eq!(res.board.board.arch, "arm-cortex-m");
        assert_eq!(res.board.board.clock_hz, 180_000_000);
        assert_eq!(res.peripherals.len(), 3);
        assert!(
            res.toml
                .contains(&format!("# svd_sha256 = \"{}\"", res.svd_sha256))
        );
        assert!(res.toml.contains("USART2 @ 0x40004400"));
        let reparsed = BoardDefinition::parse(&res.toml).expect("roundtrip board toml");
        assert_eq!(reparsed, res.board);
    }

    #[test]
    fn rejects_invalid_svd_and_unaligned_base_addresses() {
        assert!(import_svd_xml("<notdevice/>").is_err());
        let unaligned = SAMPLE_STM32_SVD.replace("0x40004400", "0x40004402");
        let err = import_svd_xml(&unaligned).unwrap_err();
        assert!(err.to_string().contains("unaligned"));
    }

    #[test]
    fn sha256_matches_nist_empty_and_abc_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
