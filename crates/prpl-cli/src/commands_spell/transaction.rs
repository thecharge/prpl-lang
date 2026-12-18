//! Prepare every replacement before publishing any file.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

pub(super) struct Edit {
    pub path: PathBuf,
    pub original: String,
    pub updated: String,
}

struct Prepared<'a> {
    edit: &'a Edit,
    replacement: NamedTempFile,
    backup: NamedTempFile,
}

fn prepare(edit: &Edit) -> io::Result<Prepared<'_>> {
    let path = &edit.path;
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.permissions().readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let stage = |text: &str| -> io::Result<NamedTempFile> {
        let mut file = NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        file.write_all(text.as_bytes())?;
        file.as_file().set_permissions(metadata.permissions())?;
        file.as_file().sync_all()?;
        Ok(file)
    };
    Ok(Prepared {
        edit,
        replacement: stage(&edit.updated)?,
        backup: stage(&edit.original)?,
    })
}

pub(super) fn commit(edits: &[Edit]) -> Result<(), (&Path, io::Error)> {
    let staged = edits
        .iter()
        .map(|edit| prepare(edit).map_err(|error| (edit.path.as_path(), error)))
        .collect::<Result<Vec<_>, _>>()?;
    let mut backups: Vec<(&Path, NamedTempFile)> = Vec::new();
    for file in staged {
        let path = file.edit.path.as_path();
        let change = fs::read_to_string(path).and_then(|current| {
            if current != file.edit.original {
                return Err(io::ErrorKind::InvalidData.into());
            }
            file.replacement.persist(path).map_err(|error| error.error)
        });
        if let Err(error) = change {
            let mut failure = (path, error);
            for (original, backup) in backups.into_iter().rev() {
                if let Err(restore) = backup.persist(original) {
                    let _ = restore.file.keep();
                    failure = (original, restore.error);
                }
            }
            return Err(failure);
        }
        backups.push((path, file.backup));
    }
    Ok(())
}
