//! Select a board before emitting either C source or a target object.
use super::find_flag_value;
use prpl_backend_c11::EmbeddedArch;
use prpl_config::board::{BoardDefinition, BoardMeta};
use prpl_constants::embedded::MIN_SLAB_BYTES;
use prpl_diag::cli_message;
use std::path::Path;

mod drivers;
mod memory;

pub(super) struct Settings {
    pub(super) arch: EmbeddedArch,
    pub(super) slab: usize,
    board: Option<BoardMeta>,
    usage: memory::Usage,
    extern_stack_bytes: std::collections::BTreeMap<String, usize>,
}

fn architecture(name: &str) -> Result<EmbeddedArch, String> {
    EmbeddedArch::from_mcu_name(name).ok_or_else(|| format!(cli_message!(unsupported_mcu), name))
}

fn check_target(board: &BoardMeta, target: &str) -> Result<(), String> {
    let normalized = target.to_ascii_lowercase().replace("esp32-", "esp32");
    let arch = architecture(target)?;
    let cpu_alias = normalized.starts_with("cortex-")
        || normalized.starts_with("thumb")
        || normalized.starts_with("riscv32")
        || normalized == "arm";
    if (!cpu_alias && normalized != board.mcu) || arch != architecture(&board.mcu)? {
        return Err(format!(
            cli_message!(board_mismatch),
            board.name, board.mcu, target
        ));
    }
    Ok(())
}

pub(super) fn settings(
    path: &Path,
    args: &[String],
    pir: &prpl_pir::PirModule,
) -> Result<Settings, String> {
    let selection =
        BoardDefinition::selection(path).map_err(|e| format!(cli_message!(board_selection), e))?;
    let usage = drivers::check(&selection, pir)?;
    let board = selection.board.as_ref().map(|(_, def)| &def.board);
    let chip = find_flag_value(args, "--mcu");
    let cpu = find_flag_value(args, "--arch");
    if let Some(meta) = board {
        for target in [chip, cpu].into_iter().flatten() {
            check_target(meta, target)?;
        }
    }
    let arch = architecture(
        board
            .map(|b| b.mcu.as_str())
            .or(chip)
            .or(cpu)
            .unwrap_or("cortex-m4"),
    )?;
    let slab = match find_flag_value(args, "--slab-bytes") {
        Some(text) => text
            .parse::<usize>()
            .ok()
            .filter(|&value| (MIN_SLAB_BYTES..=u32::MAX as usize).contains(&value))
            .ok_or_else(|| format!(cli_message!(option_value), "--slab-bytes"))?,
        None => arch.default_slab_bytes(),
    };
    if let Some(meta) = board
        && slab as u64 >= meta.ram_bytes
    {
        return Err(format!(cli_message!(board_slab), slab, meta.ram_bytes));
    }
    let extern_stack_bytes = std::fs::read_to_string(path)
        .map(|src| prpl_backend_c11::embedded::parse_stack_bytes_annotations(&src))
        .unwrap_or_default();
    Ok(Settings {
        arch,
        slab,
        board: board.cloned(),
        usage,
        extern_stack_bytes,
    })
}
