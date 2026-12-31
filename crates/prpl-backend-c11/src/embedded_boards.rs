//! Pluggable external `boards/<vendor>/<board>.toml` manifest loader (`Task 9.2`).
//!
//! Supports both legacy `boards/<board>.toml` files and vendor-namespaced
//! `boards/<vendor>/<board>.toml` manifests with ISA, Flash/RAM origins, slab/stack caps,
//! `[mmio.*]` peripheral windows, deterministic GNU `ld` linker script emission, and
//! `chip-assurance.json` certificate generation.

use crate::embedded::{
    EmbeddedArch, EmbeddedBuildReport, compile_embedded_object_with_extern_budgets,
};
use prpl_pir::PirModule;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// One memory-mapped I/O peripheral window declared under `[mmio.<name>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MmioWindow {
    /// Peripheral window name (e.g. `gpioa`, `usart2`).
    pub name: String,
    /// Physical base address (must be 4-byte aligned).
    pub base: u64,
    /// Window size in bytes (must be non-zero and 4-byte aligned).
    pub size: u64,
    /// Access policy (`rw`, `ro`, `wo`).
    pub access: String,
}

/// Optional `$0` open-source simulation runner metadata declared under `[sim]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimRunnerSpec {
    /// Runner kind (`qemu`, `renode`, `none`).
    pub runner: String,
    /// Machine preset name passed to QEMU/Renode.
    pub machine: String,
}

/// Parsed pluggable board manifest loaded from `boards/<vendor>/<board>.toml` or `boards/<board>.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardManifest {
    /// Canonical board name (e.g. `st-stm32f4-nucleo`).
    pub name: String,
    /// MCU identifier (e.g. `stm32f4`, `esp32c6`, `rp2040`, `ch32v003`).
    pub mcu: String,
    /// Architecture family label (`arm-cortex-m`, `riscv32`, etc.).
    pub arch_label: String,
    /// Resolved bare-metal compilation architecture.
    pub arch: EmbeddedArch,
    /// Core clock frequency in Hz.
    pub clock_hz: u64,
    /// Flash origin address (defaulted per architecture when omitted).
    pub flash_origin: u64,
    /// Flash capacity in bytes.
    pub flash_bytes: u64,
    /// SRAM origin address (defaulted per architecture when omitted).
    pub ram_origin: u64,
    /// SRAM capacity in bytes.
    pub ram_bytes: u64,
    /// Static `fixed_slab` cap in bytes (defaulted safely within `ram_bytes - stack_bytes`).
    pub slab_bytes: usize,
    /// Worst-case stack reservation cap in bytes.
    pub stack_bytes: usize,
    /// Declared `[mmio.*]` peripheral windows ordered deterministically by name.
    pub mmio: BTreeMap<String, MmioWindow>,
    /// Optional simulation runner (`qemu` / `renode`).
    pub sim: Option<SimRunnerSpec>,
}

