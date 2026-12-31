//! Account for the input sections before publishing an object for a selected board.
//! Startup, linker alignment, discarded sections and compiler helpers require a final map.
use super::Settings;
use object::elf::{SHF_ALLOC, SHF_WRITE};
use object::read::elf::ElfFile32;
use object::{Object, ObjectSection, ObjectSymbol, SectionFlags};
use prpl_backend_c11::EmbeddedBuildReport;
use prpl_backend_c11::embedded::compile_embedded_object_with_extern_budgets;
use prpl_config::board::BoardMeta;
use prpl_diag::cli_message;
use std::fs;
use std::path::Path;

#[derive(Default)]
pub(super) struct Usage {
    flash: u64,
    initialized: u64,
    zeroed: u64,
}

impl Usage {
    pub(super) fn measure(file: &ElfFile32<'_, object::Endianness>) -> Self {
        let mut usage = Self::default();
        for section in file.sections() {
            let SectionFlags::Elf { sh_flags } = section.flags() else {
                continue;
            };
            if sh_flags & u64::from(SHF_ALLOC) == 0 {
                continue;
            }
            if section.file_range().is_none() {
                usage.zeroed += section.size();
            } else {
                usage.flash += section.size();
                if sh_flags & u64::from(SHF_WRITE) != 0 {
                    usage.initialized += section.size();
                }
            }
        }
        // Common symbols have no input section but the linker still reserves storage.
        for symbol in file.symbols().filter(ObjectSymbol::is_common) {
            usage.zeroed += symbol.size();
        }
        usage
    }

    pub(super) fn merge(&mut self, other: &Self) {
        self.flash += other.flash;
        self.initialized += other.initialized;
        self.zeroed += other.zeroed;
    }

    fn header(&self, board: &BoardMeta) -> Result<String, String> {
        let stack = board.stack_bytes.unwrap_or_default();
        let data = self.initialized + self.zeroed;
        if data > board.ram_bytes - stack {
            return Err(format!(
                cli_message!(board_ram),
                board.name, board.ram_bytes, self.initialized, self.zeroed, stack
            ));
        }
        if self.flash > board.flash_bytes {
            return Err(format!(
                cli_message!(board_flash),
                board.name, self.flash, board.flash_bytes
            ));
        }
        Ok(format!(
            "#define PRPL_BOARD_RAM_BYTES {}\n#define PRPL_BOARD_FLASH_BYTES {}\n\
             #define PRPL_BOARD_STACK_BYTES {stack}\n#define PRPL_OBJECT_STATIC_BYTES {data}\n\
             #define PRPL_OBJECT_LOAD_BYTES {}\n",
            board.ram_bytes, board.flash_bytes, self.flash
        ))
    }
}

impl Settings {
    pub(in crate::commands_build) fn compile(
        mut self,
        pir: &prpl_pir::PirModule,
        target: &Path,
    ) -> Result<EmbeddedBuildReport, String> {
        let Some(board) = self.board else {
            return compile_embedded_object_with_extern_budgets(
                pir,
                self.arch,
                self.slab,
                self.arch.default_stack_bytes(),
                &self.extern_stack_bytes,
                target,
            );
        };
        let header = target.with_extension("h");
        if header == target {
            return Err(format!(
                prpl_diag::error_text!(embedded_header_collision),
                target.display()
            ));
        }
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let write = |err| format!(cli_message!(write_path), target.display(), err);
        let stage = tempfile::tempdir_in(parent).map_err(write)?;
        let object = stage.path().join("input.o");
        let report = compile_embedded_object_with_extern_budgets(
            pir,
            self.arch,
            self.slab,
            self.arch.default_stack_bytes(),
            &self.extern_stack_bytes,
            &object,
        )?;
        let bytes = fs::read(&object).map_err(write)?;
        let file = ElfFile32::parse(bytes.as_slice())
            .map_err(|e| format!(cli_message!(board_object), target.display(), e))?;
        self.usage.merge(&Usage::measure(&file));
        let bounds = self.usage.header(&board)?;
        let declarations = object.with_extension("h");
        let mut text = fs::read_to_string(&declarations).map_err(write)?;
        text.push('\n');
        text.push_str(&bounds);
        fs::write(&declarations, text).map_err(write)?;
        if target.is_dir() {
            return Err(write(std::io::ErrorKind::IsADirectory.into()));
        }
        fs::rename(declarations, &header).map_err(|error| {
            format!(
                prpl_diag::error_text!(write_embedded_header),
                header.display(),
                error
            )
        })?;
        fs::rename(object, target).map_err(write)?;
        Ok(report)
    }
}
