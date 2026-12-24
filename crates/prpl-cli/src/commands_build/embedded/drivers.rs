//! Inspect required driver objects without executing, linking or claiming physical qualification.
use super::memory::Usage;
use object::elf::{EF_ARM_ABI_FLOAT_HARD, EF_RISCV_FLOAT_ABI, EF_RISCV_RVE};
use object::read::elf::ElfFile32;
use object::{
    Architecture, Object, ObjectKind, ObjectSection, ObjectSymbol, SectionKind, SymbolKind,
};
use prpl_backend_c11::EmbeddedArch;
use prpl_config::board::BoardSelection;
use prpl_diag::cli_message;
use prpl_pir::PirModule;
use std::collections::BTreeSet;
use std::path::Path;

pub(super) fn check(selection: &BoardSelection, module: &PirModule) -> Result<Usage, String> {
    let mut seen = BTreeSet::new();
    let mut objects = BTreeSet::new();
    let mut usage = Usage::default();
    for (port, hooks) in &selection.required {
        let missing = || format!(cli_message!(port_driver), port);
        let (source, board) = selection.board.as_ref().ok_or_else(missing)?;
        let file = board.drivers.get(port).ok_or_else(missing)?;
        if hooks.is_empty() {
            return Err(format!(cli_message!(port_hook), port, port));
        }
        for name in hooks {
            if !seen.insert(name) || !module.externs.iter().any(|f| f.name == *name) {
                return Err(format!(cli_message!(port_hook), port, name));
            }
        }
        let path = source.parent().unwrap_or(Path::new(".")).join(file);
        let measured = verify(&path, &board.board.mcu, port, hooks)?;
        if objects.insert(path) {
            usage.merge(&measured);
        }
    }
    Ok(usage)
}

fn compatible(cpu: EmbeddedArch, machine: Architecture, flags: u32) -> bool {
    match cpu {
        EmbeddedArch::ArmCortexM0Plus | EmbeddedArch::ArmCortexM4 | EmbeddedArch::ArmCortexM7 => {
            machine == Architecture::Arm && flags & EF_ARM_ABI_FLOAT_HARD == 0
        }
        EmbeddedArch::Riscv32Ec | EmbeddedArch::Riscv32Imc | EmbeddedArch::Riscv32Imac => {
            machine == Architecture::Riscv32
                && flags & EF_RISCV_FLOAT_ABI == 0
                && (flags & EF_RISCV_RVE != 0) == (cpu == EmbeddedArch::Riscv32Ec)
        }
    }
}

fn verify(path: &Path, mcu: &str, port: &str, hooks: &[String]) -> Result<Usage, String> {
    let read = |e| format!(cli_message!(driver_read), path.display(), port, e);
    if !path.metadata().map_err(read)?.is_file() {
        return Err(format!(cli_message!(driver_regular), path.display()));
    }
    let bytes = std::fs::read(path).map_err(read)?;
    let cpu = super::architecture(mcu)?;
    let target = || {
        format!(
            cli_message!(driver_target),
            path.display(),
            mcu,
            cpu.zig_target()
        )
    };
    let obj = ElfFile32::<object::Endianness>::parse(bytes.as_slice()).map_err(|_| target())?;
    let object::FileFlags::Elf { e_flags, .. } = obj.flags() else {
        return Err(target());
    };
    if !obj.is_little_endian()
        || obj.kind() != ObjectKind::Relocatable
        || !compatible(cpu, obj.architecture(), e_flags)
    {
        return Err(target());
    }
    let functions: BTreeSet<_> = obj
        .symbols()
        .filter(|s| s.is_global() && s.is_definition() && s.kind() == SymbolKind::Text)
        .filter(|s| {
            s.section_index()
                .and_then(|i| obj.section_by_index(i).ok())
                .is_some_and(|section| section.kind() == SectionKind::Text && section.size() > 0)
        })
        .filter_map(|s| s.name().ok())
        .collect();
    for name in hooks {
        if !functions.contains(name.as_str()) {
            return Err(format!(
                cli_message!(driver_symbol),
                path.display(),
                name,
                port
            ));
        }
    }
    Ok(Usage::measure(&obj))
}