enum BoardErr {
    EmptySelector,
    NotFound(String, PathBuf),
    MissingSection(PathBuf),
    UnsupportedArch(String, String, PathBuf),
    SizeOverflow,
    MissingKey(String, PathBuf),
    InvalidInt(String, String),
    MissingMmioField(String, &'static str),
    ZeroMemory(String),
    RamExceeded(String, usize, usize, u64),
    UnalignedMmio(String, String),
    InvalidMmioAccess(String, String, String),
}

impl BoardErr {
    fn into_string(self) -> String {
        match self {
            Self::EmptySelector => "board selector must not be empty".to_owned(),
            Self::NotFound(sel, dir) => {
                format!("board manifest '{sel}' not found under '{}'", dir.display())
            }
            Self::MissingSection(p) => format!("missing [board] section in '{}'", p.display()),
            Self::UnsupportedArch(m, a, p) => {
                format!("unsupported MCU/arch '{m}'/'{a}' in '{}'", p.display())
            }
            Self::SizeOverflow => "board memory budget overflow".to_owned(),
            Self::MissingKey(k, p) => format!("missing required key '{k}' in '{}'", p.display()),
            Self::InvalidInt(raw, k) => format!("invalid integer '{raw}' for key '{k}'"),
            Self::MissingMmioField(n, f) => format!("missing '{f}' in [mmio.{n}]"),
            Self::ZeroMemory(n) => format!("board '{n}' must declare non-zero ram/flash"),
            Self::RamExceeded(n, st, sl, ram) => {
                format!("board '{n}' stack ({st}) + slab ({sl}) exceeds ram_bytes ({ram})")
            }
            Self::UnalignedMmio(n, w) => {
                format!("board '{n}' [mmio.{w}] base/size must be non-zero and 4-byte aligned")
            }
            Self::InvalidMmioAccess(n, w, acc) => {
                format!("board '{n}' [mmio.{w}] invalid access '{acc}'")
            }
        }
    }
}

/// Resolve a `--board` selector (`<vendor>/<board>`, `<board>`, or explicit `.toml` path)
/// against `boards_dir`, preserving 100% compatibility with existing `boards/*.toml` files.
pub fn resolve_board_manifest_path(boards_dir: &Path, selector: &str) -> Result<PathBuf, String> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        return Err(BoardErr::EmptySelector.into_string());
    }
    let direct = PathBuf::from(trimmed);
    if direct.is_file() {
        return Ok(direct);
    }
    let with_ext = if Path::new(trimmed)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
    {
        trimmed.to_owned()
    } else {
        format!("{trimmed}.toml")
    };
    let candidate = boards_dir.join(&with_ext);
    if candidate.is_file() {
        return Ok(candidate);
    }
    if !trimmed.contains('/')
        && !trimmed.contains('\\')
        && let Ok(entries) = fs::read_dir(boards_dir)
    {
        let mut matches: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let nested = p.join(&with_ext);
                if nested.is_file() {
                    matches.push(nested);
                }
            }
        }
        matches.sort();
        if let Some(found) = matches.into_iter().next() {
            return Ok(found);
        }
    }
    Err(BoardErr::NotFound(selector.to_owned(), boards_dir.to_path_buf()).into_string())
}

/// Load and validate a pluggable `boards/<vendor>/<board>.toml` (or legacy `boards/<board>.toml`) file.
pub fn load_board_manifest(path: &Path) -> Result<BoardManifest, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_board_manifest_toml(&text, path)
}

/// Parse and validate a board manifest TOML document.
pub fn parse_board_manifest_toml(text: &str, source: &Path) -> Result<BoardManifest, String> {
    let sections = parse_sections(text);
    let Some(board) = sections.get("board") else {
        return Err(BoardErr::MissingSection(source.to_path_buf()).into_string());
    };
    let name = req_str(board, "name", source)?;
    let mcu = req_str(board, "mcu", source)?;
    let arch_label = req_str(board, "arch", source)?;
    let Some(arch) =
        EmbeddedArch::from_mcu_name(&mcu).or_else(|| EmbeddedArch::from_mcu_name(&arch_label))
    else {
        return Err(BoardErr::UnsupportedArch(mcu, arch_label, source.to_path_buf()).into_string());
    };

    let clock_hz = opt_u64(board, "clock_hz")?.unwrap_or(0);
    let ram_bytes = req_u64(board, "ram_bytes", source)?;
    let flash_bytes = req_u64(board, "flash_bytes", source)?;
    let stack_raw = opt_u64(board, "stack_bytes")?.unwrap_or(arch.default_stack_bytes() as u64);
    let Ok(stack_bytes) = usize::try_from(stack_raw) else {
        return Err(BoardErr::SizeOverflow.into_string());
    };

    let mem = sections.get("memory");
    let (def_flash, def_ram) = default_origins(arch);
    let flash_origin = mem
        .and_then(|m| opt_u64(m, "flash_origin").ok().flatten())
        .unwrap_or(def_flash);
    let ram_origin = mem
        .and_then(|m| opt_u64(m, "ram_origin").ok().flatten())
        .unwrap_or(def_ram);
    let slab_opt = opt_u64(board, "slab_bytes")?
        .or_else(|| mem.and_then(|m| opt_u64(m, "slab_bytes").ok().flatten()));
    let slab_bytes = resolve_slab_cap(arch, ram_bytes, stack_bytes, slab_opt)?;

    let mmio = parse_mmio_windows(&sections)?;
    let sim = parse_sim_spec(&sections);

    validate_board_limits(
        &name,
        ram_bytes,
        flash_bytes,
        stack_bytes,
        slab_bytes,
        &mmio,
    )?;
    Ok(BoardManifest {
        name,
        mcu,
        arch_label,
        arch,
        clock_hz,
        flash_origin,
        flash_bytes,
        ram_origin,
        ram_bytes,
        slab_bytes,
        stack_bytes,
        mmio,
        sim,
    })
}

