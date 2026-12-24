//! Stream regular files through the same sandbox and publication boundary as write.
use super::io::{ReadTarget, io_error};
use crate::eval::{Control, Vm};
use crate::value::Value;
use std::{fs, path::Path};

fn regular_file(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn exclusive_directory(path: &Path) -> Option<fs::File> {
    use rustix::fs::{FlockOperation, flock};
    use std::os::unix::fs::OpenOptionsExt;
    let directory = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    flock(&directory, FlockOperation::NonBlockingLockExclusive).ok()?;
    Some(directory)
}

impl Vm<'_> {
    pub(super) fn lock_directory(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            return Err(Control::Fault(crate::value::VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::UNIT_IO,
            )));
        }
        let [Value::Text(path) | Value::JsonText(path)] = args else {
            return Ok(Value::Bool(false));
        };
        if path.is_empty() || self.cfg.uses_virtual_files() {
            return Ok(Value::Bool(false));
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self.directory_lock.is_none() {
            self.directory_lock = self
                .write_target(path)
                .ok()
                .and_then(|dir| exclusive_directory(&dir));
            return Ok(Value::Bool(self.directory_lock.is_some()));
        }
        Ok(Value::Bool(false))
    }

    pub(super) fn modified_seconds(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        let [Value::Text(path) | Value::JsonText(path)] = args else {
            return Ok(Value::Int(-1));
        };
        let ReadTarget::Path(path) = self.resolve_read_target(path, line)? else {
            return Ok(Value::Int(-1));
        };
        let stamp = fs::symlink_metadata(path)
            .ok()
            .filter(fs::Metadata::is_file)
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|duration| i64::try_from(duration.as_secs()).ok());
        Ok(Value::Int(stamp.unwrap_or(-1)))
    }

    pub(super) fn file_digest(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        use sha2::{Digest, Sha256};
        let [Value::Text(path) | Value::JsonText(path)] = args else {
            return Ok(io_error(prpl_diag::native::MISSING_FILE_PATH));
        };
        let mut digest = Sha256::new();
        match self.resolve_read_target(path, line)? {
            ReadTarget::Virtual(data) => digest.update(data.as_bytes()),
            ReadTarget::IoErr(error) => return Ok(error),
            ReadTarget::Path(path) => {
                let hashed =
                    regular_file(&path).and_then(|mut file| std::io::copy(&mut file, &mut digest));
                if hashed.is_err() {
                    return Ok(io_error(prpl_diag::native::CANNOT_READ_FILE));
                }
            }
        }
        Ok(Value::Text(format!("{:x}", digest.finalize())))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn download(
        &self,
        mut stream: std::net::TcpStream,
        root: Option<&str>,
        leaf: &str,
        line: usize,
    ) -> Result<(), Control> {
        use std::io::{Read, Write};
        let Some(root) = root
            .filter(|_| !leaf.is_empty() && !leaf.starts_with('.') && !leaf.contains(['/', '\\']))
        else {
            super::http_input::reject(stream, prpl_constants::http::FILE_ERROR);
            return Ok(());
        };
        let path = Path::new(root).join(leaf);
        let source = match self.resolve_read_target(&path.to_string_lossy(), line)? {
            ReadTarget::Path(path) => regular_file(&path).ok(),
            _ => None,
        };
        let Some((file, size)) =
            source.and_then(|file| file.metadata().ok().map(|meta| (file, meta.len())))
        else {
            super::http_input::reject(stream, prpl_constants::http::FILE_ERROR);
            return Ok(());
        };
        if write!(
            stream,
            "{}{size}\r\n\r\n",
            prpl_constants::http::FILE_HEADER
        )
        .is_ok()
        {
            let _ = std::io::copy(&mut file.take(size), &mut stream);
        }
        Ok(())
    }

    pub(super) fn write_lines(
        &mut self,
        target: &str,
        value: &Value,
        line: usize,
    ) -> Result<Value, Control> {
        let Value::List(items) = value else {
            return Ok(io_error(prpl_diag::native::INVALID_WRITE_MODE));
        };
        if self.cfg.uses_virtual_files() {
            let mut combined = String::new();
            for item in items {
                let (Value::Text(source) | Value::JsonText(source)) = item else {
                    return Ok(io_error(prpl_diag::native::INVALID_WRITE_MODE));
                };
                let ReadTarget::Virtual(data) = self.resolve_read_target(source, line)? else {
                    return Ok(io_error(prpl_diag::native::CANNOT_READ_FILE));
                };
                combined.push_str(&data);
                combined.push('\n');
            }
            self.virtual_fs.insert(target.to_owned(), combined.clone());
            self.written_files.insert(target.to_owned(), combined);
            return Ok(Value::Void);
        }
        let path = match self.write_target(target) {
            Ok(path) => path,
            Err(error) => return Ok(io_error(error)),
        };
        let mut sources = Vec::with_capacity(items.len());
        for item in items {
            let (Value::Text(source) | Value::JsonText(source)) = item else {
                return Ok(io_error(prpl_diag::native::INVALID_WRITE_MODE));
            };
            let ReadTarget::Path(source) = self.resolve_read_target(source, line)? else {
                return Ok(io_error(prpl_diag::native::CANNOT_READ_FILE));
            };
            sources.push(source);
        }
        Ok(match write_sources(&path, &sources) {
            Ok(()) => Value::Void,
            Err(_) => io_error(prpl_diag::native::CANNOT_FINISH_WRITING_FILE),
        })
    }
}

#[cfg(unix)]
fn write_sources(path: &Path, sources: &[std::path::PathBuf]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = parent_dir(path);
    let parent = fs::File::open(dir)?;
    publish(path, dir, &parent, |output| {
        for source in sources {
            std::io::copy(&mut regular_file(source)?, output)?;
            output.write_all(b"\n")?;
        }
        Ok(())
    })
}

#[cfg(not(unix))]
fn write_sources(_: &Path, _: &[std::path::PathBuf]) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(unix)]
fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

#[cfg(unix)]
pub(super) fn durable_replace(path: &Path, content: Option<&str>) -> std::io::Result<()> {
    use std::io::Write;
    let dir = parent_dir(path);
    let parent = fs::File::open(dir)?;
    let Some(content) = content else {
        if let Err(error) = fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error);
        }
        return parent.sync_all();
    };
    publish(path, dir, &parent, |output| {
        output.write_all(content.as_bytes())
    })
}

#[cfg(unix)]
fn publish(
    path: &Path,
    dir: &Path,
    parent: &fs::File,
    copy: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut prefix = path.file_name().unwrap_or_default().to_owned();
    prefix.push(".tmp.");
    let mut temporary = tempfile::Builder::new().prefix(&prefix).tempfile_in(dir)?;
    copy(temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    parent.sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    parent.sync_all()
}

#[cfg(not(unix))]
pub(super) fn durable_replace(_: &Path, _: Option<&str>) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