fn default_origins(arch: EmbeddedArch) -> (u64, u64) {
    match arch {
        EmbeddedArch::ArmCortexM0Plus | EmbeddedArch::ArmCortexM4 | EmbeddedArch::ArmCortexM7 => {
            (0x0800_0000, 0x2000_0000)
        }
        EmbeddedArch::Riscv32Ec | EmbeddedArch::Riscv32Imc | EmbeddedArch::Riscv32Imac => {
            (0x4200_0000, 0x4080_0000)
        }
    }
}

fn resolve_slab_cap(
    arch: EmbeddedArch,
    ram_bytes: u64,
    stack_bytes: usize,
    explicit: Option<u64>,
) -> Result<usize, String> {
    if let Some(val) = explicit {
        return usize::try_from(val).map_err(|_| BoardErr::SizeOverflow.into_string());
    }
    let avail = usize::try_from(ram_bytes)
        .unwrap_or(usize::MAX)
        .saturating_sub(stack_bytes);
    Ok(arch.default_slab_bytes().min(avail).max(512))
}

fn parse_mmio_windows(
    sections: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<BTreeMap<String, MmioWindow>, String> {
    let mut out = BTreeMap::new();
    for (sec, kv) in sections {
        let Some(name) = sec.strip_prefix("mmio.") else {
            continue;
        };
        let Some(base) = opt_u64(kv, "base")? else {
            return Err(BoardErr::MissingMmioField(name.to_owned(), "base").into_string());
        };
        let Some(size) = opt_u64(kv, "size")? else {
            return Err(BoardErr::MissingMmioField(name.to_owned(), "size").into_string());
        };
        let access = kv.get("access").cloned().unwrap_or_else(|| "rw".to_owned());
        out.insert(
            name.to_owned(),
            MmioWindow {
                name: name.to_owned(),
                base,
                size,
                access,
            },
        );
    }
    Ok(out)
}

fn parse_sim_spec(sections: &BTreeMap<String, BTreeMap<String, String>>) -> Option<SimRunnerSpec> {
    let sim = sections.get("sim")?;
    Some(SimRunnerSpec {
        runner: sim
            .get("runner")
            .cloned()
            .unwrap_or_else(|| "none".to_owned()),
        machine: sim.get("machine").cloned().unwrap_or_default(),
    })
}

fn validate_board_limits(
    name: &str,
    ram_bytes: u64,
    flash_bytes: u64,
    stack_bytes: usize,
    slab_bytes: usize,
    mmio: &BTreeMap<String, MmioWindow>,
) -> Result<(), String> {
    if ram_bytes == 0 || flash_bytes == 0 {
        return Err(BoardErr::ZeroMemory(name.to_owned()).into_string());
    }
    if (stack_bytes as u64).saturating_add(slab_bytes as u64) > ram_bytes {
        return Err(
            BoardErr::RamExceeded(name.to_owned(), stack_bytes, slab_bytes, ram_bytes)
                .into_string(),
        );
    }
    for win in mmio.values() {
        if win.size == 0 || (win.base & 0x3) != 0 || (win.size & 0x3) != 0 {
            return Err(BoardErr::UnalignedMmio(name.to_owned(), win.name.clone()).into_string());
        }
        if !matches!(win.access.as_str(), "rw" | "ro" | "wo") {
            return Err(BoardErr::InvalidMmioAccess(
                name.to_owned(),
                win.name.clone(),
                win.access.clone(),
            )
            .into_string());
        }
    }
    Ok(())
}

/// Generate a deterministic GNU `ld` linker script from a validated [`BoardManifest`].
#[must_use]
pub fn generate_linker_script(board: &BoardManifest) -> String {
    let mut out = String::with_capacity(512);
    let _ = writeln!(
        out,
        "/* Auto-generated PRPL linker script for board: {} */",
        board.name
    );
    let _ = writeln!(out, "/* MCU: {} | Arch: {} */", board.mcu, board.arch_label);
    out.push_str("MEMORY\n{\n");
    let _ = writeln!(
        out,
        "  FLASH (rx)  : ORIGIN = 0x{:08X}, LENGTH = {} /* {} bytes */",
        board.flash_origin, board.flash_bytes, board.flash_bytes
    );
    let _ = writeln!(
        out,
        "  RAM   (rwx) : ORIGIN = 0x{:08X}, LENGTH = {} /* {} bytes */",
        board.ram_origin, board.ram_bytes, board.ram_bytes
    );
    out.push_str("}\n\n");
    let _ = writeln!(out, "_prpl_stack_budget = {};", board.stack_bytes);
    let _ = writeln!(out, "_prpl_slab_bytes   = {};", board.slab_bytes);
    for win in board.mmio.values() {
        let sym = win.name.to_ascii_uppercase().replace(['-', '.'], "_");
        let _ = writeln!(out, "_prpl_mmio_{sym}_base = 0x{:08X};", win.base);
        let _ = writeln!(out, "_prpl_mmio_{sym}_size = 0x{:X};", win.size);
    }
    out.push_str(
        "\nSECTIONS\n{\n\
         \x20 .text : { *(.text*) *(.rodata*) } > FLASH\n\
         \x20 .data : { *(.data*) } > RAM AT > FLASH\n\
         \x20 .bss  : { *(.bss*) *(COMMON) } > RAM\n\
         \x20 _estack = ORIGIN(RAM) + LENGTH(RAM);\n\
         }\n",
    );
    out
}

/// Compile a PIR module against an external [`BoardManifest`], emitting the ELF object,
/// combined C11 header, deterministic `<out>.ld` linker script, and `chip-assurance.json`.
pub fn compile_embedded_for_board(
    module: &PirModule,
    board: &BoardManifest,
    extern_stack_bytes: &BTreeMap<String, usize>,
    out_obj: &Path,
) -> Result<(EmbeddedBuildReport, PathBuf), String> {
    let report = compile_embedded_object_with_extern_budgets(
        module,
        board.arch,
        board.slab_bytes,
        board.stack_bytes,
        extern_stack_bytes,
        out_obj,
    )?;
    let ld_path = out_obj.with_extension("ld");
    fs::write(&ld_path, generate_linker_script(board)).map_err(|e| e.to_string())?;
    Ok((report, ld_path))
}

fn parse_sections(text: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current = String::new();
    for raw in text.lines() {
        let line = strip_toml_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            sec.trim().clone_into(&mut current);
            sections.entry(current.clone()).or_default();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_owned();
        let val = unquote(v.trim());
        sections
            .entry(current.clone())
            .or_default()
            .insert(key, val);
    }
    sections
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in line.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == '#' && !in_quotes {
            return &line[..idx];
        }
    }
    line
}

fn unquote(val: &str) -> String {
    val.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .map_or_else(|| val.to_owned(), str::to_owned)
}

fn req_str(sec: &BTreeMap<String, String>, key: &str, source: &Path) -> Result<String, String> {
    sec.get(key)
        .filter(|v| !v.is_empty())
        .cloned()
        .ok_or_else(|| BoardErr::MissingKey(key.to_owned(), source.to_path_buf()).into_string())
}

fn opt_u64(sec: &BTreeMap<String, String>, key: &str) -> Result<Option<u64>, String> {
    let Some(raw) = sec.get(key) else {
        return Ok(None);
    };
    let clean = raw.replace('_', "");
    let parsed = if let Some(hex) = clean
        .strip_prefix("0x")
        .or_else(|| clean.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16)
    } else {
        clean.parse::<u64>()
    };
    parsed
        .map(Some)
        .map_err(|_| BoardErr::InvalidInt(raw.clone(), key.to_owned()).into_string())
}

fn req_u64(sec: &BTreeMap<String, String>, key: &str, source: &Path) -> Result<u64, String> {
    opt_u64(sec, key)?
        .ok_or_else(|| BoardErr::MissingKey(key.to_owned(), source.to_path_buf()).into_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_vendor_and_legacy_board_manifests_and_emits_ld() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
        for sel in [
            "st/stm32f4",
            "espressif/esp32c6",
            "stm32f4_nucleo",
            "wch/ch32v003",
        ] {
            let path = resolve_board_manifest_path(&root, sel).expect(sel);
            let board = load_board_manifest(&path).expect(sel);
            let ld = generate_linker_script(&board);
            assert!(ld.contains("FLASH (rx)") && ld.contains("RAM   (rwx)"));
        }
        let bad = "[board]\nname = \"bad\"\nmcu = \"stm32f4\"\narch = \"arm-cortex-m\"\nram_bytes = 2048\nflash_bytes = 4096\nstack_bytes = 4096\n";
        assert!(parse_board_manifest_toml(bad, Path::new("bad.toml")).is_err());
    }
}
